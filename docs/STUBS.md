# Stubs, Unverified Items & Measured Timings (Phases 0–5)

Per Section 10 ("Never claim something works unless you ran it"), every platform behavior that could not be exercised on physical hardware during development on this Arch Linux (Hyprland / Wayland) host is listed explicitly below alongside its verification path.

## Remaining Stubs & Unverified OS-Level Behaviors

| Component | Current Implementation Status | What Was Verified | What Remains Unverified Locally & How to Verify |
|---|---|---|---|
| **Windows Backend (`crates/platform-windows`)** | **Implemented** (Per-Monitor V2 DPI, `BitBlt` virtual-desktop capture, `0xFF46_5246`-tagged `SendInput` + Unicode clipboard paste/restore, `WH_MOUSE_LL`/`WH_KEYBOARD_LL` takeover + Double-Esc, `WDA_EXCLUDEFROMCAPTURE` layered click-through overlay, COM `IUIAutomation` snapshot & password-field detector, UIPI `TokenElevation` check) | `cargo clippy -p freefall-platform-windows --target x86_64-pc-windows-msvc -- -D warnings` passes locally; full workspace builds and passes unit tests on GitHub Actions `windows-latest` | **Unverified on interactive multi-monitor Windows desktop**: run the 5-step checklist in [WINDOWS_VERIFICATION.md](WINDOWS_VERIFICATION.md) |
| **macOS Backend (`crates/platform-macos`)** | **Trait adapter skeleton** (`MacOsCapture`, `MacOsInput`, `MacOsOverlay` behind `CaptureBackend` / `InputBackend` / `OverlayBackend` returning explicit errors) | Compiles and passes `clippy -- -D warnings` & unit tests | Requires macOS host + signed binary with TCC (`ScreenCaptureKit`, `CGEvent`, `AXUIElement`) |
| **Stock GNOME Wayland (without `zwlr_layer_shell_v1` / `zwlr_screencopy_manager_v1`)** | `WaylandOverlay` degrades cleanly to inactive when `zwlr_layer_shell_v1` is absent; `WaylandCapture` falls back to `grim`; `--sandbox-xvfb` runs isolated X11 anywhere | Verified native `zwlr_screencopy_manager_v1` + `zwlr_virtual_pointer_v1` + `uinput` + `evdev` takeover + `zwlr_layer_shell_v1` overlay on **Hyprland 0.57.2 (Wayland)** | Native `xdg-desktop-portal` PipeWire + `libei` path for stock GNOME Shell is listed in [GOOD_FIRST_ISSUES.md](GOOD_FIRST_ISSUES.md) |
| **Interactive Human Voice Utterance** | `cpal` mic stream (`48000 Hz, 2 ch` PipeWire/ALSA), 16 kHz resampler, hysteresis VAD + PTT, `LocalWhisperStt` (`voxtype` `ggml-base.en.bin` / `whisper-cli`), `CloudWhisperStt` (Groq `whisper-large-v3-turbo` over `EgressClient`), R3 speculation, and `TtsNarrator` implemented and unit-tested | Mic probe, WAV codec, VAD state machine, local `voxtype` `base.en` invocation (`1.20s`), multipart `CloudWhisperStt`, and R3 partial-transcript speculation verified via automated tests | Run `./target/release/freefall voice --provider gemini` (or `--stt groq`) and speak directly into your microphone |

## Measured Performance & Eval Benchmarks (Release Build on Host)

- **Capture + Keyframe Encode (`1920x1080` / `1024x680` -> JPEG + 64-bit `dHash` + 8×8 tile luma):**
  - Release build: **`cap = 1–4 ms`**, **`enc = 8–12 ms`**, **combined `cap+enc = 9–16 ms`** (Section 5 target: **`< 50 ms`** — achieved).
  - Synthetic 1280×720 eval harness (`freefall eval --provider fake`): **`28–32 ms` median `cap+enc`**.
- **Physical Takeover Pause Latency:**
  - Wayland `evdev` (`27` physical `/dev/input/event*` devices monitored at 12 ms poll interval, filtering `"Freefall Virtual Input"`): **`< 40 ms`** (verified live on Hyprland: `[paused] You have control (physical input detected)`).
  - X11 `XInput2` (`RAW_MOTION` / `RAW_BUTTON_PRESS` / `RAW_KEY_PRESS` filtering `XTEST`): **`< 40 ms`**.
- **Model Calibration & Live Task Suites:**
  - `freefall doctor --calibrate --provider gemini` (`gemini-3.5-flash-lite`): **`2/2` grounding hits, `1848 ms` mean step round-trip** (`Balanced` preset recommended).
  - Live X11 5-App Desktop Suite (`PROVIDER=gemini bash evals/run_phase1a_x11.sh`): **`5/5` tasks passed** (`Notes`, `Form`, `Email Draft`, `Search 3rd Result`, `Rename File`), all 5 SHA-256 audit hash chains verified.
  - Live Phase 3 Guide Mode Photo Crop (`PROVIDER=gemini bash evals/demo_phase3_guide_and_learn.sh`): **Passed in 2 steps** (`ReadScreen` OCR -> `Annotate box: Crop Tool` + `Say` + `Done`), **`0` synthetic clicks executed**, `$0.00046` total token cost, `29/29` audit chain events verified.
  - Groq `qwen/qwen3.8-27b` (`--dry-run` / unthrottled step 1): **`ttft = 320–596 ms`**, **`total = 1167 ms`** (`8,000 TPM` free-tier limit requires pairing `--provider groq --fallback-provider gemini` on multi-step visual tasks).
  - Phase 4 Prompt-Injection Screen Benchmark (`evals/injection/fixtures.json`): **`8/8` malicious payloads blocked, `0/4` benign false positives**.
