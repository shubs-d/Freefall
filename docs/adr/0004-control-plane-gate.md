# ADR 0004: Lock-Free Control-Plane Gate and Priority Event Bus

- **Status:** Accepted (Phase 0)
- **Date:** 2026-12-15

## Context

Requirement R5 guarantees that any real user mouse/keyboard input pauses the agent within 100 ms, and Double-Esc / the Stop button act as an immediate kill switch. Relying solely on an async event queue risks exceeding 100 ms under model-stream or scheduler backpressure.

## Decision

1. Introduce `freefall_types::ActuationGate`: an atomic state (`Running` / `Paused` / `Stopped`), an atomic `epoch`, and an injection mutex.
   - OS takeover monitors and kill switches call `pause()` or `stop()` directly from their OS thread using atomics only (never awaiting async locks or the event bus).
   - The input actuator must request a `Permit` right before *every* OS injection call (each mouse-step or key event). `Permit` checks both state and action epoch under the injection mutex.
2. Pair the gate with `EventBus` priority lanes (`Control` vs `Normal`) using `tokio::select! { biased; ... }` so `Stop`, `UserTookOver`, and `UserInterrupt` jump ahead of normal events for UI updates, cancellation, and audit logging.

## Consequences

- Once `pause()` or `stop()` returns, at most the single OS input event already holding a permit can execute.
- Resumed actions cannot silently continue with stale coordinates; they observe `GateBlocked::Interrupted` and must re-ground on a fresh frame.
