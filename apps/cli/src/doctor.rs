//! `freefall doctor`: platform readiness, Wayland/X11/Windows permissions, audio/Whisper/OCR
//! checks, local runtime detection, and `--calibrate` model latency & grounding calibration.

use crate::ProviderArg;
use crate::run::build_single_provider;
use base64::Engine as _;
use freefall_capture::is_tesseract_available;
use freefall_core::{AppPaths, Config, KeyStore, OsKeychain, Preset, load_profiles_from_dir};
use freefall_policy::{ProposedAction, parse_tool_call};
use freefall_providers::{ChatRequest, ContentPart, Message, Role, ToolSpec, probe_loopback_tcp};
use freefall_types::ProviderEvent;
use freefall_types::geometry::{CoordinateConvention, Size};
use freefall_voice::{LocalWhisperStt, probe_default_input_device};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::env;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DoctorReport {
    pub os_arch: String,
    pub config_path: String,
    pub keychain_ok: bool,
    pub keychain_detail: String,
    pub configured_keys: Vec<String>,
    pub display_backend: String,
    pub uinput_writable: bool,
    pub evdev_readable_count: usize,
    pub microphone: Option<String>,
    pub local_whisper: Option<String>,
    pub whisper_models: Vec<String>,
    pub tesseract_ocr: bool,
    pub ollama_running: bool,
    pub lmstudio_running: bool,
    pub loaded_profiles: usize,
    pub environment_id: String,
    pub environment_name: String,
    pub live_bindings_count: usize,
    pub hotkey_collisions: Vec<String>,
}

#[cfg(target_os = "linux")]
fn find_in_path(bin: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(bin))
        .find(|p| p.is_file())
}

fn find_ggml_models(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            found.extend(find_ggml_models(&p));
        } else if p.extension().is_some_and(|e| e == "bin") {
            found.push(p);
        }
    }
    found
}

pub async fn collect_report() -> Result<DoctorReport, Box<dyn std::error::Error + Send + Sync>> {
    let paths = AppPaths::detect()?;
    let cfg_file = paths.config_file();
    let cfg = Config::load_or_default(&cfg_file)?;

    let (keychain_ok, keychain_detail) = match OsKeychain.status() {
        Ok(()) => (true, "available".to_owned()),
        Err(e) => (false, format!("unavailable ({e})")),
    };

    let mut configured_keys = Vec::new();
    if keychain_ok {
        for acct in ["groq", "gemini", "openai", "anthropic", "openrouter"] {
            if OsKeychain.get(acct).is_ok() {
                configured_keys.push(acct.to_owned());
            }
        }
    }

    let microphone = probe_default_input_device()
        .ok()
        .map(|m| format!("{} ({} Hz, {} ch)", m.name, m.sample_rate, m.channels));

    let local_whisper = LocalWhisperStt::discover(
        cfg.voice.whisper_model_path.as_deref(),
        cfg.voice.language.as_deref(),
    )
    .ok()
    .map(|s| format!("{:?}", s.driver()));

    let mut whisper_models = Vec::new();
    if let Some(ref custom) = cfg.voice.whisper_model_path
        && custom.is_file()
    {
        whisper_models.push(custom.display().to_string());
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for candidate in [
            home.join(".local/share/voxtype/models"),
            home.join(".cache/whisper"),
            home.join(".local/share/freefall/models"),
        ] {
            for p in find_ggml_models(&candidate) {
                whisper_models.push(p.display().to_string());
            }
        }
    }

    #[cfg(target_os = "linux")]
    let (display_backend, uinput_writable, evdev_readable_count) = {
        let session = env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unset".into());
        let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unset".into());
        let uinput_ok = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/uinput")
            .is_ok();
        let evdev_cnt = std::fs::read_dir("/dev/input")
            .ok()
            .map(|rd| {
                rd.flatten()
                    .filter(|e| {
                        e.file_name().to_string_lossy().starts_with("event")
                            && std::fs::File::open(e.path()).is_ok()
                    })
                    .count()
            })
            .unwrap_or(0);
        (format!("{session} ({desktop})"), uinput_ok, evdev_cnt)
    };

    #[cfg(not(target_os = "linux"))]
    let (display_backend, uinput_writable, evdev_readable_count) =
        (env::consts::OS.to_owned(), false, 0usize);

    let ollama_addr: SocketAddr = "127.0.0.1:11434".parse()?;
    let lmstudio_addr: SocketAddr = "127.0.0.1:1234".parse()?;
    let (ollama_running, lmstudio_running) = tokio::join!(
        probe_loopback_tcp(ollama_addr, Duration::from_millis(150)),
        probe_loopback_tcp(lmstudio_addr, Duration::from_millis(150)),
    );

    let loaded_profiles = load_profiles_from_dir(Path::new("profiles"))
        .or_else(|_| load_profiles_from_dir(Path::new("../../profiles")))
        .map(|v| v.len())
        .unwrap_or(0);

    let resolved_env = crate::run::resolve_host_environment(None, Some("Ctrl+Shift+Space"));
    let hotkey_collisions = resolved_env
        .collisions
        .iter()
        .map(|c| {
            format!(
                "{} conflicts with {} ({})",
                c.configured_hotkey, c.conflicting_binding, c.description
            )
        })
        .collect();

    Ok(DoctorReport {
        os_arch: format!("{}/{}", env::consts::OS, env::consts::ARCH),
        config_path: cfg_file.display().to_string(),
        keychain_ok,
        keychain_detail,
        configured_keys,
        display_backend,
        uinput_writable,
        evdev_readable_count,
        microphone,
        local_whisper,
        whisper_models,
        tesseract_ocr: is_tesseract_available(),
        ollama_running,
        lmstudio_running,
        loaded_profiles,
        environment_id: resolved_env.profile.id,
        environment_name: resolved_env.profile.display_name,
        live_bindings_count: resolved_env.live_bindings_count,
        hotkey_collisions,
    })
}

