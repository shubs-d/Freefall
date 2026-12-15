# Freefall

An open-source alternative to OpenAI's Skydive, bring-your-own-model computer-use agent.

> **Status: Phase 0 (Foundations).** Core event bus, lock-free control-plane gate, OS keychain integration, allowlisted network egress client, hash-chained audit log, deterministic `FakeProvider`, and the `freefall` CLI are implemented. Screen capture, OS input actuation, live model adapters, the native overlay, and the Tauri desktop UI land in Phase 1.

## Key Principles

- **Bring your own model:** OpenAI, Anthropic, Google Gemini, OpenRouter, Groq/OpenAI-compatible endpoints, or local runtimes (Ollama, LM Studio, llama.cpp server, vLLM). No accounts, no backend, no telemetry.
- **Privacy by default:** Web tools, update checks, and screenshot storage are all **off by default**. Outbound HTTP requests are restricted to your configured endpoints via a single allowlisted `EgressClient` (enforced by Clippy and redirect checks). API keys live only in the OS keychain (`Windows Credential Manager` / Linux `Secret Service`).
- **Control first:** A lock-free atomic `ActuationGate` sits directly in front of every OS input call so physical user takeover and kill switches never wait on async queues.
- **Apache-2.0 licensed:** Every dependency is verified against an Apache-2.0-compatible license allowlist with `cargo-deny`.

## Quickstart (Phase 0 CLI)

Prerequisites: Rust `1.100.0` (managed via `rust-toolchain.toml`).

```bash
# Check platform readiness, keychain status, local Whisper models, and local runtimes
cargo run -p freefall-cli -- doctor

# Store an API key in the OS keychain (never written to config files)
printf '%s' 'YOUR_KEY' | cargo run -p freefall-cli -- key set groq
cargo run -p freefall-cli -- key status groq

# Run the deterministic Phase 0 dry-run demo and verify the hash-chained audit log
./evals/demo_phase0.sh
```

## Workspace Layout

```text
crates/
  types/      # Leaf crate: typed ids, CoordinateSpaces, Events, lock-free ActuationGate
  core/       # EventBus, CancellationTree, Config, OsKeychain, Secret redaction, AuditWriter
  providers/  # Provider trait, allowlisted EgressClient, FakeProvider & RecordingProvider
apps/
  cli/        # `freefall` CLI (run, doctor, key, audit)
docs/
  adr/        # Architecture Decision Records
evals/        # Deterministic fixtures and phase demo scripts
```

Additional crates (`policy`, `capture`, `input`, `overlay`, `voice`, `platform-linux`, `platform-windows`, `platform-macos`) and `apps/desktop` (Tauri 2) are added in Phases 1–4.

## Platform Support Matrix

| Target | Phase 0 | Planned Support |
|---|---|---|
| **Linux (X11)** | CLI, Secret Service keychain, doctor checks | **Phase 1** (MIT-SHM/XComposite, XTest, XI2 takeover, XShape overlay, AT-SPI2) |
| **Linux (Wayland)** | CLI runs natively; `doctor` inspects session/tools | **Phase 4** (`xdg-desktop-portal` ScreenCast/RemoteDesktop/GlobalShortcuts, PipeWire, `libei`, `zwlr_layer_shell_v1`) |
| **Windows 10/11** | Compiles & unit tests pass on `windows-latest` CI (OS behavior unverified locally) | **Phase 1b** (WGC/DXGI, `SendInput`, LL hooks, `WDA_EXCLUDEFROMCAPTURE`, UIA, Per-Monitor V2 DPI) |
| **macOS** | Deferred behind platform traits | **Phase 4** (ScreenCaptureKit, CGEvent, Accessibility API, Apple Vision OCR) |

## Documentation

- [Architecture Decision Records](docs/adr/)
- [Threat Model](docs/THREAT_MODEL.md)
- [Phase 0 Stubs & Unverified Items](docs/STUBS.md)
- [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Code of Conduct](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
