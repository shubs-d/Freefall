//! Native Wayland transparent click-through overlay via `zwlr_layer_shell_v1`.
//!
//! Renders onto `Layer::Overlay` with `KeyboardInteractivity::None`, exclusive zone `-1`,
//! and an empty `wl_region` input region so clicks pass 100% through to windows underneath.
//! If the compositor lacks `zwlr_layer_shell_v1` (e.g. stock GNOME Shell), degrades cleanly
//! to inactive mode without crashing.

use crate::wayland::capture::query_hypr_screen_size;
use freefall_overlay::{OverlayBackend, OverlayError, OverlayScene, render_bgra};
use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::os::fd::AsFd;
use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_output, wl_region, wl_registry, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

pub struct WaylandOverlay {
    inner: Option<LayerShellClient>,
}

impl std::fmt::Debug for WaylandOverlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaylandOverlay")
            .field("active", &self.inner.is_some())
            .finish()
    }
}

struct LayerShellClient {
    conn: Connection,
    queue: EventQueue<LayerState>,
    state: LayerState,
    surface: wl_surface::WlSurface,
    _layer_surface: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    _pool: wl_shm_pool::WlShmPool,
    buffer: wl_buffer::WlBuffer,
    shm_file: File,
    width: u32,
    height: u32,
    visible: bool,
}

#[derive(Default)]
struct LayerState {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    output: Option<wl_output::WlOutput>,
    layer_shell: Option<zwlr_layer_shell_v1::ZwlrLayerShellV1>,
    configured: bool,
    cfg_width: u32,
    cfg_height: u32,
}

impl WaylandOverlay {
    pub fn connect(size_hint: Option<(u32, u32)>) -> Result<Self, OverlayError> {
        let inner = LayerShellClient::try_connect(size_hint).ok();
        Ok(Self { inner })
    }

    pub fn is_active(&self) -> bool {
        self.inner.is_some()
    }
}

impl LayerShellClient {
    fn try_connect(size_hint: Option<(u32, u32)>) -> Result<Self, OverlayError> {
        let conn = Connection::connect_to_env()
            .map_err(|e| OverlayError::Backend(format!("Wayland connect: {e}")))?;
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let _reg = conn.display().get_registry(&qh, ());
        let mut state = LayerState::default();
        queue
            .roundtrip(&mut state)
            .map_err(|e| OverlayError::Backend(e.to_string()))?;

        let (Some(compositor), Some(shm), Some(layer_shell)) = (
            state.compositor.clone(),
            state.shm.clone(),
            state.layer_shell.clone(),
        ) else {
            return Err(OverlayError::Backend(
                "zwlr_layer_shell_v1 not supported by this Wayland compositor".into(),
            ));
        };

        let (def_w, def_h) = size_hint
            .or_else(query_hypr_screen_size)
            .unwrap_or((1920, 1080));

        let surface = compositor.create_surface(&qh, ());
        // Empty input region makes the entire overlay surface 100% click-through.
        let empty_region = compositor.create_region(&qh, ());
        surface.set_input_region(Some(&empty_region));
        empty_region.destroy();

        let layer_surface = layer_shell.get_layer_surface(
            &surface,
            state.output.as_ref(),
            zwlr_layer_shell_v1::Layer::Overlay,
            "freefall-overlay".into(),
            &qh,
            (),
        );
        layer_surface.set_anchor(
            zwlr_layer_surface_v1::Anchor::Top
                | zwlr_layer_surface_v1::Anchor::Bottom
                | zwlr_layer_surface_v1::Anchor::Left
                | zwlr_layer_surface_v1::Anchor::Right,
        );
        layer_surface.set_exclusive_zone(-1);
        layer_surface
            .set_keyboard_interactivity(zwlr_layer_surface_v1::KeyboardInteractivity::None);
        layer_surface.set_size(def_w, def_h);
        surface.commit();

        queue
            .roundtrip(&mut state)
            .map_err(|e| OverlayError::Backend(e.to_string()))?;

        let width = if state.cfg_width > 0 {
            state.cfg_width
        } else {
            def_w
        };
        let height = if state.cfg_height > 0 {
            state.cfg_height
        } else {
            def_h
        };
        let byte_len = (width * height * 4) as usize;
        let shm_file =
            tempfile::tempfile().map_err(|e| OverlayError::Backend(format!("shm file: {e}")))?;
        shm_file
            .set_len(byte_len as u64)
            .map_err(|e| OverlayError::Backend(format!("shm len: {e}")))?;

        let pool = shm.create_pool(shm_file.as_fd(), byte_len as i32, &qh, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            (width * 4) as i32,
            wl_shm::Format::Argb8888,
            &qh,
            (),
        );

        Ok(Self {
            conn,
            queue,
            state,
            surface,
            _layer_surface: layer_surface,
            _pool: pool,
            buffer,
            shm_file,
            width,
            height,
            visible: false,
        })
    }
}

