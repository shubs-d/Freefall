#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Tauri 2 desktop backend for Freefall (`apps/desktop`).
//!
//! Bridges the React/TypeScript UI to `freefall_app`, `freefall_core`, and `freefall_voice`
//! strictly over Tauri IPC (CSP disables all direct webview network connections).

mod studio;
use freefall_app::ProviderArg;
use freefall_app::agent::StepTiming;
use freefall_app::doctor::{DoctorReport, collect_report};
use freefall_app::run::{self, BackendArg, RunArgs};
use freefall_app::voice_cmd::{SttModeArg, build_stt_engine};
use freefall_core::{
    AppNotesStore, AppPaths, Config, EnvironmentDetector, EnvironmentProfile, EventBus, KeyStore,
    OsKeychain, Preset, RedactionRectConfig, ResolvedEnvironment, Secret, load_profiles_from_dir,
    read_verified, verify_chain,
};
use freefall_providers::{EgressClient, EgressPolicy};
use freefall_types::{ActuationGate, EventKind, GateState, Outcome, SessionId, StopReason};
use freefall_voice::{LiveVoiceHandle, VadConfig, VoiceOutput, start_live_voice};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Manager;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use url::Url;

#[derive(Default)]
struct TaskProgress {
    started: Option<Instant>,
    elapsed_ms: u64,
    route: Option<String>,
    outcome: Option<Outcome>,
}

struct SharedDesktopState {
    bus: Arc<EventBus>,
    active_gate: Mutex<Arc<ActuationGate>>,
    active_session: Mutex<Option<SessionId>>,
    running: Mutex<bool>,
    caption: Mutex<String>,
    progress: Mutex<TaskProgress>,
    events: Mutex<Vec<Activity>>,
    timings: Arc<Mutex<Vec<StepTiming>>>,
    generation: std::sync::atomic::AtomicU64,
    studio: Mutex<Option<studio::Session>>,
    voice_handle: Mutex<Option<LiveVoiceHandle>>,
    voice_stage: Mutex<String>,
    voice_partial: Mutex<String>,
    voice_muted: Arc<AtomicBool>,
}

