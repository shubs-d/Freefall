//! X11 backend modules.

pub mod capture;
pub mod input;
pub mod overlay;
pub mod takeover;

pub use capture::X11Capture;
pub use input::X11Input;
pub use overlay::X11Overlay;
pub use takeover::X11TakeoverMonitor;
