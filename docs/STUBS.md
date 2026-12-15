# Stubs, Unverified Items & Phase Measurements

Everything below is intentionally deferred or unverified as of **Phase 1a**. No stubbed paths pretend to work silently.

## Stubbed / Deferred Components

| Area | Current State (Phase 1a) | Planned Phase | Verification Gap |
|---|---|---|---|
| **Windows backend (`platform-windows`)** | Not yet implemented; `freefall run` errors clearly on Windows unless `--dry-run` is passed | Phase 1b | **Unverified locally**: no Windows machine/VM available; GitHub Actions `windows-latest` verifies compilation and cross-platform unit tests only |
| **Tauri 2 desktop UI (`apps/desktop`)** | Not yet scaffolded; `freefall` CLI only (policy confirmations prompt in terminal unless `--auto-approve-sensitive`) | Phase 1b | No command bar, settings UI, review cards, or Stop button yet |
| **Accessibility & OCR grounding (AT-SPI2 / UIA / `ocrs`)** | `X11Capture` reads `_NET_ACTIVE_WINDOW` (`WM_CLASS` + `_NET_WM_NAME`) for policy context; grounding relies on planner pixel coordinates only | Phase 2 | General VLMs can miss small single-line controls by 15–40 px without a11y/OCR/dedicated grounding |
| **Streaming action execution & ring buffer / filmstrip** | Turn-level tool execution with single latest frame (`compact_messages(..., 1)`) and `SettleDetector`; no mid-stream cancellation or filmstrip yet | Phase 2 | Mid-task steering and streaming first-action execution land in Phase 2 |
| **Voice / VAD / local Whisper (`crates/voice`)** | `freefall doctor` detects existing local `ggml` `.bin` models; no audio capture or STT runtime yet | Phase 2 | Local `whisper-rs` binding & VAD not yet wired |
| **Model profiles (`profiles/`)** | ADR 0006 written; `profiles/` directory empty; coordinate convention defaults to `ImagePixels` | Phase 1b/2 | YAML parser & per-model coordinate conventions (`0..1000`, etc.) |
| **X11 composited overlay visual check** | `X11Overlay` (ARGB override-redirect + empty `XShape` input region) compiles and degrades cleanly to inactive on uncomposited `Xvfb`; rendering verified via `tiny-skia` unit tests | Phase 1a user check | Not yet visually inspected inside `Xephyr` + `picom` (`./evals/demo_phase1a_watch.sh`) |
| **Physical X11 mouse/Double-Esc takeover** | `X11TakeoverMonitor` verified not to false-trigger on `XTEST` synthetic input in `Xvfb` | Phase 1a user check | Real physical mouse/Double-Esc pause under `Xephyr` has not been triggered by hand yet |
| **Linux Wayland & macOS** | Wayland portals/PipeWire/`libei` and macOS backends deferred | Phase 4 | Host runs Hyprland (Wayland); Phase 1a X11 verified in nested `Xvfb` |

## Measured Phase 1a Timings & Honest Eval Results

- **Groq `--dry-run` (`qwen/qwen3.8-27b`, release build):**
  - Step 1: `ttft=441ms`, `model=443ms`, `tokens=(519in/32out)`
  - Step 2: `ttft=320ms`, `model=320ms`, `tokens=(569in/37out)`
  - Outcome: `Done`, 19-event SHA-256 audit chain verified.
- **Groq + `Xvfb` 1280×720 (`Balanced` preset -> `1024x576` JPEG, release build):**
  - Unthrottled step 1 (`notes_app.py`): `cap=5ms`, `enc=41ms` (`46ms` capture+encode), `ttft=596ms`, `act=207ms`, `settle=312ms`, `total=1167ms` (`2250` input tokens).
  - Capture/encode across steps 1–6: `cap=2–6ms`, `enc=29–41ms`.
  - **Eval status (honest):** `0/2` completed before stopping the 5-task run to conserve the user's `100 RPD` quota (`71` requests remaining). Two bottlenecks observed:
    1. The test Groq free-tier key enforces `8,000 TPM` (`x-ratelimit-limit-tokens: 8000`), triggering HTTP 429 `Retry-After` waits (`8–35 s` per step) once a run exceeded 1 turn (`~2,250–2,800` input tokens/step).
    2. `qwen/qwen3.8-27b` emitted 1 action per turn and missed small input boxes vertically by 15–40 px on steps 1/3 before correcting on step 5, hitting `--max-steps 6` before clicking Save. Dedicated GUI grounding + AT-SPI2/OCR (Phase 2) address this directly.
