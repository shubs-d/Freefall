# Freefall

An open-source alternative to OpenAI's Skydive, bring-your-own-model computer-use agent.

> **Status: Phases 0–5 Complete (CLI + Tauri 2 Desktop App + Native Linux Wayland & X11 + Cross-Checked Win32 Backend + Voice/Whisper + Guide Mode + MCP Server).**

Freefall lets you say or type what you want done and watch your computer do it in real time — moving a visible ghost cursor, drawing desktop annotations, pausing within `< 50 ms` the instant you touch your mouse or keyboard, and sending screen frames **only** to the model endpoint you configured (hosted API key in your OS keychain or 100%-offline local Ollama / LM Studio / llama.cpp / vLLM).

## Highlights

- **Live Voice & Speculative Prefetch (R2, R3):** Hands-free VAD and Push-to-Talk microphone capture (`cpal` 16 kHz) with local offline Whisper (`voxtype` / `whisper.cpp`) or cloud Whisper (`whisper-large-v3-turbo` via Groq). Safe reversible actions (`open_app`, `focus_window`, `scroll`) can start on partial transcripts while you are still speaking, and spoken mid-task corrections (`"no, click the second tab"`) steer the running task without restarting.
- **Native Wayland, X11 & Windows Architecture (R1, R4, R5):**
  - **Linux Wayland (Hyprland / Sway / wlroots / KDE):** `zwlr_screencopy_manager_v1` + `grim`, `zwlr_virtual_pointer_v1` + dedicated `uinput` (`Freefall Virtual Input`), `evdev` physical takeover + Double-Esc, `zwlr_layer_shell_v1` transparent click-through overlay, and AT-SPI2 accessibility.
  - **Linux X11:** `GetImage`, `XTest`, `XInput2` physical takeover + Double-Esc, `XShape` ARGB click-through overlay, plus `--sandbox-xvfb` isolated virtual display mode.
  - **Windows 10/11 (`crates/platform-windows`):** Per-Monitor V2 DPI, `BitBlt` virtual-desktop capture, `0xFF46_5246`-tagged `SendInput` + clipboard restore, `WH_MOUSE_LL`/`WH_KEYBOARD_LL` hooks, `WDA_EXCLUDEFROMCAPTURE` layered overlay, COM `IUIAutomation`, and UIPI elevation handoff (see [WINDOWS_VERIFICATION.md](docs/WINDOWS_VERIFICATION.md)).
- **Annotate, Guide & Learn (R6, R7):** Draw arrows, boxes, circles, and text callouts on the live screen. Pass `--guide` (or toggle **Guide Mode** in the desktop UI) to point and explain instead of clicking or typing. Per-app Markdown notes (`~/.local/share/freefall/notes/<app>.md`) are loaded automatically when an app is frontmost.
- **Defense-in-Depth Safety & Privacy (R10):** First-run plain-language disclosure, unforgeable `PolicyEngine` (`ReadOnly`, `Reversible`, `Sensitive`, `Forbidden`), pre-encode region redaction, untrusted on-screen prompt-injection scanner (`8/8` adversarial fixtures blocked), password/polkit/UAC handoff, hard step/time/spend/rate budgets, single allowlisted `EgressClient` (enforced via `clippy.toml`), and tamper-evident SHA-256 hash-chained JSONL audit logs with one-click delete.
- **Tauri 2 Desktop UI & MCP Server:** Full React 19 + TypeScript control deck (`apps/desktop`) with system tray, live Dev HUD, replay timeline, and `freefall mcp` JSON-RPC 2.0 stdio server so external agents can invoke Freefall safely.

## 5-Minute Quickstart

```bash
# 1. Build the optimized release CLI
cargo build --release -p freefall-cli

# 2. Store your API key in the OS keychain (never stored in config files)
printf '%s' 'YOUR_GEMINI_KEY' | ./target/release/freefall key set gemini
printf '%s' 'YOUR_GROQ_KEY'   | ./target/release/freefall key set groq

# 3. Check platform readiness (Wayland/X11, mic, local Whisper, OCR) & calibrate your model
./target/release/freefall doctor --calibrate --provider gemini

# 4. Control your desktop live with your voice!
#    - Hands-free VAD (uses local Whisper by default, or pass `--stt groq` for ~200ms Groq Whisper):
./target/release/freefall voice --provider gemini
#    - Or Push-to-Talk mode (press Enter to talk, Enter to execute):
./target/release/freefall voice --provider gemini --ptt

# 5. Or run a typed command / Guide Mode overlay directly on your desktop:
./target/release/freefall run "Show me where the browser address bar is" --provider gemini --guide
./target/release/freefall run "Open text editor and draft today's todo list" --provider gemini
```

