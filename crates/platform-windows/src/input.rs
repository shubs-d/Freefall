//! Win32 synthetic input via `SendInput` tagged with `SYNTHETIC_EXTRA_INFO` (`0xFF46_5246`),
//! plus clipboard paste-and-restore for long or Unicode strings.

use crate::capture::virtual_screen_bounds;
use crate::dpi_uipi::SYNTHETIC_EXTRA_INFO;
use freefall_input::{InputBackend, InputError};
use freefall_policy::MouseButton;
use std::mem::size_of;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10,
    VK_F11, VK_F12, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

const CF_UNICODETEXT_ID: u32 = 13;
const WHEEL_DELTA_UNIT: i32 = 120;

#[derive(Debug, Default)]
pub struct WinInput;

impl WinInput {
    pub fn connect() -> Result<Self, InputError> {
        Ok(Self)
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<(), InputError> {
        // SAFETY: `inputs` is a valid contiguous slice of `INPUT` structs with exact `cbSize`.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err(InputError::Backend(format!(
                "SendInput dispatched {sent}/{} events (foreground window may be elevated / UIPI)",
                inputs.len()
            )));
        }
        Ok(())
    }

    fn make_mouse(dx: i32, dy: i32, mouse_data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: mouse_data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: SYNTHETIC_EXTRA_INFO,
                },
            },
        }
    }

    fn make_vk(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
        let flags = if key_up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: SYNTHETIC_EXTRA_INFO,
                },
            },
        }
    }

    fn make_unicode_unit(unit: u16, key_up: bool) -> INPUT {
        let flags = if key_up {
            KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
        } else {
            KEYEVENTF_UNICODE
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: unit,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: SYNTHETIC_EXTRA_INFO,
                },
            },
        }
    }
}

impl InputBackend for WinInput {
    fn pointer_position(&self) -> Result<(i32, i32), InputError> {
        let (vx, vy, _, _) = virtual_screen_bounds();
        let mut pt = POINT::default();
        // SAFETY: `pt` is a valid stack `POINT`.
        unsafe {
            GetCursorPos(&raw mut pt)
                .map_err(|e| InputError::Backend(format!("GetCursorPos: {e}")))?;
        }
        // Return capture-relative coordinates (0..virtual_w, 0..virtual_h).
        Ok((pt.x - vx, pt.y - vy))
    }

    fn move_pointer(&mut self, x: i32, y: i32) -> Result<(), InputError> {
        let (_, _, vw, vh) = virtual_screen_bounds();
        let cx = x.clamp(0, vw.saturating_sub(1) as i32);
        let cy = y.clamp(0, vh.saturating_sub(1) as i32);
        // Normalized 0..65535 across the virtual desktop.
        let nx = ((i64::from(cx) * 65535) / i64::from((vw - 1).max(1))) as i32;
        let ny = ((i64::from(cy) * 65535) / i64::from((vh - 1).max(1))) as i32;
        let ev = Self::make_mouse(
            nx,
            ny,
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        );
        Self::send_inputs(&[ev])
    }

