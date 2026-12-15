# Freefall

An open-source alternative to OpenAI's Skydive, bring-your-own-model computer-use agent.

> **Status: Phase 1a (Linux X11 End-to-End via CLI + Live Providers + Policy v1).** Live streaming adapters (Groq / OpenAI-compatible, Anthropic Messages, Gemini), deterministic `PolicyEngine` v1, capture keyframer & settle detection, human-speed `ActuationGate`-checked input, native `tiny-skia` overlay, Linux X11 backend (`GetImage`, XTest, XInput2 takeover + Double-Esc, XShape overlay), and the live `freefall run` agent loop are implemented. Windows backend, Tauri desktop UI, and onboarding land in Phase 1b.

## Key Principles

- **Bring your own model:** Groq, OpenAI, Anthropic, Google Gemini, OpenRouter, or local OpenAI-compatible runtimes (Ollama, LM Studio, llama.cpp server, vLLM). No accounts, no backend, no telemetry.
- **Privacy by default:** Web tools, update checks, and screenshot storage are all **off by default**. Outbound HTTP requests are restricted to your configured endpoints via a single allowlisted `EgressClient` (enforced by Clippy and redirect checks). API keys live only in the OS keychain (`Windows Credential Manager` / Linux `Secret Service`).
- **Control first:** A lock-free atomic `ActuationGate` sits directly in front of every OS input step; physical XInput2 input pauses the agent immediately and Double-Esc acts as a global kill switch.
- **Apache-2.0 licensed:** Every dependency is verified against an Apache-2.0-compatible license allowlist with `cargo-deny`.

## Quickstart (CLI)

Prerequisites: Rust `1.100.0` (managed via `rust-toolchain.toml`). For the live X11 visual demo on Wayland/Linux hosts, `Xephyr`, `openbox`, and `picom` are used.

```bash
# 1. Inspect your platform readiness, keychain, local Whisper models, and local runtimes
cargo run -p freefall-cli -- doctor

# 2. Store API keys in the OS keychain (never written to config files)
printf '%s' 'YOUR_GROQ_KEY' | cargo run -p freefall-cli -- key set groq
printf '%s' 'YOUR_GEMINI_KEY' | cargo run -p freefall-cli -- key set gemini
cargo run -p freefall-cli -- key status groq
cargo run -p freefall-cli -- key status gemini

# 3. Run a live dry-run (supports `--fallback-provider gemini` if primary fails/rate-limits)
cargo run --release -p freefall-cli -- \
  run "Greet the user in 5 words using the say tool, then call done." \
  --provider groq --fallback-provider gemini --dry-run

# 4. Watch Freefall drive an X11 app inside a visible Xephyr + picom window (uses Gemini by default; set PROVIDER=groq to override)
./evals/demo_phase1a_watch.sh

# 5. Or run the deterministic offline Phase 0 fixture
./evals/demo_phase0.sh
```

Other supported `--provider` flags: `groq`, `openai-compat` (with `--base-url` / `--model` / `--api-key-account`), `anthropic`, `gemini`, and `fake`.

## Workspace Layout

```text
crates/
  types/           # Leaf crate: typed ids, CoordinateSpaces, Events, lock-free ActuationGate
  core/            # EventBus, CancellationTree, Config, OsKeychain, Secret redaction, AuditWriter
  providers/       # Provider trait, allowlisted EgressClient, SSE parser, OpenAI/Groq/Anthropic/Gemini, FakeProvider
  policy/          # Deterministic PolicyEngine v1, ProposedAction, AuthorizedAction boundary
  capture/         # CaptureBackend trait, Keyframer (downscale/JPEG/dHash/tile diff), SettleDetector
  input/           # InputBackend trait, HumanActuator (per-step gate checks + eased cursor paths)
  overlay/         # OverlayBackend trait, scene graph, pure-Rust tiny-skia renderer + 5x7 bitmap font
  platform-linux/  # X11Capture, X11Input (XTest), X11TakeoverMonitor (XI2), X11Overlay (ARGB + XShape)
apps/
  cli/             # `freefall` CLI (run, doctor, key, audit)
docs/
  adr/             # Architecture Decision Records
evals/             # Deterministic fixtures, X11 tkinter test apps, and eval scripts
```

`platform-windows`, `apps/desktop` (Tauri 2), `voice`, `platform-macos`, and Wayland portals land in Phases 1b–4.

## Platform Support Matrix

| Target | Current Status | Planned Support |
|---|---|---|
| **Linux (X11)** | **Phase 1a live**: X11 capture, XTest input, XI2 takeover + Double-Esc, XShape overlay, verified in `Xvfb` | **Phase 2–3**: AT-SPI2 + OCR grounding, ring buffer, voice/Whisper |
| **Linux (Wayland)** | CLI runs natively; nested `Xephyr`/`Xvfb` for X11 testing | **Phase 4** (`xdg-desktop-portal` ScreenCast/RemoteDesktop/GlobalShortcuts, PipeWire, `libei`, `zwlr_layer_shell_v1`) |
| **Windows 10/11** | Cross-platform crates compile & CI tests run on `windows-latest` (OS behavior unverified locally) | **Phase 1b** (WGC/DXGI, `SendInput`, LL hooks, `WDA_EXCLUDEFROMCAPTURE`, UIA, Per-Monitor V2 DPI) |
| **macOS** | Deferred behind platform traits | **Phase 4** (ScreenCaptureKit, CGEvent, Accessibility API, Apple Vision OCR) |

## Documentation

- [Architecture Decision Records](docs/adr/)
- [Threat Model](docs/THREAT_MODEL.md)
- [Stubs, Unverified Items & Measured Timings](docs/STUBS.md)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Code of Conduct](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
