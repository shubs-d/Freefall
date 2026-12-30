//! Linux platform backend supporting both native Wayland (Hyprland/wlroots/`uinput`/`evdev`)
//! and X11 (`GetImage`/`XTest`/`XInput2`/`XShape`), plus AT-SPI2 accessibility over D-Bus.

#[cfg(target_os = "linux")]
pub mod a11y;
#[cfg(target_os = "linux")]
pub mod events;
#[cfg(target_os = "linux")]
pub mod introspect;
#[cfg(target_os = "linux")]
pub mod wayland;
#[cfg(target_os = "linux")]
pub mod x11;

#[cfg(target_os = "linux")]
pub use introspect::HyprlandIntrospector;

#[cfg(target_os = "linux")]
mod unified {
    use crate::wayland::{WaylandCapture, WaylandInput, WaylandOverlay, WaylandTakeoverMonitor};
    use crate::x11::{X11Capture, X11Input, X11Overlay, X11TakeoverMonitor};
    use freefall_capture::{ActiveWindowInfo, CaptureBackend, CaptureError, RawFrame};
    use freefall_core::EventBus;
    use freefall_input::{InputBackend, InputError};
    use freefall_overlay::{OverlayBackend, OverlayError, OverlayScene};
    use freefall_policy::MouseButton;
    use freefall_types::{ActuationGate, SessionId};
    use std::sync::Arc;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum LinuxBackendKind {
        Auto,
        X11,
        Wayland,
    }

