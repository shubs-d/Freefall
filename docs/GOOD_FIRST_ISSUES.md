# Good First Issues & Community Extension Ideas

Welcome contributors! See [CONTRIBUTING.md](../CONTRIBUTING.md) and [WRITING_PROFILES.md](WRITING_PROFILES.md) before opening a PR. Every dependency must pass `cargo deny check` (Apache-2.0 compatible; no GPL/LGPL/AGPL).

## Starter Issues

1. **Add Starter Model Profiles (`profiles/*.yaml`):**
   - Add calibrated profiles for `Qwen2.5-VL-32B`, `Llama-4-Scout`, or `Gemma-3-27B` with measured `freefall doctor --calibrate` hit rates and quirks.
2. **Portal `xdg-desktop-portal` ScreenCast + `libei` Backend for Stock GNOME Wayland:**
   - `crates/platform-linux/src/wayland/` currently uses `zwlr_screencopy_manager_v1` / `grim`, `zwlr_virtual_pointer_v1` + `uinput`, and `zwlr_layer_shell_v1` (native on Hyprland, Sway, wlroots, and KDE Plasma). Adding an `ashpd` ScreenCast + RemoteDesktop restore-token backend will bring zero-`uinput` Wayland support to stock GNOME Shell.
3. **macOS TCC Implementation (`crates/platform-macos`):**
   - Implement `MacOsCapture` (`ScreenCaptureKit`), `MacOsInput` (`CGEvent` with custom `kCGEventSourceUserData` tag), `AXUIElement` accessibility grounder, and `NSWindow` click-through overlay (`ignoresMouseEvents = true`, `sharingType = .none`).
4. **In-Process Silero ONNX VAD Option (`crates/voice/src/vad.rs`):**
   - Add an optional `ort` (ONNX Runtime, Apache-2.0/MIT) Silero VAD backend behind a Cargo feature alongside the default zero-dependency hysteresis RMS VAD.
5. **Two-Tier Planner / Fast-Executor Escalation:**
   - Wire automatic mid-session model escalation (e.g., `gemini-3.5-flash-lite` for routine steps escalating to a frontier reasoning model when `stall_ring` detects 2 consecutive no-op turns).
6. **OSWorld Subset Eval Adapter (`apps/cli/src/eval_cmd.rs`):**
   - Add a JSON task loader translating a 20-task OSWorld desktop subset into `freefall eval` Docker/Xvfb runs.
