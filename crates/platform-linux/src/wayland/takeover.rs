//! Native Wayland physical takeover monitor & Double-Esc kill switch via `/dev/input/event*`.
//!
//! Opens readable physical `evdev` mouse and keyboard devices, explicitly skipping
//! Freefall's own virtual `uinput` device (`VIRTUAL_DEVICE_NAME`) so synthetic
//! actions never trigger a false takeover pause.

use crate::wayland::VIRTUAL_DEVICE_NAME;
use evdev::{Device, EventSummary, KeyCode};
use freefall_core::EventBus;
use freefall_types::events::{StopReason, TakeoverSource};
use freefall_types::{ActuationGate, EventKind, SessionId};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const DOUBLE_ESC_WINDOW: Duration = Duration::from_millis(500);
const STARTUP_SETTLE_WINDOW: Duration = Duration::from_millis(350);
const MOTION_COALESCE_WINDOW: Duration = Duration::from_millis(150);

#[derive(Debug)]
pub struct WaylandTakeoverMonitor {
    shutdown: Arc<AtomicBool>,
    monitored_count: usize,
    handle: Option<JoinHandle<()>>,
}

impl WaylandTakeoverMonitor {
    pub fn start(
        gate: Arc<ActuationGate>,
        bus: Arc<EventBus>,
        session: SessionId,
    ) -> Result<Self, String> {
        let mut physical_devices: Vec<Device> = Vec::new();
        for (_path, dev) in evdev::enumerate() {
            let name = dev.name().unwrap_or("");
            if name.contains(VIRTUAL_DEVICE_NAME) {
                continue;
            }
            let has_rel = dev.supported_relative_axes().is_some();
            let has_keys = dev
                .supported_keys()
                .is_some_and(|k| k.contains(KeyCode::KEY_ESC) || k.contains(KeyCode::BTN_LEFT));
            if !has_rel && !has_keys {
                continue;
            }
            if dev.set_nonblocking(true).is_ok() {
                physical_devices.push(dev);
            }
        }

        let monitored_count = physical_devices.len();
        let shutdown = Arc::new(AtomicBool::new(false));
        if monitored_count == 0 {
            return Ok(Self {
                shutdown,
                monitored_count: 0,
                handle: None,
            });
        }

        let stop_flag = Arc::clone(&shutdown);
        let handle = thread::Builder::new()
            .name("wayland-takeover".into())
            .spawn(move || {
                let started_at = Instant::now();
                let mut last_esc: Option<Instant> = None;
                let mut last_motion: Option<Instant> = None;

                while !stop_flag.load(Ordering::Relaxed) {
                    let mut saw_any = false;
                    for dev in &mut physical_devices {
                        let Ok(events) = dev.fetch_events() else {
                            continue;
                        };
                        for ev in events {
                            saw_any = true;
                            if started_at.elapsed() < STARTUP_SETTLE_WINDOW {
                                continue;
                            }
                            match ev.destructure() {
                                EventSummary::RelativeAxis(_, _, val) if val.abs() >= 2 => {
                                    let now = Instant::now();
                                    let sustained = last_motion.is_some_and(|p| {
                                        now.duration_since(p) <= MOTION_COALESCE_WINDOW
                                    });
                                    last_motion = Some(now);
                                    if sustained && gate.pause() {
                                        bus.publish(
                                            session,
                                            EventKind::UserTookOver {
                                                source: TakeoverSource::Mouse,
                                            },
                                        );
                                    }
                                }
                                EventSummary::Key(_, code, 1) => {
                                    if matches!(
                                        code,
                                        KeyCode::BTN_LEFT
                                            | KeyCode::BTN_RIGHT
                                            | KeyCode::BTN_MIDDLE
                                    ) {
                                        if gate.pause() {
                                            bus.publish(
                                                session,
                                                EventKind::UserTookOver {
                                                    source: TakeoverSource::Mouse,
                                                },
                                            );
                                        }
                                        continue;
                                    }
                                    if code == KeyCode::KEY_ESC {
                                        let now = Instant::now();
                                        if let Some(prev) = last_esc
                                            && now.duration_since(prev) <= DOUBLE_ESC_WINDOW
                                        {
                                            if gate.stop() {
                                                bus.publish(
                                                    session,
                                                    EventKind::Stop {
                                                        reason: StopReason::DoubleEsc,
                                                    },
                                                );
                                            }
                                            last_esc = None;
                                            continue;
                                        }
                                        last_esc = Some(now);
                                    }
                                    if gate.pause() {
                                        bus.publish(
                                            session,
                                            EventKind::UserTookOver {
                                                source: TakeoverSource::Keyboard,
                                            },
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    if !saw_any {
                        thread::sleep(Duration::from_millis(12));
                    }
                }
            })
            .map_err(|e| format!("spawn wayland-takeover thread: {e}"))?;

        Ok(Self {
            shutdown,
            monitored_count,
            handle: Some(handle),
        })
    }

    pub fn monitored_device_count(&self) -> usize {
        self.monitored_count
    }

    pub fn stop(mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for WaylandTakeoverMonitor {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