### Launching the Tauri 2 Desktop App (`apps/desktop`)

```bash
cd apps/desktop
bun install
bun run build
# On Linux + NVIDIA Wayland, set WEBKIT_DISABLE_DMABUF_RENDERER=1 for WebKit2GTK stability:
WEBKIT_DISABLE_DMABUF_RENDERER=1 cargo run --release --manifest-path src-tauri/Cargo.toml
```

### Evals, Demos & MCP Server

```bash
# Run the deterministic benchmark & prompt-injection scorecard
./target/release/freefall eval --provider fake

# Run the live Phase 3 Guide Mode ('Show me how to crop this photo') & App Notes demo
PROVIDER=gemini ./evals/demo_phase3_guide_and_learn.sh

# Watch Freefall drive an X11 app inside a visible Xephyr + picom window
PROVIDER=gemini ./evals/demo_phase1a_watch.sh

# Start Freefall as an MCP server over stdio
./target/release/freefall mcp
```

## Workspace Layout

```text
crates/
  types/             # Typed UUIDv7 IDs, ModelPx/CapturePx geometry, Events, lock-free ActuationGate
  core/              # Priority EventBus, Config, OsKeychain, Secret redaction, Notes, YAML Profiles, Budgets, SHA-256 AuditWriter
  providers/         # EgressClient, SSE decoder, OpenAI/Groq, Anthropic, Gemini, JsonToolFallback, Fake/Fallback
  policy/            # PolicyEngine, Guide Mode gate, ProposedAction/AuthorizedAction, Prompt-Injection Scanner
  capture/           # CaptureBackend, Keyframer, 3s FrameRingBuffer, Filmstrip/RealtimeTransport, Zoom crops, Redaction, Tesseract OCR
  input/             # InputBackend, HumanActuator (per-step ActuationGate checks + smoothstep cursor + clipboard restore)
  overlay/           # OverlayBackend, tiny-skia premultiplied BGRA renderer (ghost cursor, ripples, boxes, arrows, circles, callouts)
  voice/             # cpal 16kHz resampler, hysteresis VAD + PTT, Local/Cloud Whisper STT, R3 Speculation, barge-in TTS
  platform-linux/    # Native Wayland (wlr-screencopy/grim, wlr-virtual-pointer+uinput, evdev, wlr-layer-shell) + X11 + AT-SPI2
  platform-windows/  # Win32 Per-Monitor V2 DPI, BitBlt, tagged SendInput, LL hooks, layered WDA_EXCLUDEFROMCAPTURE, UIA, UIPI
  platform-macos/    # macOS trait skeleton for TCC ScreenCaptureKit / CGEvent / AXUIElement
apps/
  cli/               # `freefall` CLI + shared `freefall_app` runtime (`run`, `voice`, `doctor`, `key`, `notes`, `audit`, `eval`, `mcp`)
  desktop/           # Tauri 2 (Rust + React 19 / TypeScript) system-tray app, command bar, Dev HUD, settings, and timeline viewer
profiles/            # Validated YAML model profiles (Gemini, Groq, OpenAI, Anthropic, Ollama Qwen2.5-VL, local UI-TARS)
evals/               # Deterministic fixtures, prompt-injection benchmark suite, tkinter test apps, and demo scripts
docs/                # Architecture, Threat Model, ADRs 0001-0008, Platform Matrix, Provider Setup, Releasing, Good First Issues
```

## Documentation

- [Architecture](docs/ARCHITECTURE.md) · [Architecture Decision Records](docs/adr/)
- [Platform Support Matrix](docs/PLATFORM_MATRIX.md) · [Windows Verification Checklist](docs/WINDOWS_VERIFICATION.md)
- [Provider & Local Runtime Setup](docs/PROVIDERS.md) · [Writing Model Profiles](docs/WRITING_PROFILES.md)
- [Threat Model](docs/THREAT_MODEL.md) · [Stubs & Measured Timings](docs/STUBS.md)
- [Releasing, Signing & Sandboxing](docs/RELEASING.md) · [Good First Issues](docs/GOOD_FIRST_ISSUES.md)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Code of Conduct](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
