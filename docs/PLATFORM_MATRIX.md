# Platform Support Matrix & OS Gotchas

| Capability | Linux Wayland (Hyprland / Sway / wlroots) | Linux Wayland (KDE / GNOME) | Linux X11 | Windows 10 (2004+) & Windows 11 | macOS (Phase 4 Trait Skeleton) |
|---|---|---|---|---|---|
| **Screen Capture** | `zwlr_screencopy_manager_v1` shm + `grim` PPM fallback | `grim` where supported; X11/Xvfb fallback on stock GNOME | `GetImage` (`x11rb` ZPixmap) | Win32 GDI `BitBlt` across `SM_*VIRTUALSCREEN` | Trait stub (`MacOsCapture` for ScreenCaptureKit) |
| **Synthetic Input** | `zwlr_virtual_pointer_v1` + kernel `uinput` (`Freefall Virtual Input`) + `wl-copy` paste/restore | Kernel `uinput` + `wl-copy` | `XTest` + `xclip` paste/restore | `SendInput` (`MOUSEEVENTF_VIRTUALDESK` + `KEYEVENTF_UNICODE` + `dwExtraInfo = 0xFF46_5246`) + Win32 Clipboard | Trait stub (`MacOsInput` for CGEvent) |
| **Physical Takeover & Double-Esc** | `/dev/input/event*` (`evdev`), filtering out `Freefall Virtual Input` (`< 30 ms`) | `/dev/input/event*` (`evdev`) | `XInput2` raw events filtering `XTEST` (`< 40 ms`) | `WH_MOUSE_LL` + `WH_KEYBOARD_LL` filtering `0xFF46_5246` (`< 10 ms`) | Deferred (TCC Input Monitoring) |
| **Click-Through Overlay** | `zwlr_layer_shell_v1` (`Layer::Overlay` + empty `wl_region` input region) | `zwlr_layer_shell_v1` on KDE Plasma; cleanly disabled on stock GNOME | 32-bit ARGB override-redirect + empty `XShape` input region (requires compositor e.g. `picom`/KWin/Mutter) | `WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_TOPMOST \| WS_EX_NOACTIVATE` + `UpdateLayeredWindow` | Trait stub (`MacOsOverlay`) |
| **Capture Exclusion** | `WaylandOverlay::hide()` zeroes shm + roundtrips before capture | Same | `X11Overlay::hide()` unmaps + flushes before `GetImage` | `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` on build >= 19041 (`SW_HIDE` fallback on older builds) | Deferred |
| **Accessibility & Password Handoff** | AT-SPI2 over D-Bus (`zbus`) | AT-SPI2 over D-Bus (`zbus`) | AT-SPI2 over D-Bus (`zbus`) | COM `IUIAutomation` (`CurrentIsPassword`) + UIPI `TokenElevation` check | Deferred (`AXUIElement`) |
| **Audio & Local STT** | `cpal` (PipeWire/ALSA) + `voxtype` / `whisper-cli` | `cpal` + `whisper-cli` | `cpal` + `whisper-cli` | `cpal` (WASAPI) + `whisper-cli` / cloud Whisper | `cpal` (CoreAudio) |

## Linux Wayland Permissions (`uinput` & `evdev`)

For native Wayland input injection and physical takeover detection without root:
1. Ensure `/dev/uinput` is writable by your session user (modern systemd `uaccess` ACLs grant this automatically on local seats; check with `freefall doctor`).
2. Ensure your user is in the `input` group (`sudo usermod -aG input $USER` then re-login) so `/dev/input/event*` devices are readable for `< 50 ms` physical mouse/keyboard takeover and global Double-Esc.

## Windows Gotchas Handled Explicitly

- **Per-Monitor V2 DPI:** `ensure_per_monitor_v2_dpi()` calls `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` before any window, capture, or `SendInput` call.
- **UIPI & UAC Elevation:** A non-elevated process cannot inject input into an elevated (Administrator) foreground window or observe hooks over it. `is_foreground_window_elevated()` checks `OpenProcessToken` + `TokenElevation` before every action and triggers a clean `PolicyOutcome::HandOff`.
- **NVIDIA + Linux WebKit2GTK:** When launching the Tauri 2 GUI on Wayland + NVIDIA proprietary drivers, set `WEBKIT_DISABLE_DMABUF_RENDERER=1` if WebKit displays a blank surface.
