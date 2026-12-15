# ADR 0001: Stack, Platform Traits, and Linux Sequencing

- **Status:** Accepted (Phase 0)
- **Date:** 2026-12-15

## Context

Freefall is a cross-platform, bring-your-own-model computer-use agent targeting Windows and Linux from day one, with macOS planned later. It requires both a desktop app (Tauri 2: Rust core + React/TS UI) and a headless CLI (`freefall run`).

On Linux, display servers are split between X11 and Wayland (with differing portal and compositor capabilities across Hyprland/wlroots, KDE Plasma, and GNOME).

## Decision

1. **Core + CLI in Rust (`edition = 2024`, MSRV `1.100`), desktop shell in Tauri 2 + React/TypeScript.**
2. **All OS-specific capabilities live behind traits** (`Capture`, `Actuator`, `Overlay`, `Accessibility`, `TakeoverMonitor`) implemented in dedicated platform crates (`platform-windows`, `platform-linux`, `platform-macos`).
3. **Linux sequencing (Option 2a):** implement Linux X11 first (`x11rb` MIT-SHM/XComposite, XTest, XInput2 raw events, XShape, AT-SPI2 via `zbus`), verified locally on nested `Xvfb`/`Xephyr` + `picom` + `openbox`. Defer full Linux Wayland portal/PipeWire/`libei` support and macOS to Phase 4, while keeping traits ready for both.

## Consequences

- `crates/core`, `crates/types`, `crates/policy`, and `crates/providers` stay OS-agnostic and testable on both Linux and Windows CI runners.
- On Wayland hosts (such as the primary dev machine running Hyprland), Phase 1 X11 verification uses nested X11 servers and explicitly documents Wayland as deferred until Phase 4.
- Windows OS-level behaviors cannot be exercised in Linux-only local testing and must be verified on Windows hardware or documented as unverified until run on Windows.
