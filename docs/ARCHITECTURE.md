# Freefall Architecture

Freefall is an event-driven, bring-your-own-model desktop computer-use agent built on Rust (`edition = "2024"`) and Tauri 2 (`React 19 + TypeScript`). Both the headless CLI (`freefall`) and the desktop GUI (`freefall-desktop`) link the exact same core runtime (`freefall_app`).

```mermaid
flowchart TD
    Mic["Mic (cpal 16kHz) + VAD"] --> STT["Local Whisper / Groq Whisper"]
    STT -->|"TranscriptPartial (R3 Speculation)"| Bus["Priority EventBus (Control vs Normal)"]
    STT -->|"TranscriptFinal / Mid-Task Steer"| Bus
    Cap["Platform Capture (Wayland / X11 / Win32)"] --> Redact["Pre-Encode Region Redaction"]
    Redact --> Ring["Keyframer + 3s Ring Buffer + Zoom Crop"]
    Ring --> Transport["FilmstripTransport / RealtimeTransport"]
    Transport --> Prov["Provider Stream (Gemini / Groq / OpenAI / Anthropic / Local JSON)"]
    Prov -->|"Incremental ToolCallComplete"| Ground["Hybrid Grounder (AT-SPI2/UIA -> OCR -> Planner)"]
    Ground --> Policy["Deterministic PolicyEngine + Injection Scanner"]
    Policy -->|"AuthorizedAction (private constructor)"| Act["HumanActuator"]
    Takeover["Physical Takeover & Double-Esc Monitor"] -->|"Atomic <50ms pause/stop"| Gate["Lock-Free ActuationGate"]
    Gate --> Act
    Act --> Input["Platform Input (wlr-virtual-pointer+uinput / XTest / Tagged SendInput)"]
    Act --> Overlay["60fps Click-Through Overlay (LayerShell / XShape / Layered WDA)"]
    Bus --> Audit["SHA-256 Hash-Chained JSONL AuditWriter"]
```

## Key Architectural Invariants

1. **Unforgeable Authorization (`crates/policy`):** Models only emit untrusted JSON tool arguments parsed into `ProposedAction`. Only `PolicyEngine::evaluate` (or physical user approval on `PendingConfirmation::approve(true)`) can construct an `AuthorizedAction`. Guide Mode (`--guide`) rejects all mutating input at this exact boundary.
2. **Lock-Free Atomic Control Plane (`crates/types/src/control.rs`):** `ActuationGate` uses a packed `AtomicU64` `(epoch, state)`. Physical input monitors (`evdev` on Wayland, `XInput2` on X11, `WH_MOUSE_LL`/`WH_KEYBOARD_LL` on Windows) call `gate.pause()` or `gate.stop()` directly on their reader thread without waiting for async executors, halting `HumanActuator` before the very next cursor step or keystroke. `Permit<'_>` is `!Send` so it can never be held across an `.await`.
3. **Typed Coordinate Spaces (`crates/types/src/geometry.rs`):** Coordinates are phantom-typed (`ModelPx` vs `CapturePx`) and converted via `CoordinateConvention` (`ImagePixels`, `NormalizedXY { scale: 1000 }`, `NormalizedYX`) and `ImageMapping` (supporting both full-screen downscales and full-resolution `zoom` crops).
4. **Single Network Egress Gatekeeper (`crates/providers/src/egress.rs`):** `clippy.toml` forbids `reqwest::Client` anywhere outside `egress.rs`. `EgressClient` validates both initial URLs and every HTTP redirect hop against the user's configured endpoint origins.
5. **Tamper-Evident Audit Log (`crates/core/src/audit.rs`):** Every bus event is recorded to an append-only JSONL file chained with `SHA-256(prev_hash || canonical_event)`. Screenshots are never written to disk by default.
