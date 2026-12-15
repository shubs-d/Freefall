# Phase 0 Stubs & Unverified Items

Everything below is intentionally deferred or unverified at the end of Phase 0. No stubbed paths pretend to work silently.

| Area | Current State in Phase 0 | Planned Phase | Verification Gap |
|---|---|---|---|
| **Platform capture (`crates/capture`)** | Not yet implemented; `freefall run` operates without frames (`frame: None`) | Phase 1 (X11 & Windows), Phase 4 (Wayland & macOS) | No live screen perception yet |
| **Platform input (`crates/input`)** | Not yet implemented; `freefall run` logs simulated Phase 0 dry-run actions after acquiring `ActuationGate::permit` | Phase 1 (X11 & Windows), Phase 4 (Wayland & macOS) | No real mouse/keyboard injection yet |
| **Native overlay (`crates/overlay`)** | Not yet implemented | Phase 1 | No ghost cursor, captions, or annotations yet |
| **Policy engine (`crates/policy`)** | Not yet implemented; `RiskClass`/`Verdict` types live in `freefall-types` | Phase 1 | No action risk classification yet |
| **Live model adapters (`OpenAI-compat`, `Anthropic`, `Gemini`)** | Only `FakeProvider` + `RecordingProvider` + `EgressClient` exist in `freefall-providers` | Phase 1 | Live API streaming/tool parsing not yet implemented |
| **Tauri 2 desktop UI (`apps/desktop`)** | Not yet scaffolded; `freefall` CLI only | Phase 1b | No command bar, settings UI, review cards, or Stop button yet |
| **Voice / VAD / local Whisper (`crates/voice`)** | `freefall doctor` detects existing local `ggml` `.bin` models; no audio capture or STT runtime yet | Phase 2 | Local `whisper-rs` binding & VAD not yet wired |
| **Model profiles (`profiles/`)** | ADR 0006 written; `profiles/` directory empty | Phase 1 | YAML parser & schema validation deferred to Phase 1 |
| **Windows OS-level behavior** | `x86_64-pc-windows-msvc` target checked via cross-compilation / GitHub Actions `windows-latest` unit tests | Phase 1b (with checklist for Windows hardware) | **Unverified locally**: no Windows machine/VM available |
| **Linux X11 desktop testing** | `freefall doctor` confirms `Xvfb`, `Xephyr`, `picom`, and `openbox` are installed and ready | Phase 1 | X11 capture/input/overlay implementation is deferred to Phase 1; host runs Hyprland (Wayland), so Phase 1 X11 verification will use nested `Xvfb`/`Xephyr` |
