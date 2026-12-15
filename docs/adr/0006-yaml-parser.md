# ADR 0006: YAML Model Profile Parser

- **Status:** Proposed (Phase 0; final crate selected in Phase 1)
- **Date:** 2026-12-15

## Context

Section 4.8 specifies that model profiles are YAML data files in `profiles/`. The traditional `serde_yaml` crate has been archived upstream.

## Decision

Evaluate maintained Apache-2.0 / MIT YAML forks (`serde_yaml_ng` or `serde_norway`) against `cargo-deny` in Phase 1 when `profiles/` loader and JSON-Schema validation are added. Meanwhile, internal runtime configuration uses TOML (`toml` crate), and Phase 0 test fixtures use JSON (`serde_json`).

## Consequences

- Avoids introducing an unmaintained dependency (`serde_yaml`) that would fail `cargo deny check` advisories.
- Keeps Phase 0 dependency footprint minimal and fully audited.
