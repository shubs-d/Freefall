//! Run with the disposable GTK fixture from evals/omarchy_smoke.sh.
#![cfg(target_os = "linux")]
use freefall_platform_linux::a11y::snapshot_for_window;
#[test]
#[ignore = "requires a focused GTK fixture on a live session bus"]
fn active_window_and_focused_password() {
    let start = std::time::Instant::now();
    let nodes = snapshot_for_window(64, Some("Freefall AT-SPI probe"));
    for node in &nodes {
        eprintln!(
            "role={} focused={} password={}",
            node.role, node.focused, node.is_password
        );
    }
    eprintln!(
        "AT-SPI returned {} nodes in {:?}",
        nodes.len(),
        start.elapsed()
    );
    assert!(
        nodes.iter().any(|n| n.focused && n.is_password),
        "expected a focused password control"
    );
    assert!(snapshot_for_window(64, Some("Freefall inactive probe")).is_empty());
}
