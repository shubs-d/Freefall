//! Native Wayland input backend combining `zwlr_virtual_pointer_v1` (compositor-native
//! absolute pointer/buttons/scroll on Hyprland/wlroots), dedicated `uinput` device
//! (`"Freefall Virtual Input"`) for keyboard & pointer fallback, and `wl-copy`/`wl-paste`
//! clipboard paste-and-restore for long or UTF-8 text.

use crate::wayland::VIRTUAL_DEVICE_NAME;
use crate::wayland::capture::{query_hypr_cursor_pos, query_hypr_screen_size};
use evdev::uinput::VirtualDevice;
use evdev::{
    AbsInfo, AbsoluteAxisCode, AttributeSet, EventType, InputEvent, KeyCode, RelativeAxisCode,
    UinputAbsSetup,
};
use freefall_input::{InputBackend, InputError};
use freefall_policy::MouseButton;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use wayland_client::protocol::{wl_output, wl_pointer, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1, zwlr_virtual_pointer_v1,
};

pub struct WaylandInput {
    wlr_ptr: Option<WlrVirtualPointer>,
    uinput: VirtualDevice,
    screen_w: u32,
    screen_h: u32,
    cursor_pos: (i32, i32),
    epoch: Instant,
}

impl std::fmt::Debug for WaylandInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaylandInput")
            .field("has_wlr_virtual_pointer", &self.wlr_ptr.is_some())
            .field("screen", &(self.screen_w, self.screen_h))
            .field("cursor_pos", &self.cursor_pos)
            .finish()
    }
}

struct WlrVirtualPointer {
    conn: Connection,
    pointer: zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
}

#[derive(Default)]
struct WlrPtrRegistry {
    output: Option<wl_output::WlOutput>,
    mgr: Option<zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1>,
}

impl WlrVirtualPointer {
    fn try_connect() -> Option<Self> {
        let conn = Connection::connect_to_env().ok()?;
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let _reg = conn.display().get_registry(&qh, ());
        let mut state = WlrPtrRegistry::default();
        queue.roundtrip(&mut state).ok()?;
        let mgr = state.mgr.clone()?;
        let pointer = mgr.create_virtual_pointer_with_output(None, state.output.as_ref(), &qh, ());
        queue.roundtrip(&mut state).ok()?;
        Some(Self { conn, pointer })
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for WlrPtrRegistry {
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
                "wl_output" if state.output.is_none() => {
                    state.output = Some(registry.bind(name, version.min(3), qh, ()));
                }
                "zwlr_virtual_pointer_manager_v1" => {
                    state.mgr = Some(registry.bind(name, version.min(2), qh, ()));
                }
                _ => {}
            }
        }
    }
}

