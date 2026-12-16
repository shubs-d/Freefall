# ADR 0006: YAML Model Profile Parser

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

Section 4.8 specifies that model profiles are declarative YAML data files in `profiles/`. The original `serde_yaml` crate has been archived upstream and triggers unmaintained advisories in `cargo-deny`.

## Decision

Adopt `serde_yaml_ng = "0.10.0"` (MIT / Apache-2.0 dual-licensed, actively maintained fork) in `crates/core/src/profiles.rs`, paired with strict semantic validation (`ModelProfile::validate`) checking provider identifiers, image dimension bounds (`256..=4096`), FPS bounds (`1..=30`), non-negative pricing rates, and typed `CoordinateConvention`.

## Consequences

- Passes `cargo deny check` advisories, licenses, bans, and sources cleanly on both `x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`.
- Model profiles remain pure declarative data (`profiles/*.yaml`) with zero executable fields, mitigating malicious profile PR risks documented in `docs/THREAT_MODEL.md`.
