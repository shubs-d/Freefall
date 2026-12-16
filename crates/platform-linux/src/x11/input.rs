//! X11 synthetic input via the XTest extension.

use freefall_input::{InputBackend, InputError};
use freefall_policy::MouseButton;
use std::collections::HashMap;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{self, ConnectionExt, Keysym, Window};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

type KeysymMap = HashMap<Keysym, (u8, bool)>;

pub struct X11Input {
    conn: RustConnection,
    root: Window,
    keymap: KeysymMap,
    shift_keycode: u8,
}

impl std::fmt::Debug for X11Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("X11Input")
            .field("root", &self.root)
            .field("mapped_keysyms", &self.keymap.len())
            .finish()
    }
}

impl X11Input {
    pub fn connect(display: Option<&str>) -> Result<Self, InputError> {
        let (conn, screen_num) =
            RustConnection::connect(display).map_err(|e| InputError::Backend(e.to_string()))?;
        let root = conn
            .setup()
            .roots
            .get(screen_num)
            .ok_or_else(|| InputError::Backend("missing X11 screen".into()))?
            .root;

        // Verify XTest extension is available.
        conn.xtest_get_version(2, 2)
            .map_err(|e| InputError::Backend(e.to_string()))?
            .reply()
            .map_err(|e| InputError::Backend(format!("XTest unavailable: {e}")))?;

        let (keymap, shift_keycode) = build_keymap(&conn)?;
        Ok(Self {
            conn,
            root,
            keymap,
            shift_keycode,
        })
    }

    fn fake_event(&self, type_: u8, detail: u8, x: i16, y: i16) -> Result<(), InputError> {
        self.conn
            .xtest_fake_input(type_, detail, 0, self.root, x, y, 0)
            .map_err(|e| InputError::Backend(e.to_string()))?;
        self.conn
            .flush()
            .map_err(|e| InputError::Backend(e.to_string()))?;
        Ok(())
    }

    fn tap_keycode(&self, keycode: u8, shift: bool) -> Result<(), InputError> {
        if shift && self.shift_keycode != 0 {
            self.fake_event(xproto::KEY_PRESS_EVENT, self.shift_keycode, 0, 0)?;
        }
        self.fake_event(xproto::KEY_PRESS_EVENT, keycode, 0, 0)?;
        self.fake_event(xproto::KEY_RELEASE_EVENT, keycode, 0, 0)?;
        if shift && self.shift_keycode != 0 {
            self.fake_event(xproto::KEY_RELEASE_EVENT, self.shift_keycode, 0, 0)?;
        }
        Ok(())
    }

    fn lookup_keysym(&self, sym: Keysym) -> Result<(u8, bool), InputError> {
        self.keymap
            .get(&sym)
            .copied()
            .ok_or_else(|| InputError::Backend(format!("unmapped X11 keysym 0x{sym:x}")))
    }
}

fn build_keymap(conn: &RustConnection) -> Result<(KeysymMap, u8), InputError> {
    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let count = max_kc.saturating_sub(min_kc).saturating_add(1);
    let reply = conn
        .get_keyboard_mapping(min_kc, count)
        .map_err(|e| InputError::Backend(e.to_string()))?
        .reply()
        .map_err(|e| InputError::Backend(e.to_string()))?;

    let per_kc = usize::from(reply.keysyms_per_keycode).max(1);
    let mut map = HashMap::new();
    let mut shift_kc = 0u8;

    for i in 0..usize::from(count) {
        let kc = min_kc + i as u8;
        let base = i * per_kc;
        if base >= reply.keysyms.len() {
            break;
        }
        let normal = reply.keysyms[base];
        if normal != 0 {
            if normal == 0xffe1 {
                // XK_Shift_L
                shift_kc = kc;
            }
            map.entry(normal).or_insert((kc, false));
        }
        if per_kc >= 2 && base + 1 < reply.keysyms.len() {
            let shifted = reply.keysyms[base + 1];
            if shifted != 0 && shifted != normal {
                map.entry(shifted).or_insert((kc, true));
            }
        }
    }
    Ok((map, shift_kc))
}

fn char_to_keysym(ch: char) -> Option<Keysym> {
    match ch {
        '\n' | '\r' => Some(0xff0d),
        '\t' => Some(0xff09),
        ' '..='~' => Some(ch as u32),
        _ => None,
    }
}

fn named_key_to_keysym(name: &str) -> Option<Keysym> {
    let lower = name.trim().to_ascii_lowercase();
    match lower.as_str() {
        "return" | "enter" => Some(0xff0d),
        "tab" => Some(0xff09),
        "escape" | "esc" => Some(0xff1b),
        "backspace" => Some(0xff08),
        "delete" | "del" => Some(0xffff),
        "space" => Some(0x0020),
        "up" => Some(0xff52),
        "down" => Some(0xff54),
        "left" => Some(0xff51),
        "right" => Some(0xff53),
        "home" => Some(0xff50),
        "end" => Some(0xff57),
        "page_up" | "pageup" => Some(0xff55),
        "page_down" | "pagedown" => Some(0xff56),
        "ctrl" | "control" | "control_l" => Some(0xffe3),
        "alt" | "alt_l" => Some(0xffe9),
        "shift" | "shift_l" => Some(0xffe1),
        "super" | "super_l" | "win" | "meta" => Some(0xffeb),
        "f1" => Some(0xffbe),
        "f2" => Some(0xffbf),
        "f3" => Some(0xffc0),
        "f4" => Some(0xffc1),
        "f5" => Some(0xffc2),
        "f6" => Some(0xffc3),
        "f7" => Some(0xffc4),
        "f8" => Some(0xffc5),
        "f9" => Some(0xffc6),
        "f10" => Some(0xffc7),
        "f11" => Some(0xffc8),
        "f12" => Some(0xffc9),
        _ => {
            let mut chars = name.trim().chars();
            let c = chars.next()?;
            if chars.next().is_none() {
                char_to_keysym(c)
            } else {
                None
            }
        }
    }
}

