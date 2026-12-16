#![cfg(target_os = "linux")]

use freefall_capture::CaptureBackend;
use freefall_core::EventBus;
use freefall_input::{HumanActuator, MotionConfig};
use freefall_platform_linux::x11::{X11Capture, X11Input, X11Overlay, X11TakeoverMonitor};
use freefall_policy::{ActionContext, MouseButton, PolicyEngine, PolicyOutcome, ProposedAction};
use freefall_types::{ActuationGate, SessionId};
use std::fs;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn has_bin(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
        .unwrap_or(false)
}

fn has_tkinter() -> bool {
    Command::new("python3")
        .args(["-c", "import tkinter"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[tokio::test]
async fn x11_xvfb_capture_click_type_and_takeover_smoke() {
    if !has_bin("Xvfb") || !has_bin("python3") || !has_tkinter() {
        return;
    }

    let disp_num = 193;
    let disp = format!(":{disp_num}");
    let _xvfb = ChildGuard(
        Command::new("Xvfb")
            .args([&disp, "-screen", "0", "800x600x24", "-nolisten", "tcp"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn Xvfb"),
    );

    // Wait for Xvfb socket.
    let sock = format!("/tmp/.X11-unix/X{disp_num}");
    for _ in 0..40 {
        if std::path::Path::new(&sock).exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let tmp = TempDir::new().expect("tempdir");
    let ready_file = tmp.path().join("ready");
    let out_file = tmp.path().join("result.txt");
    let py_script = r##"
import sys, tkinter as tk
ready_path, out_path = sys.argv[1], sys.argv[2]
root = tk.Tk()
root.geometry("800x600+0+0")
root.overrideredirect(True)
root.configure(bg="#1e293b")
entry = tk.Entry(root, font=("Sans", 20))
entry.place(x=100, y=100, width=400, height=60)
def on_save():
    with open(out_path, "w") as f:
        f.write(entry.get())
    root.quit()
btn = tk.Button(root, text="SAVE", command=on_save, bg="#2563eb", fg="white")
btn.place(x=100, y=220, width=200, height=80)
root.update()
root.focus_force()
with open(ready_path, "w") as f:
    f.write("ok")
root.mainloop()
"##;
    let _app = ChildGuard(
        Command::new("python3")
            .args([
                "-c",
                py_script,
                ready_file.to_str().expect("utf8"),
                out_file.to_str().expect("utf8"),
            ])
            .env("DISPLAY", &disp)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn tkinter"),
    );

    for _ in 0..80 {
        if ready_file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(ready_file.exists(), "tkinter app did not become ready");
    tokio::time::sleep(Duration::from_millis(100)).await;

    let cap = X11Capture::connect(Some(&disp)).expect("X11Capture");
    let frame = cap.capture().expect("capture");
    assert_eq!((frame.width, frame.height), (800, 600));
    assert!(frame.rgba.iter().any(|&b| b != 0 && b != 255));

    // Overlay gracefully reports inactive when no compositor runs under plain Xvfb.
    let overlay = X11Overlay::connect(Some(&disp)).expect("X11Overlay");
    assert!(!overlay.is_active());

    let gate = Arc::new(ActuationGate::new());
    let bus = Arc::new(EventBus::new());
    let monitor = X11TakeoverMonitor::start(Some(&disp), gate.clone(), bus, SessionId::new())
        .expect("takeover monitor");

    let input = X11Input::connect(Some(&disp)).expect("X11Input");
    let mut act = HumanActuator::new(
        input,
        MotionConfig {
            speed_px_per_sec: 4000.0,
            step_interval: Duration::from_millis(2),
            key_interval: Duration::from_millis(5),
        },
    );
    let policy = PolicyEngine::new();
    let ctx = ActionContext::default();

    // 1. Click inside the Entry widget at (250, 130).
    let PolicyOutcome::Allow(click_entry) = policy.evaluate(
        ProposedAction::Click {
            x: 250.0,
            y: 130.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: None,
            element_id: None,
        },
        &ctx,
    ) else {
        panic!("expected Allow");
    };
    act.execute(&click_entry, &gate, |_, _| {})
        .await
        .expect("click entry");

    // 2. Type text — must NOT trigger false takeover from XTEST!
    let PolicyOutcome::Allow(type_hello) = policy.evaluate(
        ProposedAction::TypeText {
            text: "hello x11".into(),
        },
        &ctx,
    ) else {
        panic!("expected Allow");
    };
    act.execute(&type_hello, &gate, |_, _| {})
        .await
        .expect("type text");

    // 3. Click the SAVE button at (200, 260).
    let PolicyOutcome::Allow(click_save) = policy.evaluate(
        ProposedAction::Click {
            x: 200.0,
            y: 260.0,
            button: MouseButton::Left,
            clicks: 1,
            target_label: Some("Save".into()),
            element_id: None,
        },
        &ctx,
    ) else {
        panic!("expected Allow");
    };
    act.execute(&click_save, &gate, |_, _| {})
        .await
        .expect("click save");

    // Wait briefly for tkinter to flush result.txt.
    for _ in 0..20 {
        if out_file.exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    monitor.stop();
    assert_eq!(gate.state(), freefall_types::GateState::Running);
    let written = fs::read_to_string(&out_file).expect("tkinter wrote result");
    assert_eq!(written, "hello x11");
}