    fn mouse_button(&mut self, button: MouseButton, pressed: bool) -> Result<(), InputError> {
        let flag = match (button, pressed) {
            (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
            (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
            (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
            (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
            (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
            (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
        };
        Self::send_inputs(&[Self::make_mouse(0, 0, 0, flag)])
    }

    fn scroll(&mut self, delta_x: i32, delta_y: i32) -> Result<(), InputError> {
        let mut batch = Vec::new();
        if delta_y != 0 {
            let amount = (delta_y * WHEEL_DELTA_UNIT) as u32;
            batch.push(Self::make_mouse(0, 0, amount, MOUSEEVENTF_WHEEL));
        }
        if delta_x != 0 {
            let amount = (delta_x * WHEEL_DELTA_UNIT) as u32;
            batch.push(Self::make_mouse(0, 0, amount, MOUSEEVENTF_HWHEEL));
        }
        if !batch.is_empty() {
            Self::send_inputs(&batch)?;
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
        let mut vks = Vec::with_capacity(parts.len() + 1);
        for part in parts {
            let (vk, needs_shift) = named_key_to_vk(part)
                .ok_or_else(|| InputError::Backend(format!("unknown Win32 key '{part}'")))?;
            if needs_shift && !vks.contains(&VK_SHIFT) {
                vks.push(VK_SHIFT);
            }
            vks.push(vk);
        }
        let mut events = Vec::with_capacity(vks.len() * 2);
        for &vk in &vks {
            events.push(Self::make_vk(vk, false));
        }
        for &vk in vks.iter().rev() {
            events.push(Self::make_vk(vk, true));
        }
        Self::send_inputs(&events)
    }

    fn type_text_char(&mut self, ch: char) -> Result<(), InputError> {
        match ch {
            '\n' | '\r' => return self.key_combo("Return"),
            '\t' => return self.key_combo("Tab"),
            _ => {}
        }
        let mut utf16 = [0u16; 2];
        let units = ch.encode_utf16(&mut utf16);
        let mut events = Vec::with_capacity(units.len() * 2);
        for &u in units.iter() {
            events.push(Self::make_unicode_unit(u, false));
            events.push(Self::make_unicode_unit(u, true));
        }
        Self::send_inputs(&events)
    }

    fn paste_text_preserving_clipboard(
        &mut self,
        text: &str,
        in_terminal: bool,
    ) -> Result<bool, InputError> {
        let saved = read_clipboard_utf16();
        if !write_clipboard_utf16(text) {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
        self.key_combo(if in_terminal {
            "Ctrl+Shift+V"
        } else {
            "Ctrl+V"
        })?;
        std::thread::sleep(std::time::Duration::from_millis(30));
        if let Some(old) = saved {
            let _ = write_clipboard_utf16(&old);
        }
        Ok(true)
    }
}

fn read_clipboard_utf16() -> Option<String> {
    // SAFETY: Clipboard is opened, locked, copied up to NUL terminator, unlocked, and closed.
    unsafe {
        OpenClipboard(None).ok()?;
        let res = (|| -> Option<String> {
            let handle = GetClipboardData(CF_UNICODETEXT_ID).ok()?;
            if handle.is_invalid() {
                return None;
            }
            let hmem = HGLOBAL(handle.0);
            let ptr = GlobalLock(hmem).cast::<u16>();
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 65_536 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = core::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hmem);
            Some(s)
        })();
        let _ = CloseClipboard();
        res
    }
}

fn write_clipboard_utf16(text: &str) -> bool {
    let mut utf16: Vec<u16> = text.encode_utf16().collect();
    utf16.push(0);
    let bytes = utf16.len() * 2;

    // SAFETY: Allocates movable global memory as required by `SetClipboardData(CF_UNICODETEXT)`.
    // On `SetClipboardData` success, the OS owns `hmem`.
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = (|| -> bool {
            if EmptyClipboard().is_err() {
                return false;
            }
            let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) else {
                return false;
            };
            let dst = GlobalLock(hmem).cast::<u16>();
            if dst.is_null() {
                return false;
            }
            core::ptr::copy_nonoverlapping(utf16.as_ptr(), dst, utf16.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(CF_UNICODETEXT_ID, Some(HANDLE(hmem.0))).is_ok()
        })();
        let _ = CloseClipboard();
        ok
    }
}

fn named_key_to_vk(name: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let lower = name.trim().to_ascii_lowercase();
    Some(match lower.as_str() {
        "return" | "enter" => (VK_RETURN, false),
        "tab" => (VK_TAB, false),
        "escape" | "esc" => (VK_ESCAPE, false),
        "backspace" => (VK_BACK, false),
        "delete" | "del" => (VK_DELETE, false),
        "space" => (VK_SPACE, false),
        "up" => (VK_UP, false),
        "down" => (VK_DOWN, false),
        "left" => (VK_LEFT, false),
        "right" => (VK_RIGHT, false),
        "home" => (VK_HOME, false),
        "end" => (VK_END, false),
        "page_up" | "pageup" => (VK_PRIOR, false),
        "page_down" | "pagedown" => (VK_NEXT, false),
        "ctrl" | "control" | "control_l" => (VK_CONTROL, false),
        "alt" | "alt_l" => (VK_MENU, false),
        "shift" | "shift_l" => (VK_SHIFT, false),
        "super" | "super_l" | "win" | "meta" => (VK_LWIN, false),
        "f1" => (VK_F1, false),
        "f2" => (VK_F2, false),
        "f3" => (VK_F3, false),
        "f4" => (VK_F4, false),
        "f5" => (VK_F5, false),
        "f6" => (VK_F6, false),
        "f7" => (VK_F7, false),
        "f8" => (VK_F8, false),
        "f9" => (VK_F9, false),
        "f10" => (VK_F10, false),
        "f11" => (VK_F11, false),
        "f12" => (VK_F12, false),
        _ => {
            let mut chars = name.trim().chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            match c {
                'a'..='z' => (VIRTUAL_KEY(u16::from(c.to_ascii_uppercase() as u8)), false),
                'A'..='Z' => (VIRTUAL_KEY(u16::from(c as u8)), true),
                '0'..='9' => (VIRTUAL_KEY(u16::from(c as u8)), false),
                _ => return None,
            }
        }
    })
}