impl Default for SharedDesktopState {
    fn default() -> Self {
        Self {
            bus: Arc::new(EventBus::new()),
            active_gate: Mutex::new(Arc::new(ActuationGate::new())),
            active_session: Mutex::new(None),
            running: Mutex::new(false),
            caption: Mutex::new("Ready".into()),
            progress: Mutex::new(TaskProgress::default()),
            events: Mutex::new(Vec::new()),
            timings: Arc::new(Mutex::new(Vec::new())),
            generation: Default::default(),
            studio: Mutex::new(None),
            voice_handle: Mutex::new(None),
            voice_stage: Mutex::new("idle".into()),
            voice_partial: Mutex::new(String::new()),
            voice_muted: Arc::new(AtomicBool::new(false)),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RedactionRectDto {
    x: i64,
    y: i64,
    w: u32,
    h: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AppConfigDto {
    preset: Preset,
    provider_name: String,
    base_url: String,
    model: String,
    allow_web_tools: bool,
    max_steps: u32,
    max_wall_secs: u64,
    max_spend_usd: f64,
    max_actions_per_sec: f32,
    first_run_acknowledged: bool,
    allow_apps: Vec<String>,
    deny_apps: Vec<String>,
    redact_rects: Vec<RedactionRectDto>,
    tts_enabled: bool,
}

#[derive(Debug, Clone, Serialize)]
struct ProfileSummary {
    id: String,
    provider: String,
    model: String,
    recommended_preset: String,
    max_long_edge: u32,
    target_fps: u8,
    quirks: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct RuntimeSnapshot {
    status: String,
    voice_session: Option<(String, bool, String)>,
    voice_listening: bool,
    voice_stage: String,
    voice_partial: String,
    voice_muted: bool,
    caption: String,
    last_outcome: Option<String>,
    outcome_kind: Option<&'static str>,
    route: Option<String>,
    elapsed_ms: u64,
    events: Vec<Activity>,
    timings: Vec<StepTiming>,
}

#[derive(Debug, Clone, Serialize)]
struct NoteDto {
    app: String,
    content: String,
}

#[derive(Debug, Clone, Serialize)]
struct AuditSessionSummary {
    filename: String,
    path: String,
    verified_records: Option<usize>,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct AuditTimelineItem {
    seq: u64,
    at: String,
    event: String,
    hash_prefix: String,
    detail: String,
}

fn parse_provider(s: &str) -> ProviderArg {
    match s.trim().to_ascii_lowercase().as_str() {
        "groq" => ProviderArg::Groq,
        "openai_compat" | "openai-compat" | "ollama" => ProviderArg::OpenaiCompat,
        "anthropic" => ProviderArg::Anthropic,
        "gemini" => ProviderArg::Gemini,
        _ => ProviderArg::Fake,
    }
}

fn parse_preset(s: &str) -> Preset {
    match s.trim().to_ascii_lowercase().as_str() {
        "careful" => Preset::Careful,
        "fast" => Preset::Fast,
        _ => Preset::Balanced,
    }
}

#[tauri::command]
async fn get_doctor_report() -> Result<DoctorReport, String> {
    collect_report().await.map_err(|e| e.to_string())
}

#[tauri::command]
fn get_config() -> Result<AppConfigDto, String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let cfg = Config::load_or_default(&paths.config_file()).map_err(|e| e.to_string())?;
    Ok(AppConfigDto {
        preset: cfg.preset,
        provider_name: cfg.provider.name,
        base_url: cfg.provider.base_url.to_string(),
        model: cfg.provider.model,
        allow_web_tools: cfg.egress.allow_web_tools,
        max_steps: cfg.budget.max_steps,
        max_wall_secs: cfg.budget.max_wall_secs,
        max_spend_usd: cfg.budget.max_spend_usd,
        max_actions_per_sec: cfg.budget.max_actions_per_sec,
        first_run_acknowledged: cfg.safety.first_run_acknowledged,
        allow_apps: cfg.safety.allow_apps,
        deny_apps: cfg.safety.deny_apps,
        redact_rects: cfg
            .safety
            .redact_rects
            .into_iter()
            .map(|r| RedactionRectDto {
                x: r.x,
                y: r.y,
                w: r.w,
                h: r.h,
            })
            .collect(),
        tts_enabled: cfg.voice.tts_enabled,
    })
}

#[tauri::command]
fn save_config(dto: AppConfigDto) -> Result<(), String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let mut cfg = Config::load_or_default(&paths.config_file()).map_err(|e| e.to_string())?;
    cfg.preset = dto.preset;
    cfg.provider.name = dto.provider_name;
    if let Ok(u) = Url::parse(&dto.base_url) {
        cfg.provider.base_url = u;
    }
    cfg.provider.model = dto.model;
    cfg.egress.allow_web_tools = dto.allow_web_tools;
    cfg.budget.max_steps = dto.max_steps.max(1);
    cfg.budget.max_wall_secs = dto.max_wall_secs.max(5);
    cfg.budget.max_spend_usd = dto.max_spend_usd.max(0.0);
    cfg.budget.max_actions_per_sec = dto.max_actions_per_sec.max(0.2);
    cfg.safety.first_run_acknowledged = dto.first_run_acknowledged;
    cfg.safety.allow_apps = dto.allow_apps;
    cfg.safety.deny_apps = dto.deny_apps;
    cfg.safety.redact_rects = dto
        .redact_rects
        .into_iter()
        .map(|r| RedactionRectConfig {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        })
        .collect();
    cfg.voice.tts_enabled = dto.tts_enabled;
    cfg.save(&paths.config_file()).map_err(|e| e.to_string())
}

#[tauri::command]
fn acknowledge_first_run() -> Result<(), String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let mut cfg = Config::load_or_default(&paths.config_file()).map_err(|e| e.to_string())?;
    cfg.safety.first_run_acknowledged = true;
    cfg.save(&paths.config_file()).map_err(|e| e.to_string())
}

#[tauri::command]
fn list_profiles() -> Vec<ProfileSummary> {
    let candidates = [
        Path::new("profiles"),
        Path::new("../../profiles"),
        Path::new("../../../profiles"),
    ];
    for dir in candidates {
        if let Ok(list) = load_profiles_from_dir(dir)
            && !list.is_empty()
        {
            return list
                .into_iter()
                .map(|p| ProfileSummary {
                    id: p.id,
                    provider: p.provider,
                    model: p.model,
                    recommended_preset: format!("{:?}", p.recommended_preset),
                    max_long_edge: p.max_long_edge,
                    target_fps: p.target_fps,
                    quirks: p.quirks,
                })
                .collect();
        }
    }
    Vec::new()
}

#[derive(Debug, Clone, Serialize)]
struct LocalModelEntry {
    id: String,
    vision: bool,
    size_gb: f64,
}

#[derive(Debug, Clone, Serialize)]
struct LocalServerDto {
    server: String,
    port: u16,
    running: bool,
    models: Vec<LocalModelEntry>,
}

#[derive(Debug, Clone, Serialize)]
struct ConnectionTestDto {
    ok: bool,
    latency_ms: u64,
    vision: bool,
    tool_calling: bool,
    message: String,
}

fn looks_like_vision_model(id: &str) -> bool {
    let s = id.to_ascii_lowercase();
    s.contains("vl")
        || s.contains("vision")
        || s.contains("llava")
        || s.contains("minicpm-v")
        || s.contains("moondream")
        || s.contains("ui-tars")
        || s.contains("gemma3")
        || s.contains("gemma-3")
        || s.contains("qwen3")
        || s.contains("pixtral")
}

#[tauri::command]
async fn list_local_models() -> Vec<LocalServerDto> {
    let ollama_url = Url::parse("http://127.0.0.1:11434/api/tags").expect("static loopback url");
    let lms_url = Url::parse("http://127.0.0.1:1234/v1/models").expect("static loopback url");
    let policy = EgressPolicy::new(vec![ollama_url.origin(), lms_url.origin()], true);
    let Ok(client) = EgressClient::new(policy) else {
        return vec![
            LocalServerDto {
                server: "ollama".into(),
                port: 11434,
                running: false,
                models: Vec::new(),
            },
            LocalServerDto {
                server: "lmstudio".into(),
                port: 1234,
                running: false,
                models: Vec::new(),
            },
        ];
    };

    // 1. Query real Ollama /api/tags
    let ollama = match client.get(&ollama_url) {
        Ok(rb) => match rb.timeout(Duration::from_secs(2)).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.text().await.unwrap_or_default();
                let mut models = Vec::new();
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body)
                    && let Some(arr) = v.get("models").and_then(|m| m.as_array())
                {
                    for item in arr {
                        if let Some(name) = item.get("name").and_then(|n| n.as_str()) {
                            let size_bytes = item.get("size").and_then(|s| s.as_u64()).unwrap_or(0);
                            let size_gb =
                                ((size_bytes as f64) / 1_073_741_824.0 * 10.0).round() / 10.0;
                            models.push(LocalModelEntry {
                                id: name.to_owned(),
                                vision: looks_like_vision_model(name),
                                size_gb,
                            });
                        }
                    }
                }
                LocalServerDto {
                    server: "ollama".into(),
                    port: 11434,
                    running: true,
                    models,
                }
            }
            _ => LocalServerDto {
                server: "ollama".into(),
                port: 11434,
                running: false,
                models: Vec::new(),
            },
        },
        Err(_) => LocalServerDto {
            server: "ollama".into(),
            port: 11434,
            running: false,
            models: Vec::new(),
        },
    };

