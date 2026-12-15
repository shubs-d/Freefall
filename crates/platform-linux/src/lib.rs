//! Linux platform backend. Phase 1a implements X11; Wayland portals/PipeWire/libei land in Phase 4.

#[cfg(target_os = "linux")]
pub mod x11;
