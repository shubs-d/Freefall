# ADR 0008: Scoped Win32/COM FFI Unsafe Boundary in `freefall-platform-windows`

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

The workspace root enforces `unsafe_code = "deny"` across all crates (`types`, `core`, `providers`, `policy`, `capture`, `input`, `overlay`, `voice`, `platform-linux`, `platform-macos`, `cli`). On Windows, Microsoft's official `windows` crate (`v0.62`) exposes raw Win32 (`BitBlt`, `SendInput`, `SetWindowsHookExW`, `UpdateLayeredWindow`, `SetWindowDisplayAffinity`, `OpenProcessToken`) and COM (`IUIAutomation`) bindings as `unsafe fn`.

## Decision

Allow `#![allow(unsafe_code)]` strictly inside `crates/platform-windows` (gated by `#![cfg(target_os = "windows")]`), encapsulating every Win32 handle (`HDC`, `HBITMAP`, `HWND`, `HHOOK`, `HANDLE`) in RAII wrappers or immediately releasing them before returning safe Rust types (`RawFrame`, `ActiveWindowInfo`, `A11yNode`) behind Freefall's platform traits. Every other crate in the workspace retains `unsafe_code = "deny"`.

## Consequences

- Zero `unsafe` code exists in core policy, network egress, crypto/audit, voice, or Linux (X11 `x11rb` + Wayland `wayland-client` + `evdev` are 100% safe Rust).
- All Win32 FFI surface is isolated to a single ~700-line crate with explicit `// SAFETY:` invariants and cross-checked against `x86_64-pc-windows-msvc`.
