//! `freefall doctor`: platform readiness and local runtime diagnostics.

use freefall_core::{AppPaths, Config, KeyStore, OsKeychain};
use freefall_providers::probe_loopback_tcp;
use std::env;
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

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

pub async fn exec() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "Freefall Doctor (Phase 0)")?;
    writeln!(
        out,
        "  os/arch:       {}/{}",
        env::consts::OS,
        env::consts::ARCH
    )?;

    let paths = AppPaths::detect()?;
    let cfg_file = paths.config_file();
    let cfg = Config::load_or_default(&cfg_file)?;
    writeln!(
        out,
        "  config:        {} ({})",
        cfg_file.display(),
        if cfg_file.exists() {
            "loaded"
        } else {
            "using defaults"
        }
    )?;
    writeln!(out, "  audit dir:     {}", paths.audit_dir().display())?;

    // OS keychain
    let kc_status = match OsKeychain.status() {
        Ok(()) => "available".to_owned(),
        Err(e) => format!("unavailable ({e})"),
    };
    writeln!(out, "  keychain:      {kc_status}")?;

    // Display server & platform readiness
    #[cfg(target_os = "linux")]
    {
        let session = env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "unset".into());
        let desktop = env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unset".into());
        let display = env::var("DISPLAY").unwrap_or_else(|_| "unset".into());
        let wayland = env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "unset".into());
        writeln!(out, "  session:       {session} (desktop={desktop})")?;
        writeln!(
            out,
            "  display env:   DISPLAY={display} WAYLAND_DISPLAY={wayland}"
        )?;
        if session.eq_ignore_ascii_case("wayland") {
            writeln!(
                out,
                "  note:          Phase 1 targets X11 first; nested Xvfb/Xephyr is used for X11 testing on Wayland."
            )?;
        }
        let tools = [
            "Xvfb",
            "Xephyr",
            "picom",
            "openbox",
            "grim",
            "wtype",
            "tesseract",
        ];
        let found: Vec<String> = tools
            .iter()
            .map(|t| {
                let mark = if find_in_path(t).is_some() {
                    "ok"
                } else {
                    "missing"
                };
                format!("{t}={mark}")
            })
            .collect();
        writeln!(out, "  linux tools:   {}", found.join(" "))?;
    }

    #[cfg(target_os = "windows")]
    {
        writeln!(
            out,
            "  windows:       Win32 DPI / UIPI / WGC checks land in Phase 1b (unverified in Phase 0)"
        )?;
    }

    // Local Whisper models
    let mut whisper_models = Vec::new();
    if let Some(ref custom) = cfg.voice.whisper_model_path
        && custom.is_file()
    {
        whisper_models.push(custom.clone());
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        for candidate in [
            home.join(".local/share/voxtype/models"),
            home.join(".cache/whisper"),
        ] {
            whisper_models.extend(find_ggml_models(&candidate));
        }
    }
    if whisper_models.is_empty() {
        writeln!(out, "  whisper:       no local ggml .bin models found")?;
    } else {
        writeln!(
            out,
            "  whisper:       {} model(s) found:",
            whisper_models.len()
        )?;
        for m in whisper_models {
            writeln!(out, "                 - {}", m.display())?;
        }
    }

    // Local runtime TCP probes (loopback only)
    drop(out);
    let ollama_addr: SocketAddr = "127.0.0.1:11434".parse()?;
    let lmstudio_addr: SocketAddr = "127.0.0.1:1234".parse()?;
    let (ollama, lmstudio) = tokio::join!(
        probe_loopback_tcp(ollama_addr, Duration::from_millis(150)),
        probe_loopback_tcp(lmstudio_addr, Duration::from_millis(150)),
    );

    let mut out = std::io::stdout().lock();
    writeln!(
        out,
        "  ollama :11434: {}",
        if ollama { "listening" } else { "not running" }
    )?;
    writeln!(
        out,
        "  lmstudio :1234:{}",
        if lmstudio {
            " listening"
        } else {
            " not running"
        }
    )?;
    Ok(())
}