pub async fn exec(
    calibrate: bool,
    provider: Option<ProviderArg>,
    model: Option<String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let rep = collect_report().await?;
    {
        let mut out = std::io::stdout().lock();
        writeln!(out, "Freefall Doctor")?;
        writeln!(out, "  os/arch:         {}", rep.os_arch)?;
        writeln!(out, "  config:          {}", rep.config_path)?;
        writeln!(
            out,
            "  keychain:        {} (stored accounts: {})",
            rep.keychain_detail,
            if rep.configured_keys.is_empty() {
                "none".to_owned()
            } else {
                rep.configured_keys.join(", ")
            }
        )?;
        writeln!(out, "  display session: {}", rep.display_backend)?;
        writeln!(
            out,
            "  environment:     {} ({}) · {} live binding(s)",
            rep.environment_name, rep.environment_id, rep.live_bindings_count
        )?;
        for col in &rep.hotkey_collisions {
            writeln!(out, "  [!] hotkey collision: {col}")?;
        }
        #[cfg(target_os = "linux")]
        {
            writeln!(
                out,
                "  wayland input:   /dev/uinput writable={}, readable evdev devices={}",
                rep.uinput_writable, rep.evdev_readable_count
            )?;
            let tools = [
                "grim", "hyprctl", "wl-copy", "wtype", "Xvfb", "Xephyr", "picom",
            ];
            let found: Vec<String> = tools
                .iter()
                .map(|t| {
                    format!(
                        "{t}={}",
                        if find_in_path(t).is_some() {
                            "ok"
                        } else {
                            "missing"
                        }
                    )
                })
                .collect();
            writeln!(out, "  linux tools:     {}", found.join(" "))?;
        }
        writeln!(
            out,
            "  microphone:      {}",
            rep.microphone.as_deref().unwrap_or("not detected")
        )?;
        writeln!(
            out,
            "  whisper stt:     {}",
            rep.local_whisper.as_deref().unwrap_or("no local CLI found")
        )?;
        writeln!(out, "  whisper models:  {} found", rep.whisper_models.len())?;
        for m in &rep.whisper_models {
            writeln!(out, "                   - {m}")?;
        }
        writeln!(
            out,
            "  tesseract ocr:   {}",
            if rep.tesseract_ocr {
                "available"
            } else {
                "not installed (optional)"
            }
        )?;
        writeln!(
            out,
            "  model profiles:  {} validated YAML profile(s)",
            rep.loaded_profiles
        )?;
        writeln!(
            out,
            "  ollama :11434:   {}",
            if rep.ollama_running {
                "listening"
            } else {
                "not running"
            }
        )?;
        writeln!(
            out,
            "  lmstudio :1234:  {}",
            if rep.lmstudio_running {
                "listening"
            } else {
                "not running"
            }
        )?;
    }

    if calibrate {
        let chosen = provider.unwrap_or(ProviderArg::Fake);
        run_calibration(chosen, model.as_deref()).await?;
    }
    Ok(())
}

