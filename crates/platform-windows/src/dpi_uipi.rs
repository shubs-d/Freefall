//! Per-Monitor V2 DPI enforcement and UIPI elevated-window detection (Section 4.10).

use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Custom `dwExtraInfo` tag (`"FFRF"`) placed on every synthetic `SendInput` packet
/// so `WH_MOUSE_LL` / `WH_KEYBOARD_LL` hooks ignore Freefall's own actions.
pub const SYNTHETIC_EXTRA_INFO: usize = 0xFF46_5246;

/// Enforce Per-Monitor V2 DPI awareness so capture bitmaps, `SendInput` normalized
/// coordinates, UIA bounding rects, and overlay windows stay aligned across mixed-DPI displays.
pub fn ensure_per_monitor_v2_dpi() {
    // SAFETY: `SetProcessDpiAwarenessContext` accepts a constant pseudo-handle; failure
    // (e.g. if already set by manifest) is benign.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Detect whether the currently focused foreground window belongs to an elevated
/// (Administrator) process, where UIPI prevents non-elevated `SendInput` and hooks.
pub fn is_foreground_window_elevated() -> bool {
    // SAFETY: Standard Win32 handle lifecycle (`OpenProcess` -> `OpenProcessToken` ->
    // `GetTokenInformation` -> `CloseHandle` on both handles).
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            // If `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)` is denied with ACCESS_DENIED
            // on an active foreground window, treat as protected/elevated (safe handoff).
            return true;
        };
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(proc_handle, TOKEN_QUERY, &mut token).is_ok();
        if !opened {
            let _ = CloseHandle(proc_handle);
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&raw mut elevation).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &raw mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        let _ = CloseHandle(proc_handle);
        ok && elevation.TokenIsElevated != 0
    }
}
