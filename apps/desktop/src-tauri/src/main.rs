#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Tauri 2 desktop backend for Freefall (`apps/desktop`).
//!
//! Bridges the React/TypeScript UI to `freefall_app`, `freefall_core`, and `freefall_voice`
//! strictly over Tauri IPC (CSP disables all direct webview network connections).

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
use freefall_types::{ActuationGate, EventKind, GateState, SessionId, StopReason};
use freefall_voice::{LiveVoiceHandle, VadConfig, VoiceOutput, start_live_voice};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Manager;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use url::Url;

struct SharedDesktopState {
    bus: Arc<EventBus>,
    active_gate: Mutex<Arc<ActuationGate>>,
    active_session: Mutex<Option<SessionId>>,
    running: Mutex<bool>,
    caption: Mutex<String>,
    last_outcome: Mutex<Option<String>>,
    events: Mutex<Vec<String>>,
    timings: Arc<Mutex<Vec<StepTiming>>>,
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
            last_outcome: Mutex::new(None),
            events: Mutex::new(Vec::new()),
            timings: Arc::new(Mutex::new(Vec::new())),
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
    voice_listening: bool,
    voice_stage: String,
    voice_partial: String,
    voice_muted: bool,
    caption: String,
    last_outcome: Option<String>,
    events: Vec<String>,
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
    {
        let mut r = shared.running.lock().map_err(|e| e.to_string())?;
        if *r {
            return Err("a task is already running; steer or stop it first".into());
        }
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
    if let Ok(mut ev) = shared.events.lock() {
        ev.push(format!("[command] {prompt}"));
        if ev.len() > 400 {
            let drain = ev.len() - 400;
            ev.drain(0..drain);
        }
    }
    if let Ok(mut t) = shared.timings.lock() {
        t.clear();
    }
    if let Ok(mut c) = shared.caption.lock() {
        *c = prompt.chars().take(48).collect();
    }

    let mut sub = shared.bus.subscribe();
    let shared_for_sub = Arc::clone(&shared);
    tauri::async_runtime::spawn(async move {
        while let Ok(env) = sub.recv().await {
            if env.session != session {
                continue;
            }
            let summary = match &env.kind {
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
                    if let Ok(mut lo) = shared_for_sub.last_outcome.lock() {
                        *lo = Some(format!("{outcome:?}"));
                    }
                    break;
                }
                _ => None,
            };
            if let Some(line) = summary
                && let Ok(mut list) = shared_for_sub.events.lock()
            {
                list.push(line);
                if list.len() > 200 {
                    list.remove(0);
                }
            }
        }
    });

    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let cfg = Config::load_or_default(&paths.config_file()).unwrap_or_default();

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
        tts: cfg.voice.tts_enabled,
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
        if let Err(err) = res {
            if let Ok(mut lo) = shared.last_outcome.lock() {
                *lo = Some(format!("Error: {err}"));
            }
            if let Ok(mut ev) = shared.events.lock() {
                ev.push(format!("[error] {err}"));
            }
        }
        if let Ok(mut r) = shared.running.lock() {
            *r = false;
        }
        if let Ok(mut c) = shared.caption.lock() {
            *c = "Ready".into();
        }
    });

    Ok(())
}

#[tauri::command]
fn steer_task(state: tauri::State<'_, Arc<SharedDesktopState>>, text: String) {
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
    let last_outcome = state.last_outcome.lock().ok().and_then(|o| o.clone());
    let events = state.events.lock().map(|e| e.clone()).unwrap_or_default();
    let timings = state.timings.lock().map(|t| t.clone()).unwrap_or_default();

    RuntimeSnapshot {
        status: status.to_owned(),
        voice_listening,
        voice_stage,
        voice_partial,
        voice_muted,
        caption,
        last_outcome,
        events,
        timings,
    }
}

fn push_desktop_event(shared: &SharedDesktopState, line: String) {
    if let Ok(mut list) = shared.events.lock() {
        list.push(line);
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
) -> Result<bool, String> {
    {
        let slot = shared.voice_handle.lock().map_err(|e| e.to_string())?;
        if slot.is_some() {
            shared.voice_muted.store(false, Ordering::Relaxed);
            return Ok(true);
        }
    }

    let paths = AppPaths::detect().map_err(|e| e.to_string())?;
    let cfg = Config::load_or_default(&paths.config_file()).map_err(|e| e.to_string())?;
    let stt = build_stt_engine(SttModeArg::Auto, &cfg).map_err(|e| e.to_string())?;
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

    if let Ok(mut slot) = shared.voice_handle.lock() {
        *slot = Some(handle);
    }
    shared.voice_muted.store(false, Ordering::Relaxed);
    if let Ok(mut st) = shared.voice_stage.lock() {
        *st = "listening".into();
    }
    if let Ok(mut p) = shared.voice_partial.lock() {
        p.clear();
    }
    push_desktop_event(&shared, "[system] Voice Mode started (hands-free)".into());

    let prov = parse_provider(provider);
    let preset = cfg.preset;
    tauri::async_runtime::spawn(async move {
        while let Some(ev) = rx.recv().await {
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
            let already_running = shared.running.lock().map(|g| *g).unwrap_or(false);
            if already_running {
                if let Ok(s) = shared.active_session.lock()
                    && let Some(sid) = *s
                {
                    shared.bus.publish(
                        sid,
                        EventKind::UserInterrupt {
                            text: trimmed.clone(),
                        },
                    );
                }
            } else {
                let _ = launch_background_task(
                    Arc::clone(&shared),
                    trimmed,
                    prov,
                    None,
                    preset,
                    guide,
                    false,
                );
            }
        }
        if let Ok(mut st) = shared.voice_stage.lock() {
            *st = "idle".into();
        }
    });

    Ok(true)
}

fn stop_voice_inner(shared: &SharedDesktopState) -> Result<bool, String> {
    let mut slot = shared.voice_handle.lock().map_err(|e| e.to_string())?;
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
    state: tauri::State<'_, Arc<SharedDesktopState>>,
    provider: String,
    guide: bool,
) -> Result<bool, String> {
    start_voice_inner(Arc::clone(&state), &provider, guide)
}

#[tauri::command]
fn stop_voice_mode(state: tauri::State<'_, Arc<SharedDesktopState>>) -> Result<bool, String> {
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
        stop_voice_inner(&state)
    } else {
        start_voice_inner(Arc::clone(&state), &provider, guide)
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
            get_doctor_report,
            get_config,
            save_config,
            acknowledge_first_run,
            list_profiles,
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
