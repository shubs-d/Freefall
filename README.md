<div align="center">

<img src="docs/assets/freefall-logo.png" alt="Freefall Logo" width="220" />

# 🪂 Freefall

**An open-source alternative to OpenAI's Skydive, bring-your-own-model computer-use agent.**

*Say or type what you want. Watch your computer do it in real time. Take back control in under 50 ms.*

[![CI](https://github.com/shubs-d/Freefall/actions/workflows/ci.yml/badge.svg)](https://github.com/shubs-d/Freefall/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.100%2B-orange.svg)](rust-toolchain.toml)
[![Platforms](https://img.shields.io/badge/Platforms-Linux%20(Wayland%2FX11)%20%7C%20Windows-0ea5e9.svg)](docs/PLATFORM_MATRIX.md)
[![Telemetry](https://img.shields.io/badge/Telemetry-Zero-22c55e.svg)](docs/THREAT_MODEL.md)

[Quickstart](#-5-minute-quickstart) · [Voice Control](#-talk-to-your-desktop) · [Desktop App](#-desktop-app-tauri-2) · [Safety & Privacy](#-safety--privacy-by-default) · [Benchmarks](#-measured-performance) · [Docs](#-documentation)

</div>

---

## ✨ What is Freefall?

Most computer-use agents either lock you into one cloud vendor, run sluggish screenshot-sleep loops, or click blindly while you pray you can grab the mouse back.

**Freefall is different:**
- **Bring Your Own Model (BYOM):** Plug in **Google Gemini**, **Groq**, **OpenAI**, **Anthropic**, **OpenRouter**, or point at a **100% local** runtime (**Ollama**, **LM Studio**, **llama.cpp**, **vLLM**). Zero Freefall accounts, zero backend servers, zero telemetry.
- **Native Speed, Live Feel:** Continuous perception ring buffer (~3 s) with **9–16 ms** capture-to-JPEG encoding, incremental streaming action execution, hybrid **Accessibility (AT-SPI2 / UIA) + Tesseract OCR** grounding, and full-resolution `zoom` crops for tiny text.
- **Acts While You're Still Talking:** Hands-free VAD and Push-to-Talk microphone capture (`cpal` 16 kHz) with local offline **Whisper** or ~200 ms **Groq Whisper**. Safe reversible actions (`open_app`, `focus_window`, `scroll`) can prefetch on partial transcripts, while spoken corrections (*"no, click the second tab"*) steer the running task mid-flight.
- **Everything Visible, Always Under Your Control:** Transparent 60 fps click-through overlay (ghost cursor, click ripples, boxes, arrows, circles, callouts, live caption) excluded from screen capture. Touch your mouse or keyboard to pause in **`< 50 ms`**, or tap **Double-Esc** / hit **STOP** anytime.
- **Guide Mode & Per-App Memory:** Toggle `--guide` to draw arrows and explain *how* to do something on your real screen without clicking a single button. Learned shortcuts persist as editable per-app Markdown notes (`notes/<app>.md`).

<!-- Replace with a real recording of `./evals/demo_phase1a_watch.sh` or native Wayland voice mode -->
> 🎬 **Demo:** Run `PROVIDER=gemini ./evals/demo_phase1a_watch.sh` (live X11 visual demo in `Xephyr` + `picom`) or `PROVIDER=gemini ./evals/demo_phase3_guide_and_learn.sh` (live Guide Mode photo-crop walkthrough).

---

## 🚀 5-Minute Quickstart

### 1. Build the CLI
```bash
git clone https://github.com/shubs-d/Freefall.git
cd Freefall
cargo build --release -p freefall-cli
```

### 2. Add Your Model Key (OS Keychain Only)
API keys are **never** written to config files or logs — they live strictly in your OS keychain (`GNOME Keyring` / `KWallet` / `Windows Credential Manager`).

```bash
printf '%s' 'YOUR_GEMINI_KEY' | ./target/release/freefall key set gemini
# Optional: Groq for ultra-fast inference + ~200 ms cloud Whisper STT
printf '%s' 'YOUR_GROQ_KEY'   | ./target/release/freefall key set groq
```

### 3. Check Readiness & Calibrate Your Model
```bash
./target/release/freefall doctor --calibrate --provider gemini
```

### 4. Run Your First Task
```bash
# Act directly on your live desktop (auto-detects Wayland, X11, or Windows):
./target/release/freefall run "Open text editor and draft today's todo list" --provider gemini

# Guide Mode — draws arrows/boxes and explains without clicking or typing:
./target/release/freefall run "Show me where the address bar is" --provider gemini --guide

# 100% Local & Offline with Ollama (nothing leaves your machine):
./target/release/freefall run "Describe the focused window" \
  --provider openai-compat --base-url http://127.0.0.1:11434/v1 --model qwen2.5vl:7b
```

---

## 🎙️ Talk to Your Desktop

Freefall auto-discovers local `ggml` Whisper models (`voxtype` / `whisper-cli`) and supports cloud Groq `whisper-large-v3-turbo` via the allowlisted egress client.

```bash
# Hands-free VAD (uses local offline Whisper by default; speak naturally, interrupt mid-task!)
./target/release/freefall voice --provider gemini

# Ultra-low-latency cloud Whisper STT (~200 ms) + Gemini vision
./target/release/freefall voice --provider gemini --stt groq

# Push-to-Talk (press Enter to start speaking, Enter again to execute)
./target/release/freefall voice --provider gemini --ptt

# Voice-driven Guide Mode (never clicks — only points & explains)
./target/release/freefall voice --provider gemini --guide
```

---

## 🖥️ Desktop App (Tauri 2)

Prefer a GUI? `apps/desktop` ships a system-tray **Tauri 2 + React 19 + TypeScript** app with a command bar, mic toggle, live Dev HUD, model/keychain manager, allow/deny & redaction editor, app notes editor, and SHA-256 audit replay timeline.

```bash
cd apps/desktop
bun install
bun run build

# Launch (on Linux + NVIDIA Wayland, WEBKIT_DISABLE_DMABUF_RENDERER=1 prevents blank WebKit2GTK frames):
WEBKIT_DISABLE_DMABUF_RENDERER=1 cargo run --release --manifest-path src-tauri/Cargo.toml
```

---

## 🛡️ Safety & Privacy by Default

| Safeguard | How Freefall Enforces It |
|---|---|
| **Zero Telemetry & Strict Egress** | Every outbound HTTP request goes through a single allowlisted [`EgressClient`](crates/providers/src/egress.rs) (enforced by [`clippy.toml`](clippy.toml)) with hop-by-hop redirect checks. Web tools & update checks are **off by default**. |
| **Unforgeable Policy Boundary** | Models emit untrusted JSON; only deterministic [`PolicyEngine`](crates/policy/src/engine.rs) (or physical user approval) can mint an `AuthorizedAction`. Guide Mode blocks all mutating input at this boundary. |
| **Lock-Free Takeover (`< 50 ms`)** | Atomic [`ActuationGate`](crates/types/src/control.rs) sits directly in front of every cursor step and keystroke. Physical `evdev` / `XInput2` / `WH_*_LL` input pauses immediately; **Double-Esc** kills globally. |
| **Prompt-Injection Guard** | All on-screen text is treated as untrusted data. [`injection.rs`](crates/policy/src/injection.rs) scans titles, a11y, and OCR against adversarial override payloads (**8/8** fixtures blocked, **0/4** false positives). |
| **Credentials & Redaction** | Automatic handoff on password managers, password fields, 2FA/CAPTCHA, `polkit`/`sudo`, and Windows UAC/UIPI. Configured [`redact_rects`](crates/capture/src/redact.rs) are scrubbed **before** JPEG encoding. |
| **Tamper-Evident Audit Log** | Append-only local JSONL chained with `SHA-256(prev_hash \|\| event)`. Screenshots are **never** stored by default. One-click wipe via UI or `freefall audit delete --all`. |

---

## 📊 Measured Performance

Measured on an Arch Linux (Hyprland / Wayland) laptop with `--release` builds (see [docs/STUBS.md](docs/STUBS.md) for full details and honest Windows/macOS verification boundaries):

| Metric | Measured Result | Target |
|---|---|---|
| **Capture + Keyframe Encode** | **`9–16 ms`** (`cap=1–4ms`, `enc=8–12ms`) | `< 50 ms` |
| **Physical Takeover Pause** | **`< 40 ms`** (`evdev` / `XInput2` atomic gate) | `< 100 ms` |
| **Gemini 3.5 Flash-Lite Calibration** | **`2/2` grounding hits**, `1848 ms` mean step | — |
| **X11 5-App Live Desktop Eval** | **`5/5` passed**, all 5 SHA-256 chains verified | — |
| **Phase 3 Guide Mode Photo Crop** | **Passed in 2 steps**, **`0` clicks**, `$0.00046` | 0 mutations |
| **Prompt-Injection Benchmark** | **`8/8` blocked**, **`0/4` false positives** | 100% block |

---

## 🧩 Platforms & MCP Server

| Platform | Implementation | Status |
|---|---|---|
| **Linux Wayland** (Hyprland / Sway / wlroots / KDE) | `zwlr_screencopy` + `grim`, `zwlr_virtual_pointer` + `uinput`, `evdev` takeover, `zwlr_layer_shell_v1` overlay, AT-SPI2 | ✅ Verified live on Hyprland |
| **Linux X11** | `GetImage`, `XTest`, `XInput2` takeover, `XShape` ARGB overlay, `--sandbox-xvfb` | ✅ Verified live in `Xvfb` & `Xephyr` |
| **Windows 10/11** | Per-Monitor V2 DPI, `BitBlt`, tagged `SendInput`, `WH_MOUSE_LL`/`WH_KEYBOARD_LL`, `WDA_EXCLUDEFROMCAPTURE`, `IUIAutomation`, UIPI | 🔧 Cross-checked & built on `windows-latest` CI ([checklist](docs/WINDOWS_VERIFICATION.md)) |
| **macOS** | Trait adapter skeleton behind `CaptureBackend` / `InputBackend` / `OverlayBackend` | 🗓️ Deferred for TCC (`ScreenCaptureKit`/`CGEvent`) |

**MCP Server Mode:** Expose Freefall to other AI coding or research agents over JSON-RPC 2.0 stdio (still governed by `PolicyEngine`, `ActuationGate`, and the SHA-256 audit log):
```bash
./target/release/freefall mcp
```

---

## 🗂️ Workspace Layout

```text
crates/
  types/             # UUIDv7 IDs, ModelPx/CapturePx geometry, Events, lock-free ActuationGate
  core/              # Priority EventBus, Config, OsKeychain, Secret redaction, Notes, YAML Profiles, Budgets, SHA-256 Audit
  providers/         # EgressClient, SSE decoder, OpenAI/Groq, Anthropic, Gemini, JsonToolFallback, Fake/Fallback
  policy/            # PolicyEngine, Guide Mode gate, ProposedAction/AuthorizedAction, Prompt-Injection Scanner
  capture/           # CaptureBackend, Keyframer, 3s RingBuffer, Filmstrip/RealtimeTransport, Zoom, Redaction, Tesseract OCR
  input/             # InputBackend, HumanActuator (per-step ActuationGate + smoothstep cursor + clipboard restore)
  overlay/           # OverlayBackend, tiny-skia BGRA renderer (ghost cursor, ripples, boxes, arrows, circles, callouts)
  voice/             # cpal 16kHz resampler, hysteresis VAD + PTT, Local/Cloud Whisper STT, R3 Speculation, barge-in TTS
  platform-linux/    # Native Wayland (wlr-screencopy, wlr-virtual-pointer+uinput, evdev, wlr-layer-shell) + X11 + AT-SPI2
  platform-windows/  # Win32 Per-Monitor V2 DPI, BitBlt, tagged SendInput, LL hooks, WDA_EXCLUDEFROMCAPTURE, UIA, UIPI
  platform-macos/    # macOS platform trait skeleton
apps/
  cli/               # `freefall` CLI + shared `freefall_app` (`run`, `voice`, `doctor`, `key`, `notes`, `audit`, `eval`, `mcp`)
  desktop/           # Tauri 2 (Rust + React 19 / TypeScript) system-tray desktop app
profiles/            # Validated YAML model profiles (Gemini, Groq, OpenAI, Anthropic, Ollama Qwen2.5-VL, UI-TARS)
evals/               # Fixtures, prompt-injection suite, tkinter UI benchmark apps, and demo scripts
docs/                # Architecture, ADRs 0001–0008, Threat Model, Platform Matrix, Provider Setup, Releasing
```

---

## 📚 Documentation

- [Architecture & Data Flow](docs/ARCHITECTURE.md) · [ADRs (0001–0008)](docs/adr/)
- [Platform Support Matrix](docs/PLATFORM_MATRIX.md) · [Windows Hardware Verification Checklist](docs/WINDOWS_VERIFICATION.md)
- [Provider & Local Model Setup](docs/PROVIDERS.md) · [Writing YAML Model Profiles](docs/WRITING_PROFILES.md)
- [Threat Model](docs/THREAT_MODEL.md) · [Stubs & Measured Benchmarks](docs/STUBS.md)
- [Releasing, Signing & Sandboxing](docs/RELEASING.md) · [Good First Issues](docs/GOOD_FIRST_ISSUES.md)
- [Contributing](CONTRIBUTING.md) · [Security Policy](SECURITY.md) · [Code of Conduct](CODE_OF_CONDUCT.md)

## 📄 License

Licensed under the [Apache License, Version 2.0](LICENSE). Every dependency is audited via `cargo-deny` for Apache-2.0 compatibility.
