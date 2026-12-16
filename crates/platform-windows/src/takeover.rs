//! Win32 global takeover monitor & Double-Esc kill switch via `WH_MOUSE_LL` and `WH_KEYBOARD_LL`.
//!
//! Filters out synthetic packets tagged with `dwExtraInfo == SYNTHETIC_EXTRA_INFO` (`0xFF46_5246`),
//! pausing `ActuationGate` within `< 10 ms` of any physical mouse or keyboard input.

use crate::dpi_uipi::SYNTHETIC_EXTRA_INFO;
use freefall_core::EventBus;
use freefall_types::events::{StopReason, TakeoverSource};
use freefall_types::{ActuationGate, EventKind, SessionId};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT,
    PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN,
    WM_SYSKEYDOWN,
};

const DOUBLE_ESC_WINDOW: Duration = Duration::from_millis(500);
const STARTUP_SETTLE_WINDOW: Duration = Duration::from_millis(350);
const MOTION_COALESCE_WINDOW: Duration = Duration::from_millis(150);

struct HookState {
    started_at: Instant,
    last_esc: Option<Instant>,
    last_motion: Option<Instant>,
    gate: Arc<ActuationGate>,
    bus: Arc<EventBus>,
    session: SessionId,
}

static GLOBAL_HOOK_STATE: OnceLock<Mutex<Option<HookState>>> = OnceLock::new();

fn hook_slot() -> &'static Mutex<Option<HookState>> {
    GLOBAL_HOOK_STATE.get_or_init(|| Mutex::new(None))
}

#[derive(Debug)]
pub struct WinTakeoverMonitor {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl WinTakeoverMonitor {
    pub fn start(
        gate: Arc<ActuationGate>,
        bus: Arc<EventBus>,
        session: SessionId,
    ) -> Result<Self, String> {
        if let Ok(mut guard) = hook_slot().lock() {
            *guard = Some(HookState {
                started_at: Instant::now(),
                last_esc: None,
                last_motion: None,
                gate,
                bus,
                session,
            });
        }

        let (tid_tx, tid_rx) = std::sync::mpsc::sync_channel::<Result<u32, String>>(1);
        let handle = thread::Builder::new()
            .name("win32-takeover".into())
            .spawn(move || {
                // SAFETY: Installs low-level mouse & keyboard hooks on a dedicated message-loop thread
                // and unhooks both cleanly on `WM_QUIT`.
                unsafe {
                    let tid = GetCurrentThreadId();
                    let mouse_hook =
                        match SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_ll_proc), None, 0) {
                            Ok(h) => h,
                            Err(e) => {
                                let _ = tid_tx
                                    .send(Err(format!("SetWindowsHookExW(WH_MOUSE_LL): {e}")));
                                return;
                            }
                        };
                    let kbd_hook =
                        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(kbd_ll_proc), None, 0) {
                            Ok(h) => h,
                            Err(e) => {
                                let _ = UnhookWindowsHookEx(mouse_hook);
                                let _ = tid_tx
                                    .send(Err(format!("SetWindowsHookExW(WH_KEYBOARD_LL): {e}")));
                                return;
                            }
                        };
                    let _ = tid_tx.send(Ok(tid));

                    let mut msg = MSG::default();
                    while GetMessageW(&raw mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&raw const msg);
                        DispatchMessageW(&raw const msg);
                    }

                    let _ = UnhookWindowsHookEx(kbd_hook);
                    let _ = UnhookWindowsHookEx(mouse_hook);
                }
            })
            .map_err(|e| format!("spawn win32-takeover: {e}"))?;

        let thread_id = tid_rx
            .recv()
            .map_err(|_| "win32-takeover startup channel closed".to_owned())??;

        Ok(Self {
            thread_id,
            handle: Some(handle),
        })
    }

    pub fn stop(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        if let Some(h) = self.handle.take() {
            // SAFETY: Posts `WM_QUIT` to our dedicated hook message-pump thread.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = h.join();
            if let Ok(mut guard) = hook_slot().lock() {
                *guard = None;
            }
        }
    }
}

impl Drop for WinTakeoverMonitor {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

unsafe extern "system" fn mouse_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        // SAFETY: `lparam` points to `MSLLHOOKSTRUCT` when `code >= 0` in `WH_MOUSE_LL`.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if info.dwExtraInfo != SYNTHETIC_EXTRA_INFO
            && let Ok(mut guard) = hook_slot().lock()
            && let Some(ref mut st) = *guard
            && st.started_at.elapsed() >= STARTUP_SETTLE_WINDOW
        {
            let msg = wparam.0 as u32;
            if msg == WM_MOUSEMOVE {
                let now = Instant::now();
                let sustained = st
                    .last_motion
                    .is_some_and(|p| now.duration_since(p) <= MOTION_COALESCE_WINDOW);
                st.last_motion = Some(now);
                if sustained && st.gate.pause() {
                    st.bus.publish(
                        st.session,
                        EventKind::UserTookOver {
                            source: TakeoverSource::Mouse,
                        },
                    );
                }
            } else if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN)
                && st.gate.pause()
            {
                st.bus.publish(
                    st.session,
                    EventKind::UserTookOver {
                        source: TakeoverSource::Mouse,
                    },
                );
            }
        }
    }
    // SAFETY: Forwards event down the Win32 hook chain without blocking physical user input.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn kbd_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let msg = wparam.0 as u32;
        if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
            // SAFETY: `lparam` points to `KBDLLHOOKSTRUCT` when `code >= 0` in `WH_KEYBOARD_LL`.
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            if info.dwExtraInfo != SYNTHETIC_EXTRA_INFO
                && let Ok(mut guard) = hook_slot().lock()
                && let Some(ref mut st) = *guard
                && st.started_at.elapsed() >= STARTUP_SETTLE_WINDOW
            {
                if info.vkCode == u32::from(VK_ESCAPE.0) {
                    let now = Instant::now();
                    if let Some(prev) = st.last_esc
                        && now.duration_since(prev) <= DOUBLE_ESC_WINDOW
                    {
                        if st.gate.stop() {
                            st.bus.publish(
                                st.session,
                                EventKind::Stop {
                                    reason: StopReason::DoubleEsc,
                                },
                            );
                        }
                        st.last_esc = None;
                        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
                    }
                    st.last_esc = Some(now);
                }
                if st.gate.pause() {
                    st.bus.publish(
                        st.session,
                        EventKind::UserTookOver {
                            source: TakeoverSource::Keyboard,
                        },
                    );
                }
            }
        }
    }
    // SAFETY: Always forwards key event to the focused application.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
