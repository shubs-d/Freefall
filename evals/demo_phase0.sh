#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TMP_AUDIT="$(mktemp -d)"
trap 'rm -rf "$TMP_AUDIT"' EXIT

echo "==> 1. freefall doctor"
cargo run -q --manifest-path "$ROOT/Cargo.toml" -p freefall-cli -- doctor

echo "==> 2. freefall run (Phase 0 deterministic fixture)"
RUN_OUT="$(cargo run -q --manifest-path "$ROOT/Cargo.toml" -p freefall-cli -- \
  run "Highlight the editor window" \
  --fixture "$ROOT/evals/fixtures/phase0_demo.json" \
  --audit-dir "$TMP_AUDIT")"
echo "$RUN_OUT"

AUDIT_FILE="$(find "$TMP_AUDIT" -maxdepth 1 -name '*.jsonl' | head -n 1)"
if [[ -z "$AUDIT_FILE" ]]; then
  echo "error: expected audit jsonl file in $TMP_AUDIT" >&2
  exit 1
fi

echo "==> 3. freefall audit verify & show"
cargo run -q --manifest-path "$ROOT/Cargo.toml" -p freefall-cli -- audit verify "$AUDIT_FILE"
cargo run -q --manifest-path "$ROOT/Cargo.toml" -p freefall-cli -- audit show "$AUDIT_FILE"