    // 2. Query real LM Studio /v1/models
    let lmstudio = match client.get(&lms_url) {
        Ok(rb) => match rb.timeout(Duration::from_secs(2)).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp.text().await.unwrap_or_default();
                let mut models = Vec::new();
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body)
                    && let Some(arr) = v.get("data").and_then(|d| d.as_array())
                {
                    for item in arr {
                        if let Some(id) = item.get("id").and_then(|n| n.as_str()) {
                            models.push(LocalModelEntry {
                                id: id.to_owned(),
                                vision: looks_like_vision_model(id),
                                size_gb: 0.0,
                            });
                        }
                    }
                }
                LocalServerDto {
                    server: "lmstudio".into(),
                    port: 1234,
                    running: true,
                    models,
                }
            }
            _ => LocalServerDto {
                server: "lmstudio".into(),
                port: 1234,
                running: false,
                models: Vec::new(),
            },
        },
        Err(_) => LocalServerDto {
            server: "lmstudio".into(),
            port: 1234,
            running: false,
            models: Vec::new(),
        },
    };

    vec![ollama, lmstudio]
}

#[tauri::command]
async fn test_provider_connection(
    provider: String,
    model: Option<String>,
    secret: Option<String>,
) -> ConnectionTestDto {
    let t0 = Instant::now();
    let prov = provider.trim().to_ascii_lowercase();

    // Save non-empty BYOK key to OS Keychain first (never logged).
    let trimmed_secret = secret.as_deref().map(str::trim).unwrap_or("");
    if !trimmed_secret.is_empty()
        && prov != "ollama"
        && prov != "lmstudio"
        && let Err(e) = OsKeychain.set(&prov, &Secret::new(trimmed_secret.to_owned()))
    {
        return ConnectionTestDto {
            ok: false,
            latency_ms: t0.elapsed().as_millis() as u64,
            vision: false,
            tool_calling: false,
            message: format!("Keychain save failed: {e}"),
        };
    }

    // Local servers: real HTTP check on loopback
    if prov == "ollama" || prov == "lmstudio" {
        let servers = list_local_models().await;
        let srv = servers.into_iter().find(|s| s.server == prov);
        let elapsed = t0.elapsed().as_millis() as u64;
        return match srv {
            Some(s) if s.running => {
                if let Some(req_model) = model.as_deref().filter(|m| !m.trim().is_empty()) {
                    let found = s.models.iter().any(|m| m.id == req_model);
                    if !found {
                        return ConnectionTestDto {
                            ok: false,
                            latency_ms: elapsed,
                            vision: false,
                            tool_calling: false,
                            message: format!(
                                "Server running on :{}, but model '{req_model}' is not pulled",
                                s.port
                            ),
                        };
                    }
                }
                ConnectionTestDto {
                    ok: true,
                    latency_ms: elapsed,
                    vision: true,
                    tool_calling: true,
                    message: format!(
                        "Connected on :{} ({} model(s) installed)",
                        s.port,
                        s.models.len()
                    ),
                }
            }
            _ => ConnectionTestDto {
                ok: false,
                latency_ms: elapsed,
                vision: false,
                tool_calling: false,
                message: if prov == "ollama" {
                    "Ollama is not running on 127.0.0.1:11434".into()
                } else {
                    "LM Studio is not running on 127.0.0.1:1234".into()
                },
            },
        };
    }

    // Cloud providers: load key from OS Keychain and run a real authenticated HTTP check
    let key = match OsKeychain.get(&prov) {
        Ok(k) => k,
        Err(_) => {
            return ConnectionTestDto {
                ok: false,
                latency_ms: t0.elapsed().as_millis() as u64,
                vision: false,
                tool_calling: false,
                message: format!("No '{prov}' API key stored in OS Keychain"),
            };
        }
    };

    let (url_str, auth_kind) = match prov.as_str() {
        "gemini" => (
            "https://generativelanguage.googleapis.com/v1beta/models",
            "gemini_header",
        ),
        "groq" => ("https://api.groq.com/openai/v1/models", "bearer"),
        "openai" => ("https://api.openai.com/v1/models", "bearer"),
        "anthropic" => ("https://api.anthropic.com/v1/models", "anthropic"),
        "openrouter" => ("https://openrouter.ai/api/v1/models", "bearer"),
        _ => {
            return ConnectionTestDto {
                ok: false,
                latency_ms: t0.elapsed().as_millis() as u64,
                vision: false,
                tool_calling: false,
                message: format!("Unsupported provider '{prov}'"),
            };
        }
    };

    let Ok(url) = Url::parse(url_str) else {
        return ConnectionTestDto {
            ok: false,
            latency_ms: t0.elapsed().as_millis() as u64,
            vision: false,
            tool_calling: false,
            message: "Invalid provider URL".into(),
        };
    };

    let policy = EgressPolicy::new(vec![url.origin()], false);
    let Ok(client) = EgressClient::new(policy) else {
        return ConnectionTestDto {
            ok: false,
            latency_ms: t0.elapsed().as_millis() as u64,
            vision: false,
            tool_calling: false,
            message: "Failed to initialize HTTP egress client".into(),
        };
    };

    let Ok(base_req) = client.get(&url) else {
        return ConnectionTestDto {
            ok: false,
            latency_ms: t0.elapsed().as_millis() as u64,
            vision: false,
            tool_calling: false,
            message: "Egress policy blocked provider URL".into(),
        };
    };

    let req = match auth_kind {
        "gemini_header" => base_req.header("x-goog-api-key", key.expose()),
        "anthropic" => base_req
            .header("x-api-key", key.expose())
            .header("anthropic-version", "2023-06-01"),
        _ => base_req.header("Authorization", format!("Bearer {}", key.expose())),
    }
    .timeout(Duration::from_secs(8));

    let resp = req.send().await;
    let elapsed = t0.elapsed().as_millis() as u64;
    match resp {
        Ok(r) if r.status().is_success() => ConnectionTestDto {
            ok: true,
            latency_ms: elapsed,
            vision: true,
            tool_calling: true,
            message: format!("Verified (HTTP {})", r.status().as_u16()),
        },
        Ok(r) => {
            let code = r.status().as_u16();
            ConnectionTestDto {
                ok: false,
                latency_ms: elapsed,
                vision: false,
                tool_calling: false,
                message: match code {
                    401 | 403 => {
                        format!("Authentication failed (HTTP {code}) — check your API key")
                    }
                    429 => format!("Rate limited (HTTP {code}) — key is valid but quota exceeded"),
                    _ => format!("Provider returned HTTP {code}"),
                },
            }
        }
        Err(e) => ConnectionTestDto {
            ok: false,
            latency_ms: elapsed,
            vision: false,
            tool_calling: false,
            message: format!("Network error: {e}"),
        },
    }
}

