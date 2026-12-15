# ADR 0003: Native Click-Through Overlay Instead of Tauri Webview

- **Status:** Accepted (Phase 0)
- **Date:** 2026-12-15

## Context

Requirement R4 and Section 4.6 require one transparent, click-through, always-on-top overlay per display running at 60 fps with no focus stealing and capture exclusion. Tauri 2's `set_ignore_cursor_events` is binary/all-or-nothing, and WebKitGTK transparent windows on Linux have known compositor and NVIDIA DMA-BUF stability issues. Additionally, capture exclusion (`WDA_EXCLUDEFROMCAPTURE` on Windows) and XShape/layer-shell input regions require direct native window handles.

## Decision

- Implement the **click-through per-display visual overlay** natively in Rust (`crates/overlay` rendering with `tiny-skia` onto native Win32 layered windows, X11 ARGB override-redirect + XShape windows, and later Wayland `zwlr_layer_shell_v1`).
- Keep the **command bar, settings, review cards, session history, dev HUD, and the always-on-top clickable Stop button** in Tauri 2 + React/TypeScript.

## Consequences

- Reliable 60 fps animations, exact pixel hit/pass-through behavior, and zero webview memory overhead per monitor.
- Requires platform-specific window backends in `platform-windows` and `platform-linux`, decoupled behind `Overlay` in `crates/overlay`.
