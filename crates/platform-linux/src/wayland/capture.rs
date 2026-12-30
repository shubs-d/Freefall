//! Native Wayland screen capture (`zwlr_screencopy_manager_v1` shm + `grim` PPM fallback)
//! and active window metadata (`hyprctl activewindow -j`).

use freefall_capture::{ActiveWindowInfo, CaptureBackend, CaptureError, RawFrame};
use serde::Deserialize;
use std::io::{Read, Seek, SeekFrom};
use std::os::fd::AsFd;
use std::process::Command;
use std::sync::Mutex;
use wayland_client::protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols_wlr::screencopy::v1::client::{
    zwlr_screencopy_frame_v1, zwlr_screencopy_manager_v1,
};

pub struct WaylandCapture {
    screencopy: Option<Mutex<ScreencopyClient>>,
    has_hyprctl: bool,
    screen_size: (u32, u32),
}

impl std::fmt::Debug for WaylandCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaylandCapture")
            .field("has_screencopy", &self.screencopy.is_some())
            .field("has_hyprctl", &self.has_hyprctl)
            .field("screen_size", &self.screen_size)
            .finish()
    }
}

#[derive(Debug, Deserialize)]
struct HyprMonitor {
    width: u32,
    height: u32,
    #[serde(default)]
    focused: bool,
}

#[derive(Debug, Deserialize)]
struct HyprActiveWindow {
    address: Option<String>,
    #[serde(default)]
    class: String,
    #[serde(default)]
    title: String,
}

impl WaylandCapture {
    pub fn connect() -> Result<Self, CaptureError> {
        let has_hyprctl = Command::new("hyprctl")
            .arg("version")
            .output()
            .is_ok_and(|o| o.status.success());

        let mut screen_size = query_hypr_screen_size().unwrap_or((1920, 1080));
        let screencopy = ScreencopyClient::try_connect().ok();

        if screencopy.is_none() {
            // Verify `grim` fallback works if wlr-screencopy direct binding wasn't advertised.
            let probe = capture_via_grim()?;
            screen_size = (probe.width, probe.height);
        }

        Ok(Self {
            screencopy: screencopy.map(Mutex::new),
            has_hyprctl,
            screen_size,
        })
    }

    pub fn screen_dimensions(&self) -> (u32, u32) {
        self.screen_size
    }
}

impl CaptureBackend for WaylandCapture {
    fn capture(&self) -> Result<RawFrame, CaptureError> {
        if let Some(ref sc_lock) = self.screencopy
            && let Ok(mut sc) = sc_lock.lock()
            && let Ok(frame) = sc.capture_output()
        {
            return Ok(frame);
        }
        capture_via_grim()
    }

    fn active_window_info(&self) -> ActiveWindowInfo {
        if !self.has_hyprctl {
            return ActiveWindowInfo::default();
        }
        let Ok(out) = Command::new("hyprctl")
            .args(["activewindow", "-j"])
            .output()
        else {
            return ActiveWindowInfo::default();
        };
        if !out.status.success() {
            return ActiveWindowInfo::default();
        }
        let Ok(win) = serde_json::from_slice::<HyprActiveWindow>(&out.stdout) else {
            return ActiveWindowInfo::default();
        };
        ActiveWindowInfo {
            window_id: win.address,
            app: (!win.class.is_empty()).then_some(win.class),
            title: (!win.title.is_empty()).then_some(win.title),
            is_elevated: false,
        }
    }
}

