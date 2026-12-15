# ADR 0007: Local STT and TTS Licensing

- **Status:** Accepted (Phase 0)
- **Date:** 2026-12-15

## Context

Freefall is licensed under Apache-2.0 (`LICENSE`). Section 3 requires every linked dependency to be Apache-2.0 compatible. Popular open-source TTS components such as maintained Piper forks or `espeak-ng` carry GPL licenses, which cannot be statically or dynamically linked into an Apache-2.0 binary.

For STT, the user already has local `ggml` Whisper models installed (`~/.local/share/voxtype/models/ggml-base.en.bin` and `whisper-small-marathi/ggml-model.bin`) and a Groq API key (`whisper-large-v3-turbo` available).

## Decision

1. **STT (Phase 2):** Support local `whisper.cpp` (MIT-licensed `whisper-rs` binding) loading user-supplied `ggml-*.bin` models (auto-discovering existing paths such as `~/.local/share/voxtype/models` and `~/.cache/whisper`), plus optional user-configured cloud STT (e.g., Groq Whisper).
2. **TTS (Phase 3):** Never link GPL/LGPL TTS libraries (`espeak-ng`, GPL Piper forks) into Freefall. Use OS speech engines (Windows SAPI/WinRT, Linux `speech-dispatcher`) or invoke an optional user-installed external TTS binary as a separate subprocess.

## Consequences

- Strict Apache-2.0 license compliance verified continuously by `cargo deny check` in CI.
- Existing local Whisper models on the user's machine work out of the box once Phase 2 voice lands.
