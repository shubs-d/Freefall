//! X11 transparent, click-through overlay via 32-bit ARGB override-redirect
//! window + empty XShape input region. Degrades gracefully when no compositor
//! is active (`_NET_WM_CM_S{screen}` has no owner).

use freefall_overlay::{OverlayBackend, OverlayError, OverlayScene, render_bgra};
use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    self, ClipOrdering, ColormapAlloc, ConnectionExt, CreateWindowAux, EventMask, Gcontext,
    ImageFormat, VisualClass, Visualid, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

pub struct X11Overlay {
    conn: RustConnection,
    win: Option<Window>,
    gc: Option<Gcontext>,
    width: u16,
    height: u16,
    mapped: bool,
    compositor_warning_logged: bool,
}

impl std::fmt::Debug for X11Overlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("X11Overlay")
            .field("active", &self.win.is_some())
            .field("size", &(self.width, self.height))
            .field("mapped", &self.mapped)
            .finish()
    }
}

impl X11Overlay {
    pub fn connect(display: Option<&str>) -> Result<Self, OverlayError> {
        let (conn, screen_num) =
            RustConnection::connect(display).map_err(|e| OverlayError::Backend(e.to_string()))?;
        let screen = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| OverlayError::Backend("missing X11 screen".into()))?
            .clone();

        let cm_atom_name = format!("_NET_WM_CM_S{screen_num}");
        let cm_atom = conn
            .intern_atom(false, cm_atom_name.as_bytes())
            .map_err(|e| OverlayError::Backend(e.to_string()))?
            .reply()
            .map_err(|e| OverlayError::Backend(e.to_string()))?
            .atom;
        let has_compositor = conn
            .get_selection_owner(cm_atom)
            .map_err(|e| OverlayError::Backend(e.to_string()))?
            .reply()
            .is_ok_and(|r| r.owner != 0);

        let argb_visual = find_argb_visual(&screen);
        let (win, gc) = if has_compositor && let Some(visual) = argb_visual {
            let cmap = conn
                .generate_id()
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            conn.create_colormap(ColormapAlloc::NONE, cmap, screen.root, visual)
                .map_err(|e| OverlayError::Backend(e.to_string()))?;

            let win = conn
                .generate_id()
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            let aux = CreateWindowAux::new()
                .background_pixel(0)
                .border_pixel(0)
                .override_redirect(1)
                .colormap(cmap)
                .event_mask(EventMask::EXPOSURE);
            conn.create_window(
                32,
                win,
                screen.root,
                0,
                0,
                screen.width_in_pixels,
                screen.height_in_pixels,
                0,
                WindowClass::INPUT_OUTPUT,
                visual,
                &aux,
            )
            .map_err(|e| OverlayError::Backend(e.to_string()))?;

            // Empty input shape makes the entire overlay 100% click-through.
            conn.shape_rectangles(
                shape::SO::SET,
                shape::SK::INPUT,
                ClipOrdering::UNSORTED,
                win,
                0,
                0,
                &[],
            )
            .map_err(|e| OverlayError::Backend(e.to_string()))?;

            let gc = conn
                .generate_id()
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            conn.create_gc(gc, win, &Default::default())
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            conn.flush()
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            (Some(win), Some(gc))
        } else {
            (None, None)
        };

        Ok(Self {
            conn,
            win,
            gc,
            width: screen.width_in_pixels,
            height: screen.height_in_pixels,
            mapped: false,
            compositor_warning_logged: false,
        })
    }

    pub fn is_active(&self) -> bool {
        self.win.is_some()
    }
}

impl OverlayBackend for X11Overlay {
    fn present(&mut self, scene: &OverlayScene) -> Result<(), OverlayError> {
        let (Some(win), Some(gc)) = (self.win, self.gc) else {
            if !self.compositor_warning_logged {
                self.compositor_warning_logged = true;
                // Caller / CLI can inspect is_active(); avoid spamming stderr on every frame.
            }
            return Ok(());
        };

        if !self.mapped {
            self.conn
                .map_window(win)
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            // Keep above everything else.
            let cfg = xproto::ConfigureWindowAux::new().stack_mode(xproto::StackMode::ABOVE);
            self.conn
                .configure_window(win, &cfg)
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            self.mapped = true;
        }

        let (bgra, _dirty) = render_bgra(scene, u32::from(self.width), u32::from(self.height));
        let stride = usize::from(self.width) * 4;
        let strip_rows = 32usize;
        for (strip_idx, chunk) in bgra.chunks(stride * strip_rows).enumerate() {
            let y = (strip_idx * strip_rows) as i16;
            let h = (chunk.len() / stride) as u16;
            self.conn
                .put_image(
                    ImageFormat::Z_PIXMAP,
                    win,
                    gc,
                    self.width,
                    h,
                    0,
                    y,
                    0,
                    32,
                    chunk,
                )
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
        }
        self.conn
            .flush()
            .map_err(|e| OverlayError::Backend(e.to_string()))?;
        Ok(())
    }

    fn hide(&mut self) -> Result<(), OverlayError> {
        if let Some(win) = self.win
            && self.mapped
        {
            self.conn
                .unmap_window(win)
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            self.conn
                .flush()
                .map_err(|e| OverlayError::Backend(e.to_string()))?;
            self.mapped = false;
        }
        Ok(())
    }
}

impl Drop for X11Overlay {
    fn drop(&mut self) {
        if let Some(win) = self.win {
            let _ = self.conn.destroy_window(win);
            let _ = self.conn.flush();
        }
    }
}

fn find_argb_visual(screen: &xproto::Screen) -> Option<Visualid> {
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for vis in &depth.visuals {
                if vis.class == VisualClass::TRUE_COLOR {
                    return Some(vis.visual_id);
                }
            }
        }
    }
    None
}
