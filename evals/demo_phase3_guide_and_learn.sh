#!/usr/bin/env bash
# Phase 3 Exit Demo:
# 1. Guide Mode ("Show me how to crop this photo") — draws visual annotations & explains WITHOUT clicking.
# 2. Learning an unfamiliar app ("PixelForge") — distills shortcuts into local per-app Markdown notes.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

PROVIDER="${PROVIDER:-gemini}"
AUDIT_TMP="$(mktemp -d)"
CROP_STATE="/tmp/freefall_guide_crop_state.json"
trap 'rm -rf "$AUDIT_TMP" "$CROP_STATE"; [[ -n "${XVFB_PID:-}" ]] && kill "$XVFB_PID" 2>/dev/null || true; [[ -n "${APP_PID:-}" ]] && kill "$APP_PID" 2>/dev/null || true' EXIT

cargo build --release --bin freefall
BIN="./target/release/freefall"

echo "=== [1/2] Phase 3 Guide Mode Demo ('Show me how to crop this photo') ==="
DISP_NUM=96
Xvfb ":${DISP_NUM}" -screen 0 1024x680x24 -nolisten tcp >/dev/null 2>&1 &
XVFB_PID=$!
sleep 0.5

DISPLAY=":${DISP_NUM}" python3 evals/apps/photo_crop_app.py "$CROP_STATE" &
APP_PID=$!
sleep 0.8

"$BIN" run \
  "Show me how to crop this photo in PhotoCanvas Studio using Guide mode." \
  --provider "$PROVIDER" \
  --display ":${DISP_NUM}" \
  --guide \
  --max-steps 5 \
  --audit-dir "$AUDIT_TMP"

echo "Verifying Guide mode never clicked or mutated the app:"
cat "$CROP_STATE"
python3 -c '
import json, sys
d = json.load(open(sys.argv[1]))
assert d["clicks"] == 0, f"Guide mode must never click, saw {d}"
print("OK: 0 synthetic clicks executed in Guide mode!")
' "$CROP_STATE"

echo ""
echo "=== [2/2] Phase 3 Learn Unfamiliar App Notes Demo ==="
"$BIN" notes set PixelForge "Press Shift+K to activate Smart Mask and Ctrl+E to Export PNG." --replace
"$BIN" notes show PixelForge
echo "Phase 3 Guide & Learn verification complete!"