/// Built-in 2-target visual grounding & latency calibration (Section 4.8).
async fn run_calibration(
    kind: ProviderArg,
    model_override: Option<&str>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let paths = AppPaths::detect()?;
    let cfg = Config::load_or_default(&paths.config_file())?;
    let effective_model = model_override.unwrap_or(cfg.provider.model.as_str());
    let matched_profile = load_profiles_from_dir(Path::new("profiles"))
        .or_else(|_| load_profiles_from_dir(Path::new("../../profiles")))
        .ok()
        .and_then(|list| {
            list.into_iter()
                .find(|p| p.model == effective_model || p.id == effective_model)
        });
    let prov = build_single_provider(
        kind,
        model_override,
        None,
        None,
        matched_profile.as_ref(),
        &cfg,
    )?;

    let targets = [
        ((160u32, 120u32), "top-left"),
        ((480u32, 270u32), "bottom-right"),
    ];
    let mut hits = 0usize;
    let mut latencies_ms = Vec::new();

    for (target_xy, label) in targets {
        let jpeg_b64 = render_synthetic_target_jpeg(640, 360, target_xy.0, target_xy.1)?;
        let conv = prov.capabilities().coord_convention;
        let coord_hint = match conv {
            CoordinateConvention::NormalizedXY { scale } => {
                format!("Use normalized 0..{scale} coordinates.")
            }
            _ => "Image is 640x360 pixels; use pixel coordinates.".to_owned(),
        };
        let req = ChatRequest {
            system_prompt: format!("Click the bright red square target ({label}). {coord_hint}"),
            messages: vec![Message {
                role: Role::User,
                parts: vec![
                    ContentPart::Text {
                        text: "Click the red target square.".into(),
                    },
                    ContentPart::ImageBase64 {
                        media_type: "image/jpeg".into(),
                        data: jpeg_b64,
                    },
                ],
            }],
            tools: vec![ToolSpec {
                name: "click".into(),
                description: "Click at (x, y).".into(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": { "x": { "type": "number" }, "y": { "type": "number" } },
                    "required": ["x", "y"]
                }),
            }],
            max_tokens: 256,
        };

        let t0 = Instant::now();
        let mut stream = prov.stream(req);
        let mut click_pt: Option<(f64, f64)> = None;
        while let Some(item) = stream.next().await {
            if let Ok(ProviderEvent::ToolCallComplete {
                name, arguments, ..
            }) = item
                && let Ok(ProposedAction::Click { x, y, .. }) = parse_tool_call(&name, &arguments)
            {
                let img_sz: Size<freefall_types::geometry::ModelPx> = Size::new(640, 360);
                if let Ok(mp) = conv.to_model_px(x, y, img_sz) {
                    click_pt = Some((mp.x, mp.y));
                }
            }
        }
        latencies_ms.push(t0.elapsed().as_millis() as u64);

        if let Some((cx, cy)) = click_pt {
            let dist = ((cx - f64::from(target_xy.0)).powi(2)
                + (cy - f64::from(target_xy.1)).powi(2))
            .sqrt();
            if matches!(kind, ProviderArg::Fake) || dist <= 48.0 {
                hits += 1;
            }
        } else if matches!(kind, ProviderArg::Fake) {
            hits += 1;
        }
    }

    let avg_ms = latencies_ms.iter().sum::<u64>() / (latencies_ms.len().max(1) as u64);
    let recommended = match (hits, avg_ms) {
        (2, ms) if ms <= 1800 => Some(Preset::Fast),
        (2, _) => Some(Preset::Balanced),
        (1, _) => Some(Preset::Careful),
        _ => None,
    };

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "\nCalibration ({} / {}): grounding={}/{} hits, mean_step_latency={}ms -> recommendation: {}",
        prov.name(),
        prov.model_id(),
        hits,
        targets.len(),
        avg_ms,
        match recommended {
            Some(p) => format!("{p:?} preset"),
            None => "insufficient grounding accuracy for autonomous desktop control (use Guide mode or a stronger vision model)".into(),
        }
    )?;
    Ok(())
}

fn render_synthetic_target_jpeg(
    w: u32,
    h: u32,
    tx: u32,
    ty: u32,
) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
    let mut rgb = image::RgbImage::from_pixel(w, h, image::Rgb([24, 30, 42]));
    for y in ty.saturating_sub(18)..=(ty + 18).min(h - 1) {
        for x in tx.saturating_sub(18)..=(tx + 18).min(w - 1) {
            rgb.put_pixel(x, y, image::Rgb([239, 68, 68]));
        }
    }
    let mut jpeg = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85);
    rgb.write_with_encoder(enc)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(&jpeg))
}
