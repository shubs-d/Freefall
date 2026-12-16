# Releasing, Packaging, Signing & Sandbox Guide

## 1. Automated Release Pipeline

Pushing a version tag (`git tag v0.1.0 && git push origin v0.1.0`) triggers `.github/workflows/release.yml`, building Linux and Windows artifacts and generating `.sha256` checksum files.

Verify any downloaded release archive before running:
```bash
sha256sum -c freefall-cli-linux-x86_64.tar.gz.sha256
```

## 2. Linux Packaging (AppImage, `.deb`, `.rpm`)

```bash
cd apps/desktop
bun install --frozen-lockfile
bun run build
cargo install tauri-cli --version "^2.0.0" --locked
cargo tauri build --bundles deb,rpm,appimage
```

## 3. Windows Authenticode Signing

1. Obtain an OV/EV Authenticode certificate (or Azure Trusted Signing).
2. Configure Tauri signing in environment variables during CI release:
   - `TAURI_SIGNING_PRIVATE_KEY` (for opt-in updater signature verification)
   - `signtool.exe sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 target\release\freefall.exe`
3. Note that Windows SmartScreen reputation attaches to the signed binary certificate.

## 4. macOS Signing & Notarization (Phase 4 Follow-up)

macOS TCC permissions (`Screen Recording`, `Accessibility`, `Microphone`, `Input Monitoring`) bind to the code signature CDHash and reset on ad-hoc re-signing:
- Sign with a stable `Developer ID Application` certificate (`codesign --options runtime --timestamp`).
- Submit to Apple Notary Service (`xcrun notarytool submit --wait`) and staple (`xcrun stapler staple`).

## 5. Sandbox Execution Modes (Phase 4)

- **Linux Isolated Virtual Display (`--sandbox-xvfb`):**
  ```bash
  freefall run "Test untrusted workflow" --provider gemini --sandbox-xvfb
  ```
  Spawns an ephemeral `-nolisten tcp` `Xvfb` display isolated from your real Wayland/X11 session and tears it down automatically on exit.
- **Windows Sandbox (`.wsb`):** Copy `freefall.exe` into a read-only mapped folder inside a standard Windows Sandbox `.wsb` profile with `<Networking>Enable</Networking>` and `<ClipboardRedirection>Disable</ClipboardRedirection>` so untrusted web/app tasks cannot touch your host user profile.
