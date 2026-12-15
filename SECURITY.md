# Security Policy

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities (including prompt-injection bypasses of the policy engine, egress allowlist bypasses, keychain leaks, or supply-chain issues).

Report vulnerabilities privately via **GitHub Security Advisories** on the repository (`Security` -> `Advisories` -> `New draft security advisory`).

Please include:

- A clear description of the issue and affected crate/platform.
- Minimal reproduction steps or a deterministic fixture.
- Any potential impact on user credentials, screen privacy, or unintended OS actuation.

## Scope & Threat Model

See [docs/THREAT_MODEL.md](docs/THREAT_MODEL.md) for Freefall's current security boundaries, active controls, and known residual risks.