    impl LinuxBackendKind {
        pub fn resolve(self, explicit_x11_display: Option<&str>) -> ResolvedBackend {
            match self {
                Self::X11 => ResolvedBackend::X11,
                Self::Wayland => ResolvedBackend::Wayland,
                Self::Auto => {
                    if explicit_x11_display.is_some() {
                        return ResolvedBackend::X11;
                    }
                    let is_wayland = std::env::var("WAYLAND_DISPLAY")
                        .is_ok_and(|v| !v.trim().is_empty())
                        || std::env::var("XDG_SESSION_TYPE")
                            .is_ok_and(|v| v.eq_ignore_ascii_case("wayland"));
                    if is_wayland {
                        ResolvedBackend::Wayland
                    } else {
                        ResolvedBackend::X11
                    }
                }
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ResolvedBackend {
        X11,
        Wayland,
    }

    #[derive(Debug)]
    pub enum LinuxCapture {
        X11(Box<X11Capture>),
        Wayland(Box<WaylandCapture>),
    }

    impl LinuxCapture {
        pub fn connect(
            kind: ResolvedBackend,
            x11_display: Option<&str>,
        ) -> Result<Self, CaptureError> {
            match kind {
                ResolvedBackend::X11 => {
                    X11Capture::connect(x11_display).map(|c| Self::X11(Box::new(c)))
                }
                ResolvedBackend::Wayland => {
                    WaylandCapture::connect().map(|c| Self::Wayland(Box::new(c)))
                }
            }
        }

        pub fn screen_dimensions(&self) -> Result<(u32, u32), CaptureError> {
            match self {
                Self::X11(c) => c.screen_dimensions(),
                Self::Wayland(c) => Ok(c.screen_dimensions()),
            }
        }
    }

    impl CaptureBackend for LinuxCapture {
        fn capture(&self) -> Result<RawFrame, CaptureError> {
            match self {
                Self::X11(c) => c.capture(),
                Self::Wayland(c) => c.capture(),
            }
        }

        fn active_window_info(&self) -> ActiveWindowInfo {
            match self {
                Self::X11(c) => c.active_window_info(),
                Self::Wayland(c) => c.active_window_info(),
            }
        }
    }

    #[derive(Debug)]
    pub enum LinuxInput {
        X11(Box<X11Input>),
        Wayland(Box<WaylandInput>),
    }

    impl LinuxInput {
        pub fn connect(
            kind: ResolvedBackend,
            x11_display: Option<&str>,
            screen_hint: Option<(u32, u32)>,
        ) -> Result<Self, InputError> {
            match kind {
                ResolvedBackend::X11 => {
                    X11Input::connect(x11_display).map(|i| Self::X11(Box::new(i)))
                }
                ResolvedBackend::Wayland => {
                    WaylandInput::connect(screen_hint).map(|i| Self::Wayland(Box::new(i)))
                }
            }
        }
    }

    impl InputBackend for LinuxInput {
        fn pointer_position(&self) -> Result<(i32, i32), InputError> {
            match self {
                Self::X11(i) => i.pointer_position(),
                Self::Wayland(i) => i.pointer_position(),
            }
        }
        fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError> {
            match self {
                Self::X11(i) => i.move_pointer(x, y),
                Self::Wayland(i) => i.move_pointer(x, y),
            }
        }
        fn mouse_button(&mut self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
            match self {
                Self::X11(i) => i.mouse_button(button, pressed),
                Self::Wayland(i) => i.mouse_button(button, pressed),
            }
        }
        fn scroll(&mut self, delta_x: i32, delta_y: i32) -> Result<(), InputError> {
            match self {
                Self::X11(i) => i.scroll(delta_x, delta_y),
                Self::Wayland(i) => i.scroll(delta_x, delta_y),
            }
        }
        fn key_combo(&mut self, combo: &str) -> Result<(), InputError> {
            match self {
                Self::X11(i) => i.key_combo(combo),
                Self::Wayland(i) => i.key_combo(combo),
            }
        }
        fn type_text_char(&mut self, ch: char) -> Result<(), InputError> {
            match self {
                Self::X11(i) => i.type_text_char(ch),
                Self::Wayland(i) => i.type_text_char(ch),
            }
        }
        fn paste_text_preserving_clipboard(
            &mut self,
            text: &str,
            in_terminal: bool,
        ) -> Result<bool, InputError> {
            match self {
                Self::X11(i) => i.paste_text_preserving_clipboard(text, in_terminal),
                Self::Wayland(i) => i.paste_text_preserving_clipboard(text, in_terminal),
            }
        }
    }

    #[derive(Debug)]
    pub enum LinuxOverlay {
        X11(X11Overlay),
        Wayland(WaylandOverlay),
    }

    impl LinuxOverlay {
        pub fn connect(
            kind: ResolvedBackend,
            x11_display: Option<&str>,
            screen_hint: Option<(u32, u32)>,
        ) -> Result<Self, OverlayError> {
            match kind {
                ResolvedBackend::X11 => X11Overlay::connect(x11_display).map(Self::X11),
                ResolvedBackend::Wayland => WaylandOverlay::connect(screen_hint).map(Self::Wayland),
            }
        }

        pub fn is_active(&self) -> bool {
            match self {
                Self::X11(o) => o.is_active(),
                Self::Wayland(o) => o.is_active(),
            }
        }
    }

    impl OverlayBackend for LinuxOverlay {
        fn present(&mut self, scene: &OverlayScene) -> Result<(), OverlayError> {
            match self {
                Self::X11(o) => o.present(scene),
                Self::Wayland(o) => o.present(scene),
            }
        }
        fn hide(&mut self) -> Result<(), OverlayError> {
            match self {
                Self::X11(o) => o.hide(),
                Self::Wayland(o) => o.hide(),
            }
        }
    }

    #[derive(Debug)]
    pub enum LinuxTakeoverMonitor {
        X11(X11TakeoverMonitor),
        Wayland(WaylandTakeoverMonitor),
    }

    impl LinuxTakeoverMonitor {
        pub fn start(
            kind: ResolvedBackend,
            x11_display: Option<&str>,
            gate: Arc<ActuationGate>,
            bus: Arc<EventBus>,
            session: SessionId,
        ) -> Result<Self, String> {
            match kind {
                ResolvedBackend::X11 => {
                    X11TakeoverMonitor::start(x11_display, gate, bus, session).map(Self::X11)
                }
                ResolvedBackend::Wayland => {
                    WaylandTakeoverMonitor::start(gate, bus, session).map(Self::Wayland)
                }
            }
        }

        pub fn stop(self) {
            match self {
                Self::X11(m) => m.stop(),
                Self::Wayland(m) => m.stop(),
            }
        }
    }
}

#[cfg(target_os = "linux")]
pub use unified::{
    LinuxBackendKind, LinuxCapture, LinuxInput, LinuxOverlay, LinuxTakeoverMonitor, ResolvedBackend,
};
