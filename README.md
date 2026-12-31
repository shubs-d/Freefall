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
- **Native Speed, Live Feel:** Turn-based capture with a short frame buffer and local settle checks, incremental streaming action execution, hybrid **Accessibility (AT-SPI2 / UIA) + Tesseract OCR** grounding, and full-resolution `zoom` crops for tiny text.
- **Voice and corrections:** Hands-free VAD and Push-to-Talk microphone capture (`cpal` 16 kHz) with local offline **Whisper** or ~200 ms **Groq Whisper**. Partial transcripts stage candidate intents. Only final transcripts launch tasks. Spoken corrections (*"no, click the second tab"*) steer the running task mid-flight.
- **Everything Visible, Always Under Your Control:** Transparent 60 fps click-through overlay (ghost cursor, click ripples, boxes, arrows, circles, callouts, live caption) excluded from screen capture. Touch your mouse or keyboard to pause in **`< 50 ms`**, or tap **Double-Esc** / hit **STOP** anytime.
- **Guide Mode & Per-App Memory:** Toggle `--guide` to draw arrows and explain *how* to do something on your real screen without clicking a single button. Learned shortcuts persist as editable per-app Markdown notes (`notes/<app>.md`).

[Edit and verify a picture in Pinta](docs/PHOTO_DEMO.md) with an offline rehearsal or live Gemini run.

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

## Local commands on Omarchy

On Hyprland, exact supported commands run locally before provider setup. Use `--local-only` to reject anything else without sending a screenshot or invoking a model.

```bash
./target/release/freefall run "current workspace" --local-only
./target/release/freefall run "active window" --local-only
./target/release/freefall run "focus firefox" --local-only
./target/release/freefall run "workspace 3" --local-only
```

See [native commands, safety boundaries and live measurements](docs/OMARCHY_BENCHMARK.md). Gemini uses turn-based HTTPS requests with streamed responses. It does not receive continuous video.

## Voice Mode on Omarchy

Choose **Voice Mode** on the desktop command bar and say **Hey Freefall**. The floating panel shows commands and results silently. Try “Open the video called demo”, “Make it vertical”, “Add subtitles”, “Go back” and “Try again”. Use “Play the game” for the built-in Orbit Tap reaction demo. [Follow the setup and recording script](docs/HANDS_FREE.md) for dependencies, supported commands and limitations.

## Local GPU photo cutouts

