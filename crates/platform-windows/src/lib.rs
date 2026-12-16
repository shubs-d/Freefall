//! Windows platform backend (Per-Monitor V2 DPI, GDI virtual-screen capture, tagged
//! `SendInput`, `WH_MOUSE_LL`/`WH_KEYBOARD_LL` physical takeover & Double-Esc, layered
//! `WDA_EXCLUDEFROMCAPTURE` overlay, UI Automation accessibility, and UIPI elevation checks).
//!
//! Scopes `#![allow(unsafe_code)]` strictly to this crate per `docs/adr/0008-win32-ffi-unsafe-boundary.md`.

#![cfg_attr(target_os = "windows", allow(unsafe_code))]

pub mod a11y;

#[cfg(target_os = "windows")]
pub mod capture;
#[cfg(target_os = "windows")]
pub mod dpi_uipi;
#[cfg(target_os = "windows")]
pub mod input;
#[cfg(target_os = "windows")]
pub mod overlay;
#[cfg(target_os = "windows")]
pub mod takeover;

#[cfg(target_os = "windows")]
pub use capture::{WinCapture, virtual_screen_bounds};
#[cfg(target_os = "windows")]
pub use dpi_uipi::{
    SYNTHETIC_EXTRA_INFO, ensure_per_monitor_v2_dpi, is_foreground_window_elevated,
};
#[cfg(target_os = "windows")]
pub use input::WinInput;
#[cfg(target_os = "windows")]
pub use overlay::WinOverlay;
#[cfg(target_os = "windows")]
pub use takeover::WinTakeoverMonitor;
