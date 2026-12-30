use std::fs;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn cli_run_creates_verifiable_audit_chain_and_doctor_succeeds() {
    let bin = env!("CARGO_BIN_EXE_freefall");
    let dir = TempDir::new().expect("tempdir");

    let run = Command::new(bin)
        .args(["run", "Open a quick note", "--audit-dir"])
        .arg(dir.path())
        .output()
        .expect("run freefall");
    assert!(
        run.status.success(),
        "run failed: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        stdout.contains("chain verified:"),
        "unexpected stdout: {stdout}"
    );

    let mut jsonl_files = fs::read_dir(dir.path())
        .expect("read audit dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "jsonl"))
        .collect::<Vec<_>>();
    assert_eq!(jsonl_files.len(), 1);
    let audit_file = jsonl_files.pop().expect("one file");

    let verify = Command::new(bin)
        .args(["audit", "verify"])
        .arg(&audit_file)
        .output()
        .expect("verify");
    assert!(
        verify.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verify.stderr)
    );

    let show = Command::new(bin)
        .args(["audit", "show"])
        .arg(&audit_file)
        .output()
        .expect("show");
    assert!(show.status.success());
    let show_out = String::from_utf8_lossy(&show.stdout);
    assert!(show_out.contains("session_started"));
    assert!(show_out.contains("session_ended"));

    let doc = Command::new(bin).arg("doctor").output().expect("doctor");
    assert!(
        doc.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&doc.stderr)
    );
    let doc_out = String::from_utf8_lossy(&doc.stdout);
    assert!(doc_out.contains("Freefall Doctor"));
}

#[test]
fn unsupported_local_request_never_falls_back_to_inference() {
    let bin = env!("CARGO_BIN_EXE_freefall");
    let result = Command::new(bin)
        .args(["run", "explain how to open a browser", "--local-only"])
        .output()
        .expect("invoke local-only route");
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no model called"));
    let unmatched = Command::new(bin)
        .args([
            "run",
            "/workflow --local remove background somehow",
            "--provider",
            "gemini",
        ])
        .output()
        .expect("run unmatched workflow");
    assert!(!unmatched.status.success());
    let stderr = String::from_utf8_lossy(&unmatched.stderr);
    assert!(
        stderr.contains("no model called"),
        "unexpected stderr: {stderr}"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn native_launch_checks_outcome_and_requires_terminal_approval() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new().expect("fixture");
    let path = dir.path();
    let shim = path.join("hyprctl");
    fs::write(&shim,r#"#!/bin/sh
case "$1" in
  activewindow) if [ -s "$HOME/active" ]; then /usr/bin/cat "$HOME/active"; else echo '{"class":"mock","address":"0xaa"}'; fi ;;
  dispatch)
    case "$2" in
      *omarchy-launch-browser*) app=firefox ;;
      *nautilus*) app=org.gnome.nautilus ;;
      *xdg-terminal-exec*) app=foot ;;
      *) exit 1 ;;
    esac
    printf '{"class":"%s","address":"0xbb"}' "$app" > "$HOME/active"
    echo ok ;;
  *) echo '[]' ;;
esac
"#).expect("mock compositor");
    fs::set_permissions(&shim, fs::Permissions::from_mode(0o700)).expect("executable");
    let run = |prompt: &str, approve: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_freefall"));
        cmd.env_clear()
            .env("HOME", path)
            .env("PATH", path)
            .env("HYPRLAND_INSTANCE_SIGNATURE", "fixture")
            .env("WAYLAND_DISPLAY", "test")
            .env(
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/nonexistent-freefall-bus",
            )
            .args(["run", prompt, "--local-only", "--audit-dir"])
            .arg(path);
        if approve {
            cmd.arg("--auto-approve-sensitive");
        }
        cmd.output().expect("test command")
    };
    let rejected = run("open terminal", false);
    assert!(
        !rejected.status.success(),
        "{}",
        String::from_utf8_lossy(&rejected.stdout)
    );
    assert!(!path.join("active").exists());
    for goal in ["open terminal", "open browser", "open files"] {
        fs::write(path.join("active"), "").expect("reset mock");
        let out = run(goal, true);
        assert!(
            out.status.success(),
            "{goal}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(String::from_utf8_lossy(&out.stdout).contains("Verified Launch"));
    }
}