pub fn query_hypr_screen_size() -> Option<(u32, u32)> {
    let out = Command::new("hyprctl")
        .args(["monitors", "-j"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let monitors: Vec<HyprMonitor> = serde_json::from_slice(&out.stdout).ok()?;
    let chosen = monitors
        .iter()
        .find(|m| m.focused)
        .or_else(|| monitors.first())?;
    if chosen.width > 0 && chosen.height > 0 {
        Some((chosen.width, chosen.height))
    } else {
        None
    }
}

pub fn query_hypr_cursor_pos() -> Option<(i32, i32)> {
    let out = Command::new("hyprctl").arg("cursorpos").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let mut parts = s.trim().split(',');
    let x = parts.next()?.trim().parse::<i32>().ok()?;
    let y = parts.next()?.trim().parse::<i32>().ok()?;
    Some((x, y))
}

fn capture_via_grim() -> Result<RawFrame, CaptureError> {
    let out = Command::new("grim")
        .args(["-t", "ppm", "-"])
        .output()
        .map_err(|e| CaptureError::Backend(format!("grim failed to launch: {e}")))?;
    if !out.status.success() {
        return Err(CaptureError::Backend(format!(
            "grim exited {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    parse_ppm_p6(&out.stdout)
}

/// Parse binary PPM (`P6 <width> <height> <maxval>\n<RGB bytes>`) into `RawFrame`.
pub fn parse_ppm_p6(bytes: &[u8]) -> Result<RawFrame, CaptureError> {
    if bytes.len() < 11 || &bytes[..2] != b"P6" {
        return Err(CaptureError::Backend("invalid PPM P6 magic".into()));
    }
    let mut idx = 2usize;
    let width = next_ppm_token_u32(bytes, &mut idx)?;
    let height = next_ppm_token_u32(bytes, &mut idx)?;
    let maxval = next_ppm_token_u32(bytes, &mut idx)?;
    if maxval != 255 || width == 0 || height == 0 {
        return Err(CaptureError::Backend(format!(
            "unsupported PPM header ({width}x{height}, maxval={maxval})"
        )));
    }
    // Single whitespace delimiter before binary raster data.
    if idx >= bytes.len() {
        return Err(CaptureError::Backend("truncated PPM header".into()));
    }
    idx += 1;
    let rgb = &bytes[idx..];
    let expected_rgb = width as usize * height as usize * 3;
    if rgb.len() < expected_rgb {
        return Err(CaptureError::Backend(format!(
            "truncated PPM payload: expected {expected_rgb}, got {}",
            rgb.len()
        )));
    }
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    let (pixels, _) = rgb[..expected_rgb].as_chunks::<3>();
    for px in pixels {
        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
    }
    Ok(RawFrame {
        width,
        height,
        rgba,
        monitor: 0,
        layout_version: 1,
    })
}

fn next_ppm_token_u32(bytes: &[u8], idx: &mut usize) -> Result<u32, CaptureError> {
    while *idx < bytes.len() {
        let b = bytes[*idx];
        if b.is_ascii_whitespace() {
            *idx += 1;
        } else if b == b'#' {
            while *idx < bytes.len() && bytes[*idx] != b'\n' {
                *idx += 1;
            }
        } else {
            break;
        }
    }
    let start = *idx;
    while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
        *idx += 1;
    }
    if start == *idx {
        return Err(CaptureError::Backend("malformed PPM header token".into()));
    }
    let s = std::str::from_utf8(&bytes[start..*idx])
        .map_err(|e| CaptureError::Backend(e.to_string()))?;
    s.parse::<u32>()
        .map_err(|e| CaptureError::Backend(e.to_string()))
}

struct ScreencopyClient {
    _conn: Connection,
    event_queue: wayland_client::EventQueue<ScreencopyState>,
    state: ScreencopyState,
}

#[derive(Default)]
struct ScreencopyState {
    shm: Option<wl_shm::WlShm>,
    output: Option<wl_output::WlOutput>,
    manager: Option<zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1>,
    frame_info: Option<FrameBufferSpec>,
    frame_ready: bool,
    frame_failed: bool,
    y_invert: bool,
}

#[derive(Clone, Copy)]
struct FrameBufferSpec {
    format: wl_shm::Format,
    width: u32,
    height: u32,
    stride: u32,
}

impl ScreencopyClient {
    fn try_connect() -> Result<Self, CaptureError> {
        let conn = Connection::connect_to_env()
            .map_err(|e| CaptureError::Backend(format!("Wayland connect: {e}")))?;
        let mut event_queue = conn.new_event_queue();
        let qh = event_queue.handle();
        let _registry = conn.display().get_registry(&qh, ());
        let mut state = ScreencopyState::default();
        event_queue
            .roundtrip(&mut state)
            .map_err(|e| CaptureError::Backend(e.to_string()))?;

        if state.shm.is_none() || state.output.is_none() || state.manager.is_none() {
            return Err(CaptureError::Backend(
                "zwlr_screencopy_manager_v1 not advertised".into(),
            ));
        }
        Ok(Self {
            _conn: conn,
            event_queue,
            state,
        })
    }

    fn capture_output(&mut self) -> Result<RawFrame, CaptureError> {
        let qh = self.event_queue.handle();
        let manager = self
            .state
            .manager
            .as_ref()
            .ok_or_else(|| CaptureError::Backend("missing screencopy manager".into()))?;
        let output = self
            .state
            .output
            .as_ref()
            .ok_or_else(|| CaptureError::Backend("missing wl_output".into()))?;
        let shm = self
            .state
            .shm
            .as_ref()
            .ok_or_else(|| CaptureError::Backend("missing wl_shm".into()))?
            .clone();

        self.state.frame_info = None;
        self.state.frame_ready = false;
        self.state.frame_failed = false;
        self.state.y_invert = false;

        let sc_frame = manager.capture_output(0, output, &qh, ());
        while self.state.frame_info.is_none() && !self.state.frame_failed {
            self.event_queue
                .blocking_dispatch(&mut self.state)
                .map_err(|e| CaptureError::Backend(e.to_string()))?;
        }
        let Some(spec) = self.state.frame_info else {
            sc_frame.destroy();
            return Err(CaptureError::Backend(
                "screencopy buffer negotiation failed".into(),
            ));
        };

        let byte_len = spec.stride as usize * spec.height as usize;
        let mut file = tempfile::tempfile()
            .map_err(|e| CaptureError::Backend(format!("shm tempfile: {e}")))?;
        file.set_len(byte_len as u64)
            .map_err(|e| CaptureError::Backend(format!("shm set_len: {e}")))?;

        let pool = shm.create_pool(file.as_fd(), byte_len as i32, &qh, ());
        let buffer = pool.create_buffer(
            0,
            spec.width as i32,
            spec.height as i32,
            spec.stride as i32,
            spec.format,
            &qh,
            (),
        );
        sc_frame.copy(&buffer);

        while !self.state.frame_ready && !self.state.frame_failed {
            self.event_queue
                .blocking_dispatch(&mut self.state)
                .map_err(|e| CaptureError::Backend(e.to_string()))?;
        }

        buffer.destroy();
        pool.destroy();
        sc_frame.destroy();

        if self.state.frame_failed {
            return Err(CaptureError::Backend("screencopy frame failed".into()));
        }

        file.seek(SeekFrom::Start(0))
            .map_err(|e| CaptureError::Backend(e.to_string()))?;
        let mut raw_bytes = vec![0u8; byte_len];
        file.read_exact(&mut raw_bytes)
            .map_err(|e| CaptureError::Backend(e.to_string()))?;

        let is_bgr = matches!(
            spec.format,
            wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888
        );
        let mut rgba = Vec::with_capacity((spec.width * spec.height * 4) as usize);
        for row in 0..spec.height {
            let src_row = if self.state.y_invert {
                spec.height - 1 - row
            } else {
                row
            };
            let row_start = (src_row * spec.stride) as usize;
            let row_slice = &raw_bytes[row_start..row_start + (spec.width as usize * 4)];
            let (pixels, _) = row_slice.as_chunks::<4>();
            for px in pixels {
                if is_bgr {
                    rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                } else {
                    rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                }
            }
        }

        Ok(RawFrame {
            width: spec.width,
            height: spec.height,
            rgba,
            monitor: 0,
            layout_version: 1,
        })
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for ScreencopyState {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "wl_output" if state.output.is_none() => {
                    state.output = Some(registry.bind(name, version.min(3), qh, ()));
                }
                "zwlr_screencopy_manager_v1" => {
                    state.manager = Some(registry.bind(name, version.min(3), qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1, ()> for ScreencopyState {
    fn event(
        state: &mut Self,
        _: &zwlr_screencopy_frame_v1::ZwlrScreencopyFrameV1,
        event: zwlr_screencopy_frame_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer {
                format: WEnum::Value(fmt),
                width,
                height,
                stride,
            } => {
                if matches!(
                    fmt,
                    wl_shm::Format::Argb8888
                        | wl_shm::Format::Xrgb8888
                        | wl_shm::Format::Abgr8888
                        | wl_shm::Format::Xbgr8888
                ) {
                    state.frame_info = Some(FrameBufferSpec {
                        format: fmt,
                        width,
                        height,
                        stride,
                    });
                }
            }
            zwlr_screencopy_frame_v1::Event::Flags {
                flags: WEnum::Value(flags),
            } => {
                state.y_invert = flags.contains(zwlr_screencopy_frame_v1::Flags::YInvert);
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => {
                state.frame_ready = true;
            }
            zwlr_screencopy_frame_v1::Event::Failed => {
                state.frame_failed = true;
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(ScreencopyState: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(ScreencopyState: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(ScreencopyState: ignore wl_buffer::WlBuffer);
wayland_client::delegate_noop!(ScreencopyState: ignore wl_output::WlOutput);
wayland_client::delegate_noop!(ScreencopyState: ignore zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ppm_p6_with_comments() {
        let mut ppm = b"P6\n# generated by grim\n2 2\n255\n".to_vec();
        ppm.extend_from_slice(&[
            255, 0, 0, // red
            0, 255, 0, // green
            0, 0, 255, // blue
            10, 20, 30,
        ]);
        let frame = parse_ppm_p6(&ppm).expect("ppm ok");
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(&frame.rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(&frame.rgba[12..16], &[10, 20, 30, 255]);
    }
}