wayland_client::delegate_noop!(WlrPtrRegistry: ignore wl_output::WlOutput);
wayland_client::delegate_noop!(WlrPtrRegistry: ignore zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(WlrPtrRegistry: ignore zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1);

impl WaylandInput {
    pub fn connect(screen_size_hint: Option<(u32, u32)>) -> Result<Self, InputError> {
        let (w, h) = screen_size_hint
            .or_else(query_hypr_screen_size)
            .unwrap_or((1920, 1080));
        let screen_w = w.max(1);
        let screen_h = h.max(1);

        let mut keys = AttributeSet::<KeyCode>::new();
        for &kc in all_supported_keys() {
            keys.insert(kc);
        }
        let mut rel_axes = AttributeSet::<RelativeAxisCode>::new();
        rel_axes.insert(RelativeAxisCode::REL_WHEEL);
        rel_axes.insert(RelativeAxisCode::REL_HWHEEL);

        let abs_x = UinputAbsSetup::new(
            AbsoluteAxisCode::ABS_X,
            AbsInfo::new(0, 0, (screen_w - 1) as i32, 0, 0, 1),
        );
        let abs_y = UinputAbsSetup::new(
            AbsoluteAxisCode::ABS_Y,
            AbsInfo::new(0, 0, (screen_h - 1) as i32, 0, 0, 1),
        );

        let uinput = VirtualDevice::builder()
            .map_err(|e| {
                InputError::Backend(format!(
                    "open /dev/uinput failed ({e}); ensure uinput ACL/udev permissions are active"
                ))
            })?
            .name(VIRTUAL_DEVICE_NAME)
            .with_keys(&keys)
            .map_err(|e| InputError::Backend(format!("uinput keys: {e}")))?
            .with_relative_axes(&rel_axes)
            .map_err(|e| InputError::Backend(format!("uinput rel axes: {e}")))?
            .with_absolute_axis(&abs_x)
            .map_err(|e| InputError::Backend(format!("uinput abs_x: {e}")))?
            .with_absolute_axis(&abs_y)
            .map_err(|e| InputError::Backend(format!("uinput abs_y: {e}")))?
            .build()
            .map_err(|e| InputError::Backend(format!("uinput build: {e}")))?;

        // Give libinput/compositor ~180 ms to register the newly created virtual keyboard.
        thread::sleep(Duration::from_millis(180));

        let wlr_ptr = WlrVirtualPointer::try_connect();
        let cursor_pos =
            query_hypr_cursor_pos().unwrap_or(((screen_w / 2) as i32, (screen_h / 2) as i32));

        Ok(Self {
            wlr_ptr,
            uinput,
            screen_w,
            screen_h,
            cursor_pos,
            epoch: Instant::now(),
        })
    }

    fn now_ms(&self) -> u32 {
        self.epoch.elapsed().as_millis() as u32
    }

    fn emit_key(&mut self, kc: KeyCode, pressed: bool) -> Result<(), InputError> {
        let val = i32::from(pressed);
        self.uinput
            .emit(&[InputEvent::new(EventType::KEY.0, kc.0, val)])
            .map_err(|e| InputError::Backend(format!("uinput key emit: {e}")))
    }

    fn tap_key(&mut self, kc: KeyCode, shift: bool) -> Result<(), InputError> {
        if shift {
            self.emit_key(KeyCode::KEY_LEFTSHIFT, true)?;
        }
        self.emit_key(kc, true)?;
        self.emit_key(kc, false)?;
        if shift {
            self.emit_key(KeyCode::KEY_LEFTSHIFT, false)?;
        }
        Ok(())
    }
}

impl InputBackend for WaylandInput {
    fn pointer_position(&self) -> Result<(i32, i32), InputError> {
        Ok(query_hypr_cursor_pos().unwrap_or(self.cursor_pos))
    }

    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        let cx = x.clamp(0, (self.screen_w - 1) as i32);
        let cy = y.clamp(0, (self.screen_h - 1) as i32);
        self.cursor_pos = (cx, cy);

        let t = self.now_ms();
        if let Some(ref wlr) = self.wlr_ptr {
            wlr.pointer
                .motion_absolute(t, cx as u32, cy as u32, self.screen_w, self.screen_h);
            wlr.pointer.frame();
            wlr.conn
                .flush()
                .map_err(|e| InputError::Backend(format!("wayland virtual_pointer flush: {e}")))?;
            return Ok(());
        }

        self.uinput
            .emit(&[
                InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_X.0, cx),
                InputEvent::new(EventType::ABSOLUTE.0, AbsoluteAxisCode::ABS_Y.0, cy),
            ])
            .map_err(|e| InputError::Backend(format!("uinput move emit: {e}")))
    }

    fn mouse_button(&mut self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
        let kc = match button {
            MouseButton::Left => KeyCode::BTN_LEFT,
            MouseButton::Right => KeyCode::BTN_RIGHT,
            MouseButton::Middle => KeyCode::BTN_MIDDLE,
        };
        let t = self.now_ms();
        if let Some(ref wlr) = self.wlr_ptr {
            let state = if pressed {
                wl_pointer::ButtonState::Pressed
            } else {
                wl_pointer::ButtonState::Released
            };
            wlr.pointer.button(t, u32::from(kc.0), state);
            wlr.pointer.frame();
            wlr.conn
                .flush()
                .map_err(|e| InputError::Backend(format!("wayland button flush: {e}")))?;
            return Ok(());
        }
        self.emit_key(kc, pressed)
    }

    fn scroll(&mut self, delta_x: i32, delta_y: i32) -> Result<(), InputError> {
        let t = self.now_ms();
        if let Some(ref wlr) = self.wlr_ptr {
            if delta_y != 0 {
                // Wayland vertical scroll: positive axis value scrolls down.
                wlr.pointer.axis(
                    t,
                    wl_pointer::Axis::VerticalScroll,
                    f64::from(-delta_y) * 15.0,
                );
            }
            if delta_x != 0 {
                wlr.pointer.axis(
                    t,
                    wl_pointer::Axis::HorizontalScroll,
                    f64::from(delta_x) * 15.0,
                );
            }
            wlr.pointer.frame();
            wlr.conn
                .flush()
                .map_err(|e| InputError::Backend(format!("wayland scroll flush: {e}")))?;
            return Ok(());
        }

        let mut evs = Vec::new();
        if delta_y != 0 {
            evs.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_WHEEL.0,
                delta_y,
            ));
        }
        if delta_x != 0 {
            evs.push(InputEvent::new(
                EventType::RELATIVE.0,
                RelativeAxisCode::REL_HWHEEL.0,
                delta_x,
            ));
        }
        if !evs.is_empty() {
            self.uinput
                .emit(&evs)
                .map_err(|e| InputError::Backend(format!("uinput scroll: {e}")))?;
        }
        Ok(())
    }

    fn key_combo(&mut self, combo: &str) -> Result<(), InputError> {
        let parts: Vec<&str> = combo
            .split('+')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if parts.is_empty() {
            return Err(InputError::Backend("empty key combo".into()));
        }

        let mut codes = Vec::with_capacity(parts.len() + 1);
        for part in parts {
            let (kc, needs_shift) = named_key_to_keycode(part)
                .ok_or_else(|| InputError::Backend(format!("unknown key '{part}'")))?;
            if needs_shift && !codes.contains(&KeyCode::KEY_LEFTSHIFT) {
                codes.push(KeyCode::KEY_LEFTSHIFT);
            }
            codes.push(kc);
        }

        for &kc in &codes {
            self.emit_key(kc, true)?;
        }
        thread::sleep(Duration::from_millis(12));
        for &kc in codes.iter().rev() {
            self.emit_key(kc, false)?;
        }
        Ok(())
    }

    fn type_text_char(&mut self, ch: char) -> Result<(), InputError> {
        if let Some((kc, shift)) = ascii_to_keycode(ch) {
            return self.tap_key(kc, shift);
        }
        // Non-ASCII character fallback: use `wtype` or clipboard paste.
        let s = ch.to_string();
        if self.paste_text_preserving_clipboard(&s, false)? {
            return Ok(());
        }
        Err(InputError::Backend(format!(
            "cannot type non-ASCII character '{ch}' without wl-copy/wtype"
        )))
    }

    fn paste_text_preserving_clipboard(
        &mut self,
        text: &str,
        in_terminal: bool,
    ) -> Result<bool, InputError> {
        let prev = Command::new("wl-paste")
            .arg("--no-newline")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| o.stdout);

        let Ok(mut copy) = Command::new("wl-copy").stdin(Stdio::piped()).spawn() else {
            return Ok(false);
        };
        if let Some(mut stdin) = copy.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let Ok(status) = copy.wait() else {
            return Ok(false);
        };
        if !status.success() {
            return Ok(false);
        }

        thread::sleep(Duration::from_millis(20));
        let paste_combo = if in_terminal {
            "Ctrl+Shift+v"
        } else {
            "Ctrl+v"
        };
        self.key_combo(paste_combo)?;
        thread::sleep(Duration::from_millis(35));

        if let Some(old_bytes) = prev
            && let Ok(mut restore) = Command::new("wl-copy").stdin(Stdio::piped()).spawn()
        {
            if let Some(mut stdin) = restore.stdin.take() {
                let _ = stdin.write_all(&old_bytes);
            }
            let _ = restore.wait();
        }
        Ok(true)
    }
}

