#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
DISP=":98"
XEPHYR_PID=""
WM_PID=""
PICOM_PID=""
APP_PID=""

cleanup() {
  [[ -n "$APP_PID" ]] && kill "$APP_PID" 2>/dev/null || true
  [[ -n "$PICOM_PID" ]] && kill "$PICOM_PID" 2>/dev/null || true
  [[ -n "$WM_PID" ]] && kill "$WM_PID" 2>/dev/null || true
  [[ -n "$XEPHYR_PID" ]] && kill "$XEPHYR_PID" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT

PROMPT="${1:-Type title 'Hello Freefall' and body 'Live X11 cursor demo powered by Groq.', then click Save Note.}"

cargo build --release -q --manifest-path "$ROOT/Cargo.toml" -p freefall-cli
BIN="$ROOT/target/release/freefall"

Xephyr "$DISP" -screen 1280x720 -title "Freefall Live X11 Demo ($DISP)" >/dev/null 2>&1 &
XEPHYR_PID=$!
for _ in $(seq 1 40); do
  [[ -S /tmp/.X11-unix/X98 ]] && break
  sleep 0.05
done

DISPLAY="$DISP" openbox >/dev/null 2>&1 &
WM_PID=$!
DISPLAY="$DISP" picom --backend xrender >/dev/null 2>&1 &
PICOM_PID=$!
sleep 0.4

OUT="$TMP/notes.json"
RDY="$TMP/notes.rdy"
DISPLAY="$DISP" python3 "$ROOT/evals/apps/notes_app.py" "$OUT" "$RDY" &
APP_PID=$!
for _ in $(seq 1 60); do
  [[ -f "$RDY" ]] && break
  sleep 0.05
done
sleep 0.2

PROVIDER="${PROVIDER:-gemini}"
FALLBACK_ARGS=""
if [[ -n "${FALLBACK_PROVIDER:-}" ]]; then
  FALLBACK_ARGS="--fallback-provider $FALLBACK_PROVIDER"
fi

# shellcheck disable=SC2086
"$BIN" run "$PROMPT" \
  --provider "$PROVIDER" \
  $FALLBACK_ARGS \
  --display "$DISP" \
  --preset balanced \
  --max-steps 8 || true

echo "Saved output: $(cat "$OUT" 2>/dev/null || echo 'none')"
if [[ -t 0 ]]; then
  read -r -p "Press Enter to close the Xephyr demo window..."
fi