impl InputBackend for X11Input {
    fn pointer_position(&self) -> Result<(i32, i32), InputError> {
        let reply = self
            .conn
            .query_pointer(self.root)
            .map_err(|e| InputError::Backend(e.to_string()))?
            .reply()
            .map_err(|e| InputError::Backend(e.to_string()))?;
        Ok((i32::from(reply.root_x), i32::from(reply.root_y)))
    }

    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        let rx = x.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        let ry = y.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        self.fake_event(xproto::MOTION_NOTIFY_EVENT, 0, rx, ry)
    }

    fn mouse_button(&mut self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
        let detail = match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
        };
        let ev = if pressed {
            xproto::BUTTON_PRESS_EVENT
        } else {
            xproto::BUTTON_RELEASE_EVENT
        };
        self.fake_event(ev, detail, 0, 0)
    }

    fn scroll(&mut self, delta_x: i32, delta_y: i32) -> Result<(), InputError> {
        // X11 wheel buttons: 4=up, 5=down, 6=left, 7=right.
        let (v_btn, v_cnt) = if delta_y > 0 {
            (4u8, delta_y.unsigned_abs())
        } else {
            (5u8, delta_y.unsigned_abs())
        };
        for _ in 0..v_cnt {
            self.fake_event(xproto::BUTTON_PRESS_EVENT, v_btn, 0, 0)?;
            self.fake_event(xproto::BUTTON_RELEASE_EVENT, v_btn, 0, 0)?;
        }
        let (h_btn, h_cnt) = if delta_x < 0 {
            (6u8, delta_x.unsigned_abs())
        } else {
            (7u8, delta_x.unsigned_abs())
        };
        for _ in 0..h_cnt {
            self.fake_event(xproto::BUTTON_PRESS_EVENT, h_btn, 0, 0)?;
            self.fake_event(xproto::BUTTON_RELEASE_EVENT, h_btn, 0, 0)?;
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

        let mut keycodes = Vec::with_capacity(parts.len());
        for part in parts {
            let sym = named_key_to_keysym(part)
                .ok_or_else(|| InputError::Backend(format!("unknown key '{part}'")))?;
            let (kc, needs_shift) = self.lookup_keysym(sym)?;
            if needs_shift && self.shift_keycode != 0 && !keycodes.contains(&self.shift_keycode) {
                keycodes.push(self.shift_keycode);
            }
            keycodes.push(kc);
        }

        for &kc in &keycodes {
            self.fake_event(xproto::KEY_PRESS_EVENT, kc, 0, 0)?;
        }
        for &kc in keycodes.iter().rev() {
            self.fake_event(xproto::KEY_RELEASE_EVENT, kc, 0, 0)?;
        }
        Ok(())
    }

    fn type_text_char(&mut self, ch: char) -> Result<(), InputError> {
        if let Some(sym) = char_to_keysym(ch)
            && let Ok((kc, shift)) = self.lookup_keysym(sym)
        {
            return self.tap_keycode(kc, shift);
        }
        let s = ch.to_string();
        if self.paste_text_preserving_clipboard(&s, false)? {
            return Ok(());
        }
        Err(InputError::Backend(format!(
            "unsupported char '{ch}' in X11 typing (install xclip for Unicode clipboard fallback)"
        )))
    }

    fn paste_text_preserving_clipboard(
        &mut self,
        text: &str,
        in_terminal: bool,
    ) -> Result<bool, InputError> {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let prev = Command::new("xclip")
            .args(["-selection", "clipboard", "-o"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| o.stdout);

        let Ok(mut copy) = Command::new("xclip")
            .args(["-selection", "clipboard", "-i"])
            .stdin(Stdio::piped())
            .spawn()
        else {
            return Ok(false);
        };
        if let Some(mut stdin) = copy.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if !copy.wait().is_ok_and(|s| s.success()) {
            return Ok(false);
        }

        std::thread::sleep(std::time::Duration::from_millis(20));
        self.key_combo(if in_terminal {
            "Ctrl+Shift+v"
        } else {
            "Ctrl+v"
        })?;
        std::thread::sleep(std::time::Duration::from_millis(30));

        if let Some(old_bytes) = prev
            && let Ok(mut restore) = Command::new("xclip")
                .args(["-selection", "clipboard", "-i"])
                .stdin(Stdio::piped())
                .spawn()
        {
            if let Some(mut stdin) = restore.stdin.take() {
                let _ = stdin.write_all(&old_bytes);
            }
            let _ = restore.wait();
        }
        Ok(true)
    }
}
