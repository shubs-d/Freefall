//! X11 screen capture (`GetImage`) and active window metadata (`_NET_ACTIVE_WINDOW`).

use freefall_capture::{ActiveWindowInfo, CaptureBackend, CaptureError, RawFrame};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt, ImageFormat, Window};
use x11rb::rust_connection::RustConnection;

pub struct X11Capture {
    conn: RustConnection,
    screen_num: usize,
    root: Window,
    atom_active_window: Atom,
    atom_net_wm_name: Atom,
    atom_utf8_string: Atom,
}

impl std::fmt::Debug for X11Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("X11Capture")
            .field("screen_num", &self.screen_num)
            .field("root", &self.root)
            .finish()
    }
}

impl X11Capture {
    pub fn connect(display: Option<&str>) -> Result<Self, CaptureError> {
        let (conn, screen_num) =
            RustConnection::connect(display).map_err(|e| CaptureError::Backend(e.to_string()))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| CaptureError::Backend("missing X11 screen".into()))?
            .root;
        let atom_active_window = intern(&conn, b"_NET_ACTIVE_WINDOW")?;
        let atom_net_wm_name = intern(&conn, b"_NET_WM_NAME")?;
        let atom_utf8_string = intern(&conn, b"UTF8_STRING")?;
        Ok(Self {
            conn,
            screen_num,
            root,
            atom_active_window,
            atom_net_wm_name,
            atom_utf8_string,
        })
    }

    pub fn screen_dimensions(&self) -> Result<(u32, u32), CaptureError> {
        let geom = self
            .conn
            .get_geometry(self.root)
            .map_err(|e| CaptureError::Backend(e.to_string()))?
            .reply()
            .map_err(|e| CaptureError::Backend(e.to_string()))?;
        Ok((u32::from(geom.width), u32::from(geom.height)))
    }
}

fn intern(conn: &RustConnection, name: &[u8]) -> Result<Atom, CaptureError> {
    conn.intern_atom(false, name)
        .map_err(|e| CaptureError::Backend(e.to_string()))?
        .reply()
        .map(|r| r.atom)
        .map_err(|e| CaptureError::Backend(e.to_string()))
}

fn read_text_prop(conn: &RustConnection, win: Window, prop: Atom, ty: Atom) -> Option<String> {
    let reply = conn
        .get_property(false, win, prop, ty, 0, 1024)
        .ok()?
        .reply()
        .ok()?;
    if reply.value.is_empty() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&reply.value)
            .trim_matches('\0')
            .to_owned(),
    )
}

impl CaptureBackend for X11Capture {
    fn capture(&self) -> Result<RawFrame, CaptureError> {
        let geom = self
            .conn
            .get_geometry(self.root)
            .map_err(|e| CaptureError::Backend(e.to_string()))?
            .reply()
            .map_err(|e| CaptureError::Backend(e.to_string()))?;
        let (w, h) = (geom.width, geom.height);
        let img = self
            .conn
            .get_image(ImageFormat::Z_PIXMAP, self.root, 0, 0, w, h, !0)
            .map_err(|e| CaptureError::Backend(e.to_string()))?
            .reply()
            .map_err(|e| CaptureError::Backend(e.to_string()))?;

        // Standard 24/32-bit X11 ZPixmap on little-endian x86_64 is BGRX (4 bytes/px).
        let expected = w as usize * h as usize * 4;
        if img.data.len() != expected {
            return Err(CaptureError::Backend(format!(
                "unsupported X11 pixel format (depth={}, expected {expected} bytes, got {})",
                img.depth,
                img.data.len()
            )));
        }

        let mut rgba = Vec::with_capacity(expected);
        let (pixels, _) = img.data.as_chunks::<4>();
        for px in pixels {
            rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
        }

        Ok(RawFrame {
            width: u32::from(w),
            height: u32::from(h),
            rgba,
            monitor: self.screen_num as u32,
            layout_version: 1,
        })
    }

    fn active_window_info(&self) -> ActiveWindowInfo {
        let active_win = self
            .conn
            .get_property(
                false,
                self.root,
                self.atom_active_window,
                AtomEnum::WINDOW,
                0,
                1,
            )
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut it| it.next()).filter(|&w| w != 0))
            .or_else(|| {
                self.conn
                    .get_input_focus()
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .map(|r| r.focus)
                    .filter(|&w| w > 1)
            });

        let Some(win) = active_win else {
            return ActiveWindowInfo::default();
        };

        let title = read_text_prop(
            &self.conn,
            win,
            self.atom_net_wm_name,
            self.atom_utf8_string,
        )
        .or_else(|| {
            read_text_prop(
                &self.conn,
                win,
                AtomEnum::WM_NAME.into(),
                AtomEnum::STRING.into(),
            )
        });
        let app = read_text_prop(
            &self.conn,
            win,
            AtomEnum::WM_CLASS.into(),
            AtomEnum::STRING.into(),
        )
        .and_then(|raw| {
            raw.split('\0')
                .find(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });

        ActiveWindowInfo {
            window_id: Some(win.to_string()),
            app,
            title,
            is_elevated: false,
        }
    }
}