impl OverlayBackend for WaylandOverlay {
    fn present(&mut self, scene: &OverlayScene) -> Result<(), OverlayError> {
        let Some(ref mut c) = self.inner else {
            return Ok(());
        };
        let _ = c.queue.dispatch_pending(&mut c.state);
        let (bgra, _) = render_bgra(scene, c.width, c.height);
        c.shm_file
            .seek(SeekFrom::Start(0))
            .map_err(|e| OverlayError::Backend(e.to_string()))?;
        c.shm_file
            .write_all(&bgra)
            .map_err(|e| OverlayError::Backend(e.to_string()))?;

        c.surface.attach(Some(&c.buffer), 0, 0);
        c.surface
            .damage_buffer(0, 0, c.width as i32, c.height as i32);
        c.surface.commit();
        c.conn
            .flush()
            .map_err(|e| OverlayError::Backend(e.to_string()))?;
        c.visible = true;
        Ok(())
    }

    fn hide(&mut self) -> Result<(), OverlayError> {
        let Some(ref mut c) = self.inner else {
            return Ok(());
        };
        if !c.visible {
            return Ok(());
        }
        // Write fully transparent bytes (zeroed) and roundtrip so the compositor
        // presents a clear frame before `zwlr_screencopy` / `grim` captures the screen.
        let zeroed = vec![0u8; (c.width * c.height * 4) as usize];
        c.shm_file
            .seek(SeekFrom::Start(0))
            .map_err(|e| OverlayError::Backend(e.to_string()))?;
        c.shm_file
            .write_all(&zeroed)
            .map_err(|e| OverlayError::Backend(e.to_string()))?;
        c.surface.attach(Some(&c.buffer), 0, 0);
        c.surface
            .damage_buffer(0, 0, c.width as i32, c.height as i32);
        c.surface.commit();
        c.queue
            .roundtrip(&mut c.state)
            .map_err(|e| OverlayError::Backend(e.to_string()))?;
        c.visible = false;
        Ok(())
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for LayerState {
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
                "wl_compositor" => {
                    state.compositor = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_shm" => {
                    state.shm = Some(registry.bind(name, version.min(1), qh, ()));
                }
                "wl_output" if state.output.is_none() => {
                    state.output = Some(registry.bind(name, version.min(3), qh, ()));
                }
                "zwlr_layer_shell_v1" => {
                    state.layer_shell = Some(registry.bind(name, version.min(4), qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, ()> for LayerState {
    fn event(
        state: &mut Self,
        layer_surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwlr_layer_surface_v1::Event::Configure {
            serial,
            width,
            height,
        } = event
        {
            layer_surface.ack_configure(serial);
            state.configured = true;
            if width > 0 {
                state.cfg_width = width;
            }
            if height > 0 {
                state.cfg_height = height;
            }
        }
    }
}

wayland_client::delegate_noop!(LayerState: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(LayerState: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(LayerState: ignore wl_region::WlRegion);
wayland_client::delegate_noop!(LayerState: ignore wl_shm::WlShm);
wayland_client::delegate_noop!(LayerState: ignore wl_shm_pool::WlShmPool);
wayland_client::delegate_noop!(LayerState: ignore wl_buffer::WlBuffer);
wayland_client::delegate_noop!(LayerState: ignore wl_output::WlOutput);
wayland_client::delegate_noop!(LayerState: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);
