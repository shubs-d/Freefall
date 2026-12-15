# Contributing to Freefall

Thank you for helping build Freefall!

## Ground Rules

- **Apache-2.0 compatibility:** All dependencies must be compatible with Apache-2.0 (enforced by `cargo deny check` in `deny.toml`). Never introduce GPL/LGPL/AGPL crates.
- **No raw HTTP clients:** All network requests must go through `freefall_providers::egress::EgressClient` (enforced by `clippy.toml`).
- **No secrets in code, logs, fixtures, or commits:** Never commit API keys, `.env` files, or unredacted screenshots.
- **Document what you verified:** Especially for OS-level changes (Windows, Linux X11, Wayland), state which environment you ran on and what remains unverified.

## Local Checks

Before opening a pull request, run:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Architecture Decisions

Non-obvious architectural changes or deviations from the project defaults require a short ADR in `docs/adr/`.

## Community Standards

Participation in Freefall is governed by our [Code of Conduct](CODE_OF_CONDUCT.md).