#[tauri::command]
fn set_keychain_key(account: String, secret: String) -> Result<(), String> {
    OsKeychain
        .set(account.trim(), &Secret::new(secret))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_keychain_key(account: String) -> Result<(), String> {
    OsKeychain.delete(account.trim()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn start_task(
    state: tauri::State<'_, Arc<SharedDesktopState>>,
    prompt: String,
    provider: String,
    model: Option<String>,
    preset: String,
    guide: bool,
    dry_run: bool,
) -> Result<(), String> {
    let shared = Arc::clone(&state);
    launch_background_task(
        shared,
        prompt,
        parse_provider(&provider),
        model,
        parse_preset(&preset),
        guide,
        dry_run,
    )
}

fn launch_background_task(
    shared: Arc<SharedDesktopState>,
    prompt: String,
    prov: ProviderArg,
    model: Option<String>,
    preset: Preset,
    guide: bool,
    dry_run: bool,
) -> Result<(), String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let cfg = Config::load_or_default(&paths.config_file()).unwrap_or_default();

    {
        let mut r = shared.running.lock().map_err(|e| e.to_string())?;
        if *r {
            return Err("a task is already running; steer or stop it first".into());
        }
        *shared.progress.lock().map_err(|e| e.to_string())? = TaskProgress {
            started: Some(Instant::now()),
            ..TaskProgress::default()
        };
        *r = true;
    }

    let gate = Arc::new(ActuationGate::new());
    let session = SessionId::new();
    if let Ok(mut g) = shared.active_gate.lock() {
        *g = Arc::clone(&gate);
    }
    if let Ok(mut s) = shared.active_session.lock() {
        *s = Some(session);
    }
    push_desktop_event(&shared, format!("[command] {prompt}"));
    if let Ok(mut t) = shared.timings.lock() {
        t.clear();
    }
    if let Ok(mut c) = shared.caption.lock() {
        *c = "Choosing how to run the command".into();
    }

    let mut sub = shared.bus.subscribe();
    let shared_for_sub = Arc::clone(&shared);
    let mut listener = tauri::async_runtime::spawn(async move {
        while let Ok(env) = sub.recv().await {
            if env.session != session {
                continue;
            }
            let summary = match &env.kind {
                EventKind::SessionStarted {
                    provider, model, ..
                } => {
                    let route = if provider == "local" {
                        "Local · No model call".to_owned()
                    } else {
                        format!("{provider} · {model}")
                    };
                    if let Ok(mut task) = shared_for_sub.progress.lock() {
                        task.route = Some(route.clone());
                    }
                    Some(format!("[route] {route}"))
                }
                EventKind::ActionFinished {
                    action,
                    duration_ms,
                } => Some(format!("[complete] {} · {duration_ms} ms", action.tool)),
                EventKind::ActionFailed { error, .. } => Some(format!("[error] {error}")),
                EventKind::Narration { text } => {
                    if let Ok(mut c) = shared_for_sub.caption.lock() {
                        *c = text.clone();
                    }
                    Some(format!("[narration] {text}"))
                }
                EventKind::ActionStarted { action } => {
                    if let Ok(mut c) = shared_for_sub.caption.lock() {
                        *c = action.summary.clone();
                    }
                    Some(format!("[act] {}", action.summary))
                }
                EventKind::PolicyDecision {
                    action,
                    verdict,
                    reason,
                    ..
                } => Some(format!("[policy:{verdict:?}] {} ({reason})", action.tool)),
                EventKind::UserInterrupt { text } => Some(format!("[steering] {text}")),
                EventKind::UserTookOver { source } => {
                    Some(format!("[takeover] Physical {source:?} detected"))
                }
                EventKind::SessionEnded { outcome } => {
                    if let Ok(mut task) = shared_for_sub.progress.lock() {
                        task.outcome = Some(outcome.clone());
                    }
                    break;
                }
                _ => None,
            };
            if let Some(line) = summary {
                push_desktop_event(&shared_for_sub, line);
            }
        }
    });

    let run_args = RunArgs {
        prompt,
        provider: Some(prov),
        model,
        fallback_provider: None,
        fallback_model: None,
        base_url: None,
        api_key_account: None,
        backend: BackendArg::Auto,
        display: None,
        dry_run,
        guide,
        sandbox_xvfb: false,
        tts: false,
        max_steps: cfg.budget.max_steps,
        preset: Some(preset),
        auto_approve_sensitive: false,
        fixture: None,
        audit_dir: None,
        external_bus: Some((session, Arc::clone(&shared.bus))),
        external_gate: Some(gate),
        out_timings: Some(Arc::clone(&shared.timings)),
    };

    tauri::async_runtime::spawn(async move {
        let res = run::exec(run_args).await;
        // Drain the terminal event before exposing an idle task. Early setup
        // failures may not have published SessionEnded on the shared bus.
        if tokio::time::timeout(Duration::from_millis(250), &mut listener)
            .await
            .is_err()
        {
            listener.abort();
        }
        if let Ok(mut task) = shared.progress.lock() {
            if let Some(start) = task.started.take() {
                task.elapsed_ms = start.elapsed().as_millis() as u64;
            }
            if let Err(err) = res
                && !matches!(task.outcome, Some(Outcome::Failed(_)))
            {
                task.outcome = Some(Outcome::Failed(err.to_string()));
            }
            let result = task
                .outcome
                .get_or_insert_with(|| Outcome::Failed("No task result received".into()));
            let line = match result {
                Outcome::Done(text) => format!("[result] {text}"),
                Outcome::Failed(text) => format!("[failed] {text}"),
                Outcome::Stopped(_) => "[stopped] Command interrupted".into(),
            };
            push_desktop_event(&shared, line);
        }
        if let Ok(mut c) = shared.caption.lock() {
            *c = shared
                .progress
                .lock()
                .ok()
                .and_then(|task| match &task.outcome {
                    Some(Outcome::Done(text) | Outcome::Failed(text)) => Some(text.clone()),
                    Some(Outcome::Stopped(_)) => Some("Stopped".into()),
                    None => None,
                })
                .unwrap_or_else(|| "Ready".into());
        }
        if let Ok(mut session) = shared.active_session.lock() {
            *session = None;
        }
        if let Ok(mut r) = shared.running.lock() {
            *r = false;
        }
    });

    Ok(())
}

fn handle_control(shared: &SharedDesktopState, text: &str) -> bool {
    let Ok(gate) = shared.active_gate.lock() else {
        return false;
    };
    match text
        .trim()
        .trim_end_matches(['.', '!'])
        .to_ascii_lowercase()
        .as_str()
    {
        "stop" | "cancel" => {
            gate.stop();
        }
        "pause" => {
            gate.pause();
        }
        "resume" => {
            gate.resume();
        }
        _ => return false,
    }
    true
}

#[tauri::command]
fn steer_task(state: tauri::State<'_, Arc<SharedDesktopState>>, text: String) {
    if handle_control(&state, &text) {
        return;
    }
    if let Ok(guard) = state.active_session.lock()
        && let Some(sid) = *guard
    {
        state.bus.publish(sid, EventKind::UserInterrupt { text });
    }
}

#[tauri::command]
fn pause_task(state: tauri::State<'_, Arc<SharedDesktopState>>) {
    if let Ok(g) = state.active_gate.lock() {
        g.pause();
    }
}

#[tauri::command]
fn resume_task(state: tauri::State<'_, Arc<SharedDesktopState>>) {
    if let Ok(g) = state.active_gate.lock() {
        g.resume();
    }
    if let Ok(s) = state.active_session.lock()
        && let Some(sid) = *s
    {
        state.bus.publish(sid, EventKind::Resumed);
    }
}

#[tauri::command]
fn stop_task(state: tauri::State<'_, Arc<SharedDesktopState>>) {
    studio::send(&state, "stop");
    if let Ok(g) = state.active_gate.lock() {
        g.stop();
    }
    if let Ok(s) = state.active_session.lock()
        && let Some(sid) = *s
    {
        state.bus.publish(
            sid,
            EventKind::Stop {
                reason: StopReason::StopButton,
            },
        );
    }
}

#[tauri::command]
fn get_runtime_snapshot(state: tauri::State<'_, Arc<SharedDesktopState>>) -> RuntimeSnapshot {
    let is_running = state.running.lock().map(|g| *g).unwrap_or(false);
    let gate_state = state
        .active_gate
        .lock()
        .map(|g| g.state())
        .unwrap_or(GateState::Running);
    let status = if !is_running {
        "idle"
    } else {
        match gate_state {
            GateState::Running => "running",
            GateState::Paused => "paused",
            GateState::Stopped => "stopped",
        }
    };
    let voice_listening = state
        .voice_handle
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false);
    let voice_muted = state.voice_muted.load(Ordering::Relaxed);
    let voice_stage = if !voice_listening {
        "idle".to_owned()
    } else if voice_muted {
        "muted".to_owned()
    } else {
        state
            .voice_stage
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|_| "listening".into())
    };
    let voice_partial = state
        .voice_partial
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default();
    let caption = state
        .caption
        .lock()
        .map(|c| c.clone())
        .unwrap_or_else(|_| "Ready".into());
    let (last_outcome, outcome_kind, route, elapsed_ms) = state
        .progress
        .lock()
        .map(|task| {
            let (message, kind) = match task.outcome.as_ref() {
                Some(Outcome::Done(text)) => (Some(text.clone()), Some("done")),
                Some(Outcome::Failed(text)) => (Some(text.clone()), Some("failed")),
                Some(Outcome::Stopped(_)) => {
                    (Some("Command interrupted".to_owned()), Some("stopped"))
                }
                None => (None, None),
            };
            let elapsed = task
                .started
                .map(|start| start.elapsed().as_millis() as u64)
                .unwrap_or(task.elapsed_ms);
            (message, kind, task.route.clone(), elapsed)
        })
        .unwrap_or_default();
    let events = state.events.lock().map(|e| e.clone()).unwrap_or_default();
    let timings = state.timings.lock().map(|t| t.clone()).unwrap_or_default();

    RuntimeSnapshot {
        status: status.to_owned(),
        voice_session: state.studio.lock().ok().and_then(|s| {
            s.as_ref()
                .map(|s| (s.label.clone(), s.awake, s.transcript.clone()))
        }),
        voice_listening,
        voice_stage,
        voice_partial,
        voice_muted,
        caption,
        last_outcome,
        outcome_kind,
        route,
        elapsed_ms,
        events,
        timings,
    }
}