On Linux with Vulkan, uv, curl and GNU coreutils, run `bash scripts/install-cutout.sh` once. This downloads [U²-Netp](https://github.com/xuebinqin/U-2-Net) weights from the rembg release, checks their hash and converts them to ncnn. The Python environment is private to Freefall. The converter uses no PyTorch runtime.

In the desktop app, click **Select photo**, pick a JPEG or PNG (up to 16 MP), then press **Run**. The result is a transparent PNG next to the original, with `-cutout` added to the name. Existing files are never overwritten.

You can also say “Remove the background from sunset in Pictures” or type `Remove the background from "/home/me/Photos/Beach Trip.jpg"`. A name alone searches the top level of Pictures, Downloads, Desktop, Documents and the Freefall workflows folder. If multiple images match, specify the folder or select the exact file. The generic phrase “my photo” still uses the single image in the workflows folder.

Use **Ctrl +** and **Ctrl −** to zoom the app, and **Ctrl 0** to reset. Activity times show when each event happened.

For an explicit output name you can also enter

```text
/workflow --local Remove the background from coffee.jpg and save as cutout.png.
```

Use `--local` to prevent provider fallback even on unrecognized wording. The Vulkan worker runs once per image with a 320×320 input, one CPU inference thread, a single-job lock and a 15-second timeout. It releases GPU resources on exit. Utilization may spike briefly. The mask is resized to the original dimensions. Inspect thin edges, hair and low-contrast areas. Use “solid background” for the ImageMagick workflow instead.

## Natural-language workflows on Omarchy

Select **Workflow** in the Linux command bar with Guide Mode off. Freefall matches complete commands locally before loading a model. Live Activity shows the route, current action, elapsed time and final result. These examples use the CLI's `--local-only` option to reject unmatched commands without calling a provider.

```bash
./target/release/freefall run '/workflow Open https://example.org in my browser.' --local-only
./target/release/freefall run '/workflow Save a note called launch.txt that says "Ready for Friday."' --local-only
./target/release/freefall run '/workflow Show me launch.txt in a text viewer and then take me back to my browser.' --local-only
./target/release/freefall run '/workflow Rename launch.txt to brief.txt and put it in the Planning folder.' --local-only
./target/release/freefall run '/workflow Center crop sky.png to 480 by 320 and export as banner.png.' --local-only
./target/release/freefall run '/workflow Remove the solid background from logo.png and save as cutout.png.' --local-only
```

The router also understands commands like `Write "Hello" to "Friday note.txt"`, `Move draft.txt into Planning and rename it to brief.txt` and `Center-crop sky.png to 480×320 and save as banner.png`. Quote filenames containing spaces. Use explicit center cropping when the aspect ratio changes.

With a live provider selected, unmatched wording sends the goal and tool descriptions to the model. Two verified repetitions of an identical preview or photo plan promote it to a local recipe. Reuse still requires an exact goal match and passes through the normal validation, policy and takeover checks. See [Phase 2](docs/PHASE_2.md) for storage, app adapters and optional Ollama planning. The CLI's local-only mode accepts only explicit rules. Use `/workflow --model …` to explicitly request model planning. Both routes log the command locally and apply the same validation and safety checks. Neither sends screenshots or reads file contents into the prompt. Opening a URL still makes a browser request.

Place input files in `$XDG_DATA_HOME/freefall/workflows` (normally `~/.local/share/freefall/workflows`). Use simple filenames and name outputs explicitly. Outputs cannot replace existing files. Organization moves one file into one subfolder while preserving its extension. Photo processing supports PNG and JPEG. Solid background removal requires ImageMagick 7 (`magick`) and a solid background connected to the top-left corner. It checks for matching opaque corners and exports a transparent PNG. This flood fill can erase similarly colored foregrounds or leave enclosed areas intact. Browser requests open Chromium. Preview requests open a text file in Zenity and return to the browser. When several browsers are open, focus the intended one immediately before opening Freefall. When using the CLI, the browser must have focus when the preview starts. [See the live checks and limitations](docs/OMARCHY_BENCHMARK.md#natural-language-workflows).

## 🎙️ Talk to Your Desktop

To constrain spoken commands to workflows, type `/workflow` or `/workflow --model` in the command bar before clicking Voice Mode. The selected mode and model apply until listening stops.

For English Voice Mode on Linux, Freefall can keep a quantized Whisper small.en model loaded while listening. To install this optional backend, use a private environment and verify the weights before moving them into place.

```bash
data="${XDG_DATA_HOME:-$HOME/.local/share}/freefall"
mkdir -p "$data/models"
uv venv --python 3.12 "$data/speech-env"
uv pip install --python "$data/speech-env/bin/python" pywhispercpp==1.5.3
weights="$data/models/ggml-small.en-q5_1.bin"
curl -fL https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin -o "$weights.part" &&
  echo "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30  $weights.part" | sha256sum -c - &&
  mv "$weights.part" "$weights"
```

On NVIDIA Linux systems with the CUDA toolkit and CMake, run `bash scripts/install-speech-cuda.sh` once after installing the environment above. Restart Voice Mode to load the CUDA module. See [GPU setup and verification](docs/PHASE_2.md#cuda-speech-recognition).

The worker starts with the voice listener when language is `en` and no explicit `voice.whisper_model_path` is configured. Audio travels over local pipes. The worker falls back to an installed local CLI on error. Without this worker, automatic mode can use Groq if configured. Use `--stt local` to require local transcription. A cloud task provider can still receive the transcript.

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
| **Credentials & Redaction** | Best-effort handoff for detected credential fields and protected contexts. Accessibility can be missing or incomplete. Configured [`redact_rects`](crates/capture/src/redact.rs) are scrubbed **before** JPEG encoding. |
| **Tamper-Evident Audit Log** | Append-only local JSONL chained with `SHA-256(prev_hash \|\| event)`. Screenshots are **never** stored by default. One-click wipe via UI or `freefall audit delete --all`. |

---

## 📊 Measured Performance

Earlier independent component measurements on an Arch Linux (Hyprland / Wayland) laptop with `--release` builds (see [docs/STUBS.md](docs/STUBS.md) for full details and honest Windows/macOS verification boundaries):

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
