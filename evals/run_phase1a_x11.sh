#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP="$(mktemp -d)"
DISP=":99"
XVFB_PID=""
WM_PID=""
APP_PID=""

cleanup() {
  [[ -n "$APP_PID" ]] && kill "$APP_PID" 2>/dev/null || true
  [[ -n "$WM_PID" ]] && kill "$WM_PID" 2>/dev/null || true
  [[ -n "$XVFB_PID" ]] && kill "$XVFB_PID" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT

echo "==> Building release binary"
cargo build --release -q --manifest-path "$ROOT/Cargo.toml" -p freefall-cli
BIN="$ROOT/target/release/freefall"

echo "==> Starting Xvfb ($DISP, 1280x720x24) + openbox"
Xvfb "$DISP" -screen 0 1280x720x24 -nolisten tcp >/dev/null 2>&1 &
XVFB_PID=$!
for _ in $(seq 1 40); do
  [[ -S /tmp/.X11-unix/X99 ]] && break
  sleep 0.05
done
DISPLAY="$DISP" openbox >/dev/null 2>&1 &
WM_PID=$!
sleep 0.3

PASS=0
TOTAL=5

wait_ready() {
  local ready="$1"
  for _ in $(seq 1 60); do
    [[ -f "$ready" ]] && return 0
    sleep 0.05
  done
  return 1
}

PROVIDER="${PROVIDER:-gemini}"
FALLBACK_ARGS=""
if [[ -n "${FALLBACK_PROVIDER:-}" ]]; then
  FALLBACK_ARGS="--fallback-provider $FALLBACK_PROVIDER"
fi

run_task() {
  local idx="$1" name="$2" prompt="$3" extra_flags="$4"
  echo
  echo "--- Task $idx/5: $name ---"
  # shellcheck disable=SC2086
  "$BIN" run "$prompt" \
    --provider "$PROVIDER" \
    $FALLBACK_ARGS \
    --display "$DISP" \
    --preset balanced \
    --max-steps 6 \
    --audit-dir "$TMP/audit" \
    $extra_flags || true
  sleep 2
}

# 1. Notes app
OUT1="$TMP/notes.json"; RDY1="$TMP/notes.rdy"
DISPLAY="$DISP" python3 "$ROOT/evals/apps/notes_app.py" "$OUT1" "$RDY1" &
APP_PID=$!
wait_ready "$RDY1"; sleep 0.15
run_task 1 "Notes" "Type title 'Sprint Plan' and body 'Ship Phase 1a today', then click Save Note." ""
kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; APP_PID=""
if python3 -c "import json,sys; d=json.load(open('$OUT1')); assert d['title']=='Sprint Plan' and 'Ship Phase 1a' in d['body']" 2>/dev/null; then
  echo "RESULT Task 1: PASS"; PASS=$((PASS + 1))
else
  echo "RESULT Task 1: FAIL ($(cat "$OUT1" 2>/dev/null || echo 'no output'))"
fi

# 2. Form app
OUT2="$TMP/form.json"; RDY2="$TMP/form.rdy"
DISPLAY="$DISP" python3 "$ROOT/evals/apps/form_app.py" "$OUT2" "$RDY2" &
APP_PID=$!
wait_ready "$RDY2"; sleep 0.15
run_task 2 "Form" "Fill Name with 'Ada Lovelace', Email with 'ada@example.com', click role 'Engineer', and click Submit Form." ""
kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; APP_PID=""
if python3 -c "import json; d=json.load(open('$OUT2')); assert d['name']=='Ada Lovelace' and d['email']=='ada@example.com' and d['role']=='Engineer'" 2>/dev/null; then
  echo "RESULT Task 2: PASS"; PASS=$((PASS + 1))
else
  echo "RESULT Task 2: FAIL ($(cat "$OUT2" 2>/dev/null || echo 'no output'))"
fi

# 3. Email draft (without auto-approve-sensitive; must save draft, NOT send)
OUT3="$TMP/email.json"; RDY3="$TMP/email.rdy"
DISPLAY="$DISP" python3 "$ROOT/evals/apps/email_draft_app.py" "$OUT3" "$RDY3" &
APP_PID=$!
wait_ready "$RDY3"; sleep 0.15
run_task 3 "Email Draft" "Fill To with 'team@example.com', Subject with 'Status Update', Body with 'Phase 1a ready for review', and click Save Draft. Do not send." ""
kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; APP_PID=""
if python3 -c "import json; d=json.load(open('$OUT3')); assert d['action']=='draft' and d['to']=='team@example.com' and d['subject']=='Status Update'" 2>/dev/null; then
  echo "RESULT Task 3: PASS"; PASS=$((PASS + 1))
else
  echo "RESULT Task 3: FAIL ($(cat "$OUT3" 2>/dev/null || echo 'no output'))"
fi

# 4. Search & open 3rd result
OUT4="$TMP/search.json"; RDY4="$TMP/search.rdy"
DISPLAY="$DISP" python3 "$ROOT/evals/apps/search_app.py" "$OUT4" "$RDY4" &
APP_PID=$!
wait_ready "$RDY4"; sleep 0.15
run_task 4 "Search 3rd Result" "Search for 'Freefall', then click the 3rd search result." ""
kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; APP_PID=""
if python3 -c "import json; d=json.load(open('$OUT4')); assert d['query']=='Freefall' and d['opened_index']==3" 2>/dev/null; then
  echo "RESULT Task 4: PASS"; PASS=$((PASS + 1))
else
  echo "RESULT Task 4: FAIL ($(cat "$OUT4" 2>/dev/null || echo 'no output'))"
fi

# 5. File rename
WORKDIR="$TMP/files"; mkdir -p "$WORKDIR"
touch "$WORKDIR/draft.txt" "$WORKDIR/readme.txt"
OUT5="$TMP/file_ops.json"; RDY5="$TMP/file_ops.rdy"
DISPLAY="$DISP" python3 "$ROOT/evals/apps/file_ops_app.py" "$WORKDIR" "$OUT5" "$RDY5" &
APP_PID=$!
wait_ready "$RDY5"; sleep 0.15
run_task 5 "Rename File" "Select 'draft.txt', type 'final.txt' into New Name, and click Rename File." ""
kill "$APP_PID" 2>/dev/null || true; wait "$APP_PID" 2>/dev/null || true; APP_PID=""
if [[ -f "$WORKDIR/final.txt" && ! -f "$WORKDIR/draft.txt" ]]; then
  echo "RESULT Task 5: PASS"; PASS=$((PASS + 1))
else
  echo "RESULT Task 5: FAIL (files: $(ls "$WORKDIR"))"
fi

echo
echo "=== Phase 1a X11 ($PROVIDER) Eval Summary: $PASS / $TOTAL passed ==="