#[derive(Clone, Debug, Serialize)]
struct Activity {
    text: String,
    at_ms: u64,
}

#[tauri::command]
fn set_app_zoom(window: tauri::WebviewWindow, percent: u16) -> Result<(), String> {
    window
        .set_zoom(f64::from(percent.clamp(70, 160)) / 100.0)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn choose_photo() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let result = std::process::Command::new("zenity")
            .args([
                "--file-selection",
                "--title=Select a photo for local background removal",
                "--file-filter=Photos | *.jpg *.jpeg *.png *.JPG *.JPEG *.PNG",
            ])
            .output()
            .map_err(|e| format!("Cannot open Zenity file picker ({e})"))?;
        if result.status.code() == Some(1) {
            return Ok(None);
        }
        if !result.status.success() {
            return Err("File picker failed".into());
        }
        let path = String::from_utf8(result.stdout).map_err(|_| "Unsupported file name")?;
        let path = path.strip_suffix('\n').unwrap_or(&path);
        if !Path::new(path).is_absolute() || path.contains(['"', '\r', '\n']) {
            return Err("Unsupported file name".into());
        }
        Ok(Some(path.to_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn push_desktop_event(shared: &SharedDesktopState, line: String) {
    if let Ok(mut list) = shared.events.lock() {
        let at_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        list.push(Activity { text: line, at_ms });
        if list.len() > 400 {
            let drain = list.len() - 400;
            list.drain(0..drain);
        }
    }
}

fn start_voice_inner(
    shared: Arc<SharedDesktopState>,
    provider: &str,
    guide: bool,
    workflow: Option<String>,
    model: Option<String>,
) -> Result<bool, String> {
    if let Some(mode) = &workflow
        && (guide
            || !matches!(
                mode.as_str(),
                "/workflow" | "/workflow --model" | "/workflow --ollama" | "/workflow --local"
            ))
    {
        return Err("Unsupported voice workflow mode".into());
    }
    // Serialize microphone startup so the voice button and hotkey cannot race.
    let mut slot = shared.voice_handle.lock().map_err(|e| e.to_string())?;
    if slot.is_some() {
        return Err("Voice Mode is already listening".into());
    }

    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let cfg = Config::load_or_default(&paths.config_file()).map_err(|e| e.to_string())?;
    let stt: Arc<dyn freefall_voice::SttEngine> =
        match freefall_voice::ResidentWhisper::discover_for_voice(true) {
            Some(local) => Arc::new(local),
            None => build_stt_engine(SttModeArg::Local, &cfg).map_err(|e| e.to_string())?,
        };
    let engine = stt.name().to_owned();
    let voice_session = SessionId::new();
    let (handle, mut rx) = start_live_voice(
        stt,
        VadConfig::default(),
        true,
        None,
        Arc::clone(&shared.bus),
        voice_session,
        None,
    )
    .map_err(|e| e.to_string())?;

    let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let prov = parse_provider(provider);
    let preset = cfg.preset;
    // The same wake listener handles local media and the existing agent. Explicit
    // Guide and workflow scopes must never be bypassed by a local edit.
    studio::start(
        &shared,
        &paths.data_dir,
        engine.contains("cuda"),
        guide || workflow.is_some(),
        move |state, text| {
            if handle_control(state, &text) {
                return;
            }
            if state.running.lock().map(|r| *r).unwrap_or(true) {
                if let Ok(session) = state.active_session.lock()
                    && let Some(id) = *session
                {
                    state.bus.publish(id, EventKind::UserInterrupt { text });
                }
                return;
            }
            let prompt = match workflow.as_deref() {
                Some(prefix) => format!("{prefix} {text}"),
                None => text,
            };
            if let Err(error) = launch_background_task(
                Arc::clone(state),
                prompt,
                prov,
                model.clone(),
                preset,
                guide,
                false,
            ) {
                push_desktop_event(state, format!("[failed] {error}"));
            }
        },
    )?;
    *slot = Some(handle);
    drop(slot);
    shared.voice_muted.store(false, Ordering::Relaxed);
    if let Ok(mut st) = shared.voice_stage.lock() {
        *st = "listening".into();
    }
    if let Ok(mut p) = shared.voice_partial.lock() {
        p.clear();
    }
    push_desktop_event(&shared, format!("[system] Voice Mode started · {engine}"));

    tauri::async_runtime::spawn(async move {
        while let Some(ev) = rx.recv().await {
            if generation != shared.generation.load(Ordering::SeqCst) {
                return;
            }
            if shared.voice_muted.load(Ordering::Relaxed) {
                continue;
            }
            let text = match ev {
                VoiceOutput::SpeechStarted(_) => {
                    if let Ok(mut st) = shared.voice_stage.lock() {
                        *st = "hearing".into();
                    }
                    continue;
                }
                VoiceOutput::Partial { text, .. } => {
                    if let Ok(mut st) = shared.voice_stage.lock() {
                        *st = "processing".into();
                    }
                    if let Ok(mut p) = shared.voice_partial.lock() {
                        *p = text.clone();
                    }
                    continue;
                }
                VoiceOutput::Final { text, .. } => {
                    if let Ok(mut st) = shared.voice_stage.lock() {
                        *st = "listening".into();
                    }
                    if let Ok(mut p) = shared.voice_partial.lock() {
                        p.clear();
                    }
                    text
                }
            };
            let trimmed = text.trim().to_owned();
            if trimmed.is_empty() {
                continue;
            }
            studio::send(&shared, &trimmed);
        }
        if generation != shared.generation.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(mut st) = shared.voice_stage.lock() {
            *st = "idle".into();
        }
    });

    Ok(true)
}

fn stop_voice_inner(shared: &SharedDesktopState) -> Result<bool, String> {
    let mut slot = shared.voice_handle.lock().map_err(|e| e.to_string())?;
    shared.generation.fetch_add(1, Ordering::SeqCst);
    if shared
        .studio
        .lock()
        .map_err(|e| e.to_string())?
        .take()
        .is_some()
        && shared
            .active_session
            .lock()
            .map_err(|e| e.to_string())?
            .is_none()
    {
        if let Ok(mut r) = shared.running.lock() {
            *r = false;
        }
        if let Ok(mut p) = shared.progress.lock() {
            *p = TaskProgress::default();
        }
        if let Ok(mut c) = shared.caption.lock() {
            *c = "Ready".into();
        }
    }
    if let Some(existing) = slot.take() {
        existing.stop();
        push_desktop_event(shared, "[system] Voice Mode stopped".into());
    }
    shared.voice_muted.store(false, Ordering::Relaxed);
    if let Ok(mut st) = shared.voice_stage.lock() {
        *st = "idle".into();
    }
    if let Ok(mut p) = shared.voice_partial.lock() {
        p.clear();
    }
    Ok(false)
}

#[tauri::command]
async fn start_voice_mode(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<SharedDesktopState>>,
    provider: String,
    guide: bool,
    workflow: Option<String>,
    model: Option<String>,
) -> Result<bool, String> {
    let result = start_voice_inner(Arc::clone(&state), &provider, guide, workflow, model)?;
    if app.get_webview_window("voice-hud").is_none() {
        let hud = tauri::WebviewWindowBuilder::new(
            &app,
            "voice-hud",
            tauri::WebviewUrl::App("index.html#voice-hud".into()),
        )
        .title("Freefall Voice")
        .inner_size(390., 116.)
        .resizable(false)
        .focused(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .build();
        if let Err(e) = hud {
            push_desktop_event(&state, format!("[system] HUD unavailable {e}"));
        }
    }
    Ok(result)
}

#[tauri::command]
fn stop_voice_mode(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<SharedDesktopState>>,
) -> Result<bool, String> {
    if let Some(hud) = app.get_webview_window("voice-hud") {
        let _ = hud.destroy();
    }
    stop_voice_inner(&state)
}

#[tauri::command]
fn set_voice_muted(
    state: tauri::State<'_, Arc<SharedDesktopState>>,
    muted: bool,
) -> Result<bool, String> {
    state.voice_muted.store(muted, Ordering::Relaxed);
    if muted && let Ok(mut p) = state.voice_partial.lock() {
        p.clear();
    }
    push_desktop_event(
        &state,
        if muted {
            "[system] Voice Mode muted".into()
        } else {
            "[system] Voice Mode unmuted".into()
        },
    );
    Ok(muted)
}

#[tauri::command]
fn clear_activity_log(state: tauri::State<'_, Arc<SharedDesktopState>>) {
    if let Ok(mut ev) = state.events.lock() {
        ev.clear();
    }
}

#[tauri::command]
async fn toggle_voice_listener(
    app: tauri::AppHandle,
    state: tauri::State<'_, Arc<SharedDesktopState>>,
    provider: String,
    guide: bool,
) -> Result<bool, String> {
    let active = state
        .voice_handle
        .lock()
        .map(|g| g.is_some())
        .unwrap_or(false);
    if active {
        stop_voice_mode(app, state)
    } else {
        start_voice_mode(app, state, provider, guide, None, None).await
    }
}

#[tauri::command]
fn list_notes() -> Result<Vec<NoteDto>, String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let store = AppNotesStore::new(paths.notes_dir());
    let entries = store.list().map_err(|e| e.to_string())?;
    Ok(entries
        .into_iter()
        .map(|e| NoteDto {
            app: e.app,
            content: e.content,
        })
        .collect())
}

#[tauri::command]
fn save_note(app: String, content: String) -> Result<(), String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let store = AppNotesStore::new(paths.notes_dir());
    store.save(&app, &content).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn delete_note(app: String) -> Result<(), String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let store = AppNotesStore::new(paths.notes_dir());
    store.delete(&app).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn list_audit_sessions() -> Result<Vec<AuditSessionSummary>, String> {
    let dir = AppPaths::detect().map_err(|e| e.to_string())?.audit_dir();
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("jsonl"))
        .collect();
    files.sort();
    files.reverse();

    Ok(files
        .into_iter()
        .take(50)
        .map(|p| {
            let filename = p
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("session.jsonl")
                .to_owned();
            match verify_chain(&p) {
                Ok(n) => AuditSessionSummary {
                    filename,
                    path: p.display().to_string(),
                    verified_records: Some(n),
                    error: None,
                },
                Err(e) => AuditSessionSummary {
                    filename,
                    path: p.display().to_string(),
                    verified_records: None,
                    error: Some(e.to_string()),
                },
            }
        })
        .collect())
}

#[tauri::command]
fn load_audit_timeline(path: String) -> Result<Vec<AuditTimelineItem>, String> {
    let records = read_verified(Path::new(&path)).map_err(|e| e.to_string())?;
    Ok(records
        .into_iter()
        .map(|r| {
            let detail = serde_json::to_string(&r.event).unwrap_or_default();
            let short_detail: String = detail.chars().take(180).collect();
            AuditTimelineItem {
                seq: r.seq,
                at: r.at.to_string(),
                event: r.event.name().to_owned(),
                hash_prefix: r.hash.chars().take(12).collect(),
                detail: short_detail,
            }
        })
        .collect())
}

#[tauri::command]
fn get_environment_profile(preferred_id: Option<String>) -> ResolvedEnvironment {
    run::resolve_host_environment(preferred_id.as_deref(), Some("Ctrl+Shift+Space"))
}

#[tauri::command]
fn list_builtin_environments() -> Vec<EnvironmentProfile> {
    EnvironmentDetector::builtin_profiles()
}

#[tauri::command]
fn save_environment_override(profile: EnvironmentProfile) -> Result<String, String> {
    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let path = paths.environment_override_file();
    profile.save_to_path(&path).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn preview_environment_prompt(profile: EnvironmentProfile) -> String {
    profile.render_for_prompt()
}

#[tauri::command]
fn delete_all_audits() -> Result<usize, String> {
    let dir = AppPaths::detect().map_err(|e| e.to_string())?.audit_dir();
    let mut removed = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("jsonl")
                && std::fs::remove_file(&p).is_ok()
            {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

fn main() {
    let shared = Arc::new(SharedDesktopState::default());
    let tray_shared = Arc::clone(&shared);

    tauri::Builder::default()
        .manage(shared)
        .setup(move |app| {
            let show_i = MenuItem::with_id(app, "show", "Show Freefall", true, None::<&str>)?;
            let stop_i = MenuItem::with_id(app, "stop", "Emergency STOP", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &stop_i, &quit_i])?;

            let st = Arc::clone(&tray_shared);
            let mut tray =
                TrayIconBuilder::new()
                    .menu(&menu)
                    .on_menu_event(move |app_handle, event| match event.id.as_ref() {
                        "show" => {
                            if let Some(win) = app_handle.get_webview_window("main") {
                                let _ = win.show();
                                let _ = win.set_focus();
                            }
                        }
                        "stop" => {
                            if let Ok(g) = st.active_gate.lock() {
                                g.stop();
                            }
                        }
                        "quit" => {
                            if let Ok(g) = st.active_gate.lock() {
                                g.stop();
                            }
                            app_handle.exit(0);
                        }
                        _ => {}
                    });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let _ = tray.build(app);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            set_app_zoom,
            choose_photo,
            get_doctor_report,
            get_config,
            save_config,
            acknowledge_first_run,
            list_profiles,
            list_local_models,
            test_provider_connection,
            set_keychain_key,
            delete_keychain_key,
            start_task,
            steer_task,
            pause_task,
            resume_task,
            stop_task,
            get_runtime_snapshot,
            toggle_voice_listener,
            start_voice_mode,
            stop_voice_mode,
            set_voice_muted,
            clear_activity_log,
            list_notes,
            save_note,
            delete_note,
            list_audit_sessions,
            load_audit_timeline,
            delete_all_audits,
            get_environment_profile,
            list_builtin_environments,
            save_environment_override,
            preview_environment_prompt,
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| {
            eprintln!("Freefall desktop failed to launch: {e}");
        });
}
