# ADR 0005: Single Allowlisted EgressClient

- **Status:** Accepted (Phase 0)
- **Date:** 2026-12-15

## Context

Section 6 requires that network egress go *only* to user-configured model endpoints and user-enabled web tools, enforced in code and tested—including protecting against HTTP redirects or accidental third-party requests from other crates.

## Decision

1. All outbound HTTP requests in the workspace must use `freefall_providers::egress::EgressClient`.
2. `clippy.toml` forbids constructing `reqwest::Client`, `reqwest::blocking::Client`, or calling `reqwest::get` anywhere outside `egress.rs` (`clippy -- -D warnings` enforces this in CI).
3. `EgressClient` validates both the initial URL and **every HTTP redirect hop** against `EgressPolicy` (`allowed_origins` derived from `Config` + optional loopback flag).

## Consequences

- Any future crate that accidentally adds a direct `reqwest::Client` fails CI immediately.
- Open redirects on an allowed endpoint cannot exfiltrate frames or transcripts to an unapproved host.
- Tauri's desktop CSP (Phase 1b) will similarly restrict `connect-src` to IPC only.
