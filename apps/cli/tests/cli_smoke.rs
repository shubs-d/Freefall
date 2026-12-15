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
