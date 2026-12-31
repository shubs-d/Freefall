//! Voice Mode wake gate and local actions. Other requests use the existing task router.
use super::*;
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command, Stdio};

pub(super) struct Session {
    input: ChildStdin,
    pub label: String,
    pub awake: bool,
    pub transcript: String,
}

pub(super) fn send(state: &SharedDesktopState, text: &str) -> bool {
    if let Ok(mut guard) = state.studio.lock()
        && let Some(session) = guard.as_mut()
    {
        if writeln!(session.input, "{}", serde_json::Value::from(text)).is_err() {
            push_desktop_event(state, "[failed] Local worker disconnected".into());
        }
        return true;
    }
    false
}

pub(super) fn start(
    state: &Arc<SharedDesktopState>,
    data: &Path,
    cuda: bool,
    scoped: bool,
    delegate: impl Fn(&Arc<SharedDesktopState>, String) + Send + 'static,
) -> Result<(), String> {
    let mut child = Command::new("python3")
        .args(["-I", "-u", "-c", include_str!("studio.py")])
        .arg(data)
        .env("FF_SCOPED", if scoped { "1" } else { "0" })
        .arg(if cuda { "cuda" } else { "cpu" })
        .env("FF_SEGMENT", include_str!("../../../cli/src/segment.py"))
        .env("FF_CAPTIONS", include_str!("captions.py"))
        .env("FF_ORBIT", include_str!("orbit.py"))
        .env("OMP_NUM_THREADS", "1")
        .env("OPENBLAS_NUM_THREADS", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let input = child.stdin.take().ok_or("No local command channel")?;
    let output = child.stdout.take().ok_or("No local activity channel")?;
    let label = if cuda { "CUDA voice" } else { "CPU voice" }.to_string();
    *state.studio.lock().map_err(|e| e.to_string())? = Some(Session {
        input,
        label,
        awake: false,
        transcript: String::new(),
    });
    let weak = Arc::downgrade(state);
    let generation = state.generation.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let Some(state) = weak.upgrade() else { break };
            if generation != state.generation.load(Ordering::SeqCst) {
                break;
            }
            if let Ok([kind, text]) = serde_json::from_str::<[String; 2]>(&line) {
                if kind == "agent" {
                    if let Ok(mut slot) = state.studio.lock()
                        && let Some(session) = slot.as_mut()
                    {
                        session.awake = true;
                        session.transcript = text.clone();
                    }
                    delegate(&state, text);
                } else {
                    if kind == "stop"
                        && let Ok(gate) = state.active_gate.lock()
                    {
                        gate.stop();
                    }
                    update(&state, &kind, &text);
                }
            }
        }
        let _ = child.wait();
        if let Some(state) = weak.upgrade()
            && generation == state.generation.load(Ordering::SeqCst)
        {
            update(&state, "error", "Local voice worker exited");
            let _ = stop_voice_inner(&state);
        }
    });
    Ok(())
}

fn update(state: &SharedDesktopState, kind: &str, text: &str) {
    if let Ok(mut slot) = state.studio.lock()
        && let Some(session) = slot.as_mut()
    {
        match kind {
            "sleep" | "stop" => {
                session.awake = false;
                session.transcript.clear();
            }
            "awake" | "start" => {
                session.awake = true;
                session.transcript = if kind == "awake" {
                    "Hey Freefall".into()
                } else {
                    text.into()
                };
            }
            _ => (),
        }
    }
    if state.active_session.lock().is_ok_and(|id| id.is_some()) {
        return;
    }
    if let Ok(mut c) = state.caption.lock() {
        *c = text.to_owned();
    }
    let tag = match kind {
        "start" => {
            if let Ok(mut r) = state.running.lock() {
                *r = true;
            }
            if let Ok(mut p) = state.progress.lock() {
                *p = TaskProgress {
                    started: Some(Instant::now()),
                    route: Some("Voice Mode · local only".into()),
                    ..Default::default()
                };
            }
            "command"
        }
        "stop" | "done" | "error" => {
            if let Ok(mut p) = state.progress.lock() {
                if let Some(t) = p.started.take() {
                    p.elapsed_ms = t.elapsed().as_millis() as u64;
                }
                p.outcome = Some(match kind {
                    "stop" => Outcome::Stopped(StopReason::UserCommand),
                    "error" => Outcome::Failed(text.into()),
                    _ => Outcome::Done(text.into()),
                });
            }
            if let Ok(mut r) = state.running.lock() {
                *r = false;
            }
            match kind {
                "error" => "failed",
                "stop" => "stopped",
                _ => "result",
            }
        }
        "progress" => "act",
        _ => "system",
    };
    push_desktop_event(state, format!("[{tag}] {text}"));
}