fn ascii_to_keycode(ch: char) -> Option<(KeyCode, bool)> {
    Some(match ch {
        'a' => (KeyCode::KEY_A, false),
        'b' => (KeyCode::KEY_B, false),
        'c' => (KeyCode::KEY_C, false),
        'd' => (KeyCode::KEY_D, false),
        'e' => (KeyCode::KEY_E, false),
        'f' => (KeyCode::KEY_F, false),
        'g' => (KeyCode::KEY_G, false),
        'h' => (KeyCode::KEY_H, false),
        'i' => (KeyCode::KEY_I, false),
        'j' => (KeyCode::KEY_J, false),
        'k' => (KeyCode::KEY_K, false),
        'l' => (KeyCode::KEY_L, false),
        'm' => (KeyCode::KEY_M, false),
        'n' => (KeyCode::KEY_N, false),
        'o' => (KeyCode::KEY_O, false),
        'p' => (KeyCode::KEY_P, false),
        'q' => (KeyCode::KEY_Q, false),
        'r' => (KeyCode::KEY_R, false),
        's' => (KeyCode::KEY_S, false),
        't' => (KeyCode::KEY_T, false),
        'u' => (KeyCode::KEY_U, false),
        'v' => (KeyCode::KEY_V, false),
        'w' => (KeyCode::KEY_W, false),
        'x' => (KeyCode::KEY_X, false),
        'y' => (KeyCode::KEY_Y, false),
        'z' => (KeyCode::KEY_Z, false),
        'A'..='Z' => {
            let (kc, _) = ascii_to_keycode(ch.to_ascii_lowercase())?;
            (kc, true)
        }
        '1' => (KeyCode::KEY_1, false),
        '2' => (KeyCode::KEY_2, false),
        '3' => (KeyCode::KEY_3, false),
        '4' => (KeyCode::KEY_4, false),
        '5' => (KeyCode::KEY_5, false),
        '6' => (KeyCode::KEY_6, false),
        '7' => (KeyCode::KEY_7, false),
        '8' => (KeyCode::KEY_8, false),
        '9' => (KeyCode::KEY_9, false),
        '0' => (KeyCode::KEY_0, false),
        '!' => (KeyCode::KEY_1, true),
        '@' => (KeyCode::KEY_2, true),
        '#' => (KeyCode::KEY_3, true),
        '$' => (KeyCode::KEY_4, true),
        '%' => (KeyCode::KEY_5, true),
        '^' => (KeyCode::KEY_6, true),
        '&' => (KeyCode::KEY_7, true),
        '*' => (KeyCode::KEY_8, true),
        '(' => (KeyCode::KEY_9, true),
        ')' => (KeyCode::KEY_0, true),
        ' ' => (KeyCode::KEY_SPACE, false),
        '\n' | '\r' => (KeyCode::KEY_ENTER, false),
        '\t' => (KeyCode::KEY_TAB, false),
        '-' => (KeyCode::KEY_MINUS, false),
        '_' => (KeyCode::KEY_MINUS, true),
        '=' => (KeyCode::KEY_EQUAL, false),
        '+' => (KeyCode::KEY_EQUAL, true),
        '[' => (KeyCode::KEY_LEFTBRACE, false),
        '{' => (KeyCode::KEY_LEFTBRACE, true),
        ']' => (KeyCode::KEY_RIGHTBRACE, false),
        '}' => (KeyCode::KEY_RIGHTBRACE, true),
        '\\' => (KeyCode::KEY_BACKSLASH, false),
        '|' => (KeyCode::KEY_BACKSLASH, true),
        ';' => (KeyCode::KEY_SEMICOLON, false),
        ':' => (KeyCode::KEY_SEMICOLON, true),
        '\'' => (KeyCode::KEY_APOSTROPHE, false),
        '"' => (KeyCode::KEY_APOSTROPHE, true),
        '`' => (KeyCode::KEY_GRAVE, false),
        '~' => (KeyCode::KEY_GRAVE, true),
        ',' => (KeyCode::KEY_COMMA, false),
        '<' => (KeyCode::KEY_COMMA, true),
        '.' => (KeyCode::KEY_DOT, false),
        '>' => (KeyCode::KEY_DOT, true),
        '/' => (KeyCode::KEY_SLASH, false),
        '?' => (KeyCode::KEY_SLASH, true),
        _ => return None,
    })
}

