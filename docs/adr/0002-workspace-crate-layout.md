# ADR 0002: Workspace Crate Layout

- **Status:** Accepted (Phase 0)
- **Date:** 2026-12-15

## Context

The project brief proposes `crates/{core,capture,input,providers,voice,platform-windows,platform-linux,platform-macos}` and `apps/{desktop,cli}`. Three cross-cutting boundaries benefit from strict compile-time isolation:

1. Shared IDs, typed coordinate spaces, events, and the lock-free `ActuationGate` are needed by every crate without introducing dependency cycles.
2. The safety policy engine must never depend on provider clients or model code so the model cannot influence or weaken policy decisions.
3. The native overlay scene graph and `tiny-skia` renderer are shared across platforms independently of `capture` and `input`.

## Decision

Add three focused crates alongside the brief's layout:

- `crates/types` (`freefall-types`): leaf crate with zero internal dependencies.
- `crates/policy` (`freefall-policy`): standalone policy engine (lands in Phase 1).
- `crates/overlay` (`freefall-overlay`): platform-agnostic overlay scene graph and renderer (lands in Phase 1).

## Consequences

- Clean acyclic dependency graph: `types` -> `policy` / `capture` / `input` / `overlay` / `providers` -> `core` -> `apps/{cli,desktop}`.
- Compiler-enforced boundary: `policy` produces `AuthorizedAction` (private constructor); `input` accepts only `AuthorizedAction`.
