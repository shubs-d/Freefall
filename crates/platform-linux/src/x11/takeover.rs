//! X11 physical takeover monitor & double-Esc kill switch via XInput2 raw events.
//!
//! Filters out XTEST virtual slave devices so synthetic Freefall actions never
//! trigger a false takeover pause. Physical events call `gate.pause()` /
//! `gate.stop()` directly from the X11 reader thread before publishing to `EventBus`.

use freefall_core::EventBus;
use freefall_types::events::{StopReason, TakeoverSource};
use freefall_types::{ActuationGate, EventKind, SessionId};
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{ConnectionExt as _, DeviceId, EventMask, XIEventMask};
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

const DOUBLE_ESC_WINDOW: Duration = Duration::from_millis(500);
const STARTUP_SETTLE_WINDOW: Duration = Duration::from_millis(350);
const MOTION_COALESCE_WINDOW: Duration = Duration::from_millis(150);

#[derive(Debug)]
pub struct X11TakeoverMonitor {
    shutdown: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl X11TakeoverMonitor {
    pub fn start(
        display: Option<&str>,
        gate: Arc<ActuationGate>,
        bus: Arc<EventBus>,
        session: SessionId,
    ) -> Result<Self, String> {
        let (conn, screen_num) =
            RustConnection::connect(display).map_err(|e| format!("XI2 connect: {e}"))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| "missing X11 screen".to_owned())?
            .root;

        conn.xinput_xi_query_version(2, 2)
            .map_err(|e| format!("XI2 query version: {e}"))?
            .reply()
            .map_err(|e| format!("XI2 unsupported: {e}"))?;

        let devices = conn
            .xinput_xi_query_device(0u16)
            .map_err(|e| format!("XI2 query device: {e}"))?
            .reply()
            .map_err(|e| format!("XI2 device reply: {e}"))?;

        let mut xtest_devices: HashSet<DeviceId> = HashSet::new();
        for info in &devices.infos {
            let name = String::from_utf8_lossy(&info.name);
            if name.contains("XTEST") {
                xtest_devices.insert(info.deviceid);
            }
        }

        // Find Escape keycode so physical double-Esc works globally.
        let esc_keycode = find_escape_keycode(&conn);

        let mask =
            XIEventMask::RAW_MOTION | XIEventMask::RAW_BUTTON_PRESS | XIEventMask::RAW_KEY_PRESS;
        let masks = [EventMask {
            deviceid: 1u16, // XIAllMasterDevices
            mask: vec![mask],
        }];
        conn.xinput_xi_select_events(root, &masks)
            .map_err(|e| format!("XI2 select events: {e}"))?;
        conn.flush().map_err(|e| format!("XI2 flush: {e}"))?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&shutdown);
        let handle = thread::Builder::new()
            .name("x11-takeover".into())
            .spawn(move || {
                let started_at = Instant::now();
                let mut ctx = MonitorCtx {
                    xtest_devices,
                    esc_keycode,
                    last_esc: None,
                    last_motion: None,
                    gate,
                    bus,
                    session,
                };
                while !stop_flag.load(Ordering::Relaxed) {
                    match conn.poll_for_event() {
                        Ok(Some(ev)) => {
                            if started_at.elapsed() < STARTUP_SETTLE_WINDOW {
                                continue;
                            }
                            handle_xi_event(&ev, &mut ctx);
                        }
                        Ok(None) => thread::sleep(Duration::from_millis(15)),
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("spawn x11-takeover thread: {e}"))?;

        Ok(Self {
            shutdown,
            handle: Some(handle),
        })
    }

    pub fn stop(mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for X11TakeoverMonitor {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn find_escape_keycode(conn: &RustConnection) -> Option<u32> {
    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let count = max_kc.saturating_sub(min_kc).saturating_add(1);
    let reply = conn
        .get_keyboard_mapping(min_kc, count)
        .ok()?
        .reply()
        .ok()?;
    let per = usize::from(reply.keysyms_per_keycode).max(1);
    for i in 0..usize::from(count) {
        let base = i * per;
        if reply.keysyms.get(base) == Some(&0xff1b) {
            return Some(u32::from(min_kc) + i as u32);
        }
    }
    None
}

struct MonitorCtx {
    xtest_devices: HashSet<DeviceId>,
    esc_keycode: Option<u32>,
    last_esc: Option<Instant>,
    last_motion: Option<Instant>,
    gate: Arc<ActuationGate>,
    bus: Arc<EventBus>,
    session: SessionId,
}

fn handle_xi_event(ev: &Event, ctx: &mut MonitorCtx) {
    match ev {
        Event::XinputRawMotion(m) => {
            if ctx.xtest_devices.contains(&m.sourceid) {
                return;
            }
            // Require 2 motion events within 150 ms to filter single-packet
            // window-mapping / Xephyr focus jitter while still pausing < 40 ms.
            let now = Instant::now();
            let is_sustained = ctx
                .last_motion
                .is_some_and(|prev| now.duration_since(prev) <= MOTION_COALESCE_WINDOW);
            ctx.last_motion = Some(now);
            if is_sustained && ctx.gate.pause() {
                ctx.bus.publish(
                    ctx.session,
                    EventKind::UserTookOver {
                        source: TakeoverSource::Mouse,
                    },
                );
            }
        }
        Event::XinputRawButtonPress(b) => {
            if !ctx.xtest_devices.contains(&b.sourceid) && ctx.gate.pause() {
                ctx.bus.publish(
                    ctx.session,
                    EventKind::UserTookOver {
                        source: TakeoverSource::Mouse,
                    },
                );
            }
        }
        Event::XinputRawKeyPress(k) => {
            if ctx.xtest_devices.contains(&k.sourceid) {
                return;
            }
            if ctx.esc_keycode == Some(k.detail) {
                let now = Instant::now();
                if let Some(prev) = ctx.last_esc
                    && now.duration_since(prev) <= DOUBLE_ESC_WINDOW
                {
                    if ctx.gate.stop() {
                        ctx.bus.publish(
                            ctx.session,
                            EventKind::Stop {
                                reason: StopReason::DoubleEsc,
                            },
                        );
                    }
                    ctx.last_esc = None;
                    return;
                }
                ctx.last_esc = Some(now);
            }
            if ctx.gate.pause() {
                ctx.bus.publish(
                    ctx.session,
                    EventKind::UserTookOver {
                        source: TakeoverSource::Keyboard,
                    },
                );
            }
        }
        _ => {}
    }
}