fn named_key_to_keycode(name: &str) -> Option<(KeyCode, bool)> {
    let lower = name.trim().to_ascii_lowercase();
    Some(match lower.as_str() {
        "return" | "enter" => (KeyCode::KEY_ENTER, false),
        "tab" => (KeyCode::KEY_TAB, false),
        "escape" | "esc" => (KeyCode::KEY_ESC, false),
        "backspace" => (KeyCode::KEY_BACKSPACE, false),
        "delete" | "del" => (KeyCode::KEY_DELETE, false),
        "space" => (KeyCode::KEY_SPACE, false),
        "up" => (KeyCode::KEY_UP, false),
        "down" => (KeyCode::KEY_DOWN, false),
        "left" => (KeyCode::KEY_LEFT, false),
        "right" => (KeyCode::KEY_RIGHT, false),
        "home" => (KeyCode::KEY_HOME, false),
        "end" => (KeyCode::KEY_END, false),
        "page_up" | "pageup" => (KeyCode::KEY_PAGEUP, false),
        "page_down" | "pagedown" => (KeyCode::KEY_PAGEDOWN, false),
        "ctrl" | "control" | "control_l" => (KeyCode::KEY_LEFTCTRL, false),
        "alt" | "alt_l" => (KeyCode::KEY_LEFTALT, false),
        "shift" | "shift_l" => (KeyCode::KEY_LEFTSHIFT, false),
        "super" | "super_l" | "win" | "meta" => (KeyCode::KEY_LEFTMETA, false),
        "f1" => (KeyCode::KEY_F1, false),
        "f2" => (KeyCode::KEY_F2, false),
        "f3" => (KeyCode::KEY_F3, false),
        "f4" => (KeyCode::KEY_F4, false),
        "f5" => (KeyCode::KEY_F5, false),
        "f6" => (KeyCode::KEY_F6, false),
        "f7" => (KeyCode::KEY_F7, false),
        "f8" => (KeyCode::KEY_F8, false),
        "f9" => (KeyCode::KEY_F9, false),
        "f10" => (KeyCode::KEY_F10, false),
        "f11" => (KeyCode::KEY_F11, false),
        "f12" => (KeyCode::KEY_F12, false),
        _ => {
            let mut chars = name.trim().chars();
            let c = chars.next()?;
            if chars.next().is_none() {
                return ascii_to_keycode(c);
            }
            return None;
        }
    })
}

