# Windows Physical Hardware Verification Checklist

Per Section 10 ("Never claim something works unless you ran it"), `crates/platform-windows` is cross-checked locally against `x86_64-pc-windows-msvc` and compiled/tested on GitHub Actions `windows-latest`, **not** interactively exercised on a physical multi-monitor Windows desktop during Linux development.

Run this 5-minute checklist on a Windows 10 (build 19041+) or Windows 11 machine to verify OS-level behavior:

1. **Readiness & Credential Manager:**
   ```powershell
   cargo run -p freefall-cli -- doctor
   "YOUR_GEMINI_KEY" | cargo run -p freefall-cli -- key set gemini
   cargo run -p freefall-cli -- key status gemini
   ```
2. **Per-Monitor V2 Mixed-DPI Multi-Monitor Alignment:**
   - Set Monitor 1 to `150%` scaling and Monitor 2 to `100%` scaling.
   - Run `cargo run -p freefall-cli -- run "Open Notepad, type Hello Windows, and do not save" --provider gemini`.
   - Confirm the cyan ghost cursor and `SendInput` land on the exact target field on both monitors.
3. **Capture Exclusion (`WDA_EXCLUDEFROMCAPTURE`):**
   - Run Guide mode (`--guide "Show me where the File menu is in Notepad"`).
   - Confirm the orange arrow and top status banner are visible on screen while clicks pass straight through the overlay, and confirm multi-turn steps never re-detect Freefall's own arrow.
4. **Physical Takeover (`< 100 ms`) & Double-Esc Kill Switch:**
   - Start a multi-step task and wiggle the physical mouse: verify the banner immediately switches to `YOU HAVE CONTROL` (`WH_MOUSE_LL` filters synthetic `0xFF46_5246` packets while pausing on real input).
   - Start another task and tap `Esc` twice within 500 ms: verify immediate `Stopped(DoubleEsc)`.
5. **UIPI Elevated Window Handoff:**
   - Focus an Administrator PowerShell window and run a task: verify `is_foreground_window_elevated()` triggers `[handoff] foreground window is elevated (Administrator / UIPI boundary)` instead of failing silently.
