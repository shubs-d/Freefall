//! Native Wayland backend modules (`zwlr_screencopy` + `grim`, `zwlr_virtual_pointer` + `uinput`,
//! `evdev` physical takeover + Double-Esc, and `zwlr_layer_shell_v1` click-through overlay).

pub mod capture;
pub mod input;
pub mod overlay;
pub mod takeover;

/// Device name given to Freefall's virtual `uinput` device so `WaylandTakeoverMonitor`
/// can reliably distinguish synthetic input from physical hardware input.
pub const VIRTUAL_DEVICE_NAME: &str = "Freefall Virtual Input";

pub use capture::WaylandCapture;
pub use input::WaylandInput;
pub use overlay::WaylandOverlay;
pub use takeover::WaylandTakeoverMonitor;
