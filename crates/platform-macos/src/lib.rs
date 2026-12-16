//! macOS platform trait adapter skeleton (Section 3 & Phase 4).
//!
//! Puts ScreenCaptureKit, CGEvent, AXUIElement, and NSWindow overlay behind
//! Freefall's cross-platform traits so macOS TCC support slots in cleanly.

use freefall_capture::{ActiveWindowInfo, CaptureBackend, CaptureError, RawFrame};
use freefall_input::{InputBackend, InputError};
use freefall_overlay::{OverlayBackend, OverlayError, OverlayScene};
use freefall_policy::MouseButton;

#[derive(Debug, Default)]
pub struct MacOsCapture;

impl CaptureBackend for MacOsCapture {
    fn capture(&self) -> Result<RawFrame, CaptureError> {
        Err(CaptureError::Backend(
            "macOS ScreenCaptureKit backend requires macOS TCC Screen Recording entitlement (tracked in docs/STUBS.md)".into(),
        ))
    }

    fn active_window_info(&self) -> ActiveWindowInfo {
        ActiveWindowInfo::default()
    }
}

#[derive(Debug, Default)]
pub struct MacOsInput;

impl InputBackend for MacOsInput {
    fn pointer_position(&self) -> Result<(i32, i32), InputError> {
        Err(InputError::Backend(
            "macOS CGEvent backend requires macOS TCC Accessibility entitlement (tracked in docs/STUBS.md)".into(),
        ))
    }
    fn move_pointer(&mut self, _x: i32, _y: i32) -> Result<(), InputError> {
        Err(InputError::Backend(
            "macOS CGEvent backend not yet enabled".into(),
        ))
    }
    fn mouse_button(&mut self, _button: MouseButton, _pressed: bool) -> Result<(), InputError> {
        Err(InputError::Backend(
            "macOS CGEvent backend not yet enabled".into(),
        ))
    }
    fn scroll(&mut self, _delta_x: i32, _delta_y: i32) -> Result<(), InputError> {
        Err(InputError::Backend(
            "macOS CGEvent backend not yet enabled".into(),
        ))
    }
    fn key_combo(&mut self, _combo: &str) -> Result<(), InputError> {
        Err(InputError::Backend(
            "macOS CGEvent backend not yet enabled".into(),
        ))
    }
    fn type_text_char(&mut self, _ch: char) -> Result<(), InputError> {
        Err(InputError::Backend(
            "macOS CGEvent backend not yet enabled".into(),
        ))
    }
}

#[derive(Debug, Default)]
pub struct MacOsOverlay;

impl OverlayBackend for MacOsOverlay {
    fn present(&mut self, _scene: &OverlayScene) -> Result<(), OverlayError> {
        Ok(())
    }
    fn hide(&mut self) -> Result<(), OverlayError> {
        Ok(())
    }
}