fn all_supported_keys() -> &'static [KeyCode] {
    &[
        KeyCode::BTN_LEFT,
        KeyCode::BTN_RIGHT,
        KeyCode::BTN_MIDDLE,
        KeyCode::KEY_A,
        KeyCode::KEY_B,
        KeyCode::KEY_C,
        KeyCode::KEY_D,
        KeyCode::KEY_E,
        KeyCode::KEY_F,
        KeyCode::KEY_G,
        KeyCode::KEY_H,
        KeyCode::KEY_I,
        KeyCode::KEY_J,
        KeyCode::KEY_K,
        KeyCode::KEY_L,
        KeyCode::KEY_M,
        KeyCode::KEY_N,
        KeyCode::KEY_O,
        KeyCode::KEY_P,
        KeyCode::KEY_Q,
        KeyCode::KEY_R,
        KeyCode::KEY_S,
        KeyCode::KEY_T,
        KeyCode::KEY_U,
        KeyCode::KEY_V,
        KeyCode::KEY_W,
        KeyCode::KEY_X,
        KeyCode::KEY_Y,
        KeyCode::KEY_Z,
        KeyCode::KEY_1,
        KeyCode::KEY_2,
        KeyCode::KEY_3,
        KeyCode::KEY_4,
        KeyCode::KEY_5,
        KeyCode::KEY_6,
        KeyCode::KEY_7,
        KeyCode::KEY_8,
        KeyCode::KEY_9,
        KeyCode::KEY_0,
        KeyCode::KEY_ENTER,
        KeyCode::KEY_ESC,
        KeyCode::KEY_BACKSPACE,
        KeyCode::KEY_TAB,
        KeyCode::KEY_SPACE,
        KeyCode::KEY_MINUS,
        KeyCode::KEY_EQUAL,
        KeyCode::KEY_LEFTBRACE,
        KeyCode::KEY_RIGHTBRACE,
        KeyCode::KEY_BACKSLASH,
        KeyCode::KEY_SEMICOLON,
        KeyCode::KEY_APOSTROPHE,
        KeyCode::KEY_GRAVE,
        KeyCode::KEY_COMMA,
        KeyCode::KEY_DOT,
        KeyCode::KEY_SLASH,
        KeyCode::KEY_LEFTSHIFT,
        KeyCode::KEY_LEFTCTRL,
        KeyCode::KEY_LEFTALT,
        KeyCode::KEY_LEFTMETA,
        KeyCode::KEY_DELETE,
        KeyCode::KEY_HOME,
        KeyCode::KEY_END,
        KeyCode::KEY_PAGEUP,
        KeyCode::KEY_PAGEDOWN,
        KeyCode::KEY_UP,
        KeyCode::KEY_DOWN,
        KeyCode::KEY_LEFT,
        KeyCode::KEY_RIGHT,
        KeyCode::KEY_F1,
        KeyCode::KEY_F2,
        KeyCode::KEY_F3,
        KeyCode::KEY_F4,
        KeyCode::KEY_F5,
        KeyCode::KEY_F6,
        KeyCode::KEY_F7,
        KeyCode::KEY_F8,
        KeyCode::KEY_F9,
        KeyCode::KEY_F10,
        KeyCode::KEY_F11,
        KeyCode::KEY_F12,
    ]
}
