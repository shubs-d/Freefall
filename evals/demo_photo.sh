#!/usr/bin/env bash
# Record a real Pinta edit on a dedicated X11 display.
set -euo pipefail
export MODE="${MODE:-offline}"
[[ "$MODE" == offline || "$MODE" == gemini ]] || exit 2
root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ $# != 1 || ! -f "$1" ]]; then
  echo "Usage: bash evals/demo_photo.sh path/to/color-photo.jpg" >&2
  exit 2
fi
out="$(mktemp -d /tmp/freefall-photo.XXXXXXXX)"
echo "Demo files in $out"
python3 - "$1" "$out" <<'PY'
from PIL import Image, ImageOps
import sys
with Image.open(sys.argv[1]) as source:
    im = ImageOps.exif_transpose(source).convert("RGB")
    im.thumbnail((840, 480))
    if im.convert("L").convert("RGB").tobytes() == im.tobytes():
        sys.exit("Choose a color image.")
    im.save(sys.argv[2] + "/before.png")
PY
cp "$out/before.png" "$out/edit.png"
cd "$root"
if [[ -z "${FREEFALL_BIN:-}" ]]; then
  cargo build --release --locked -p freefall-cli
fi
xvfb-run -a -s "-screen 0 1280x720x24 -nolisten tcp" bash -se -- "$out" <<'RUN'
set -euo pipefail
out=$1
unset WAYLAND_DISPLAY
export GDK_BACKEND=x11 GSK_RENDERER=cairo
openbox >"$out/wm.log" 2>&1 &
wm=$!
trap 'kill "$wm" ${app:-} ${rec:-} 2>/dev/null || true' EXIT
sleep .3
HOME="$out" XDG_CONFIG_HOME="$out/config" dbus-run-session -- pinta "$out/edit.png" >"$out/editor.log" 2>&1 &
app=$!
sleep 3
kill -0 "$app" || { cat "$out/editor.log"; exit 1; }
ffmpeg -nostdin -loglevel error -f x11grab -video_size 1280x720 -framerate 24 -i "$DISPLAY" \
  -c:v libx264 -preset veryfast -pix_fmt yuv420p "$out/$MODE.mp4" &
rec=$!
sleep 1
if [[ "$MODE" == offline ]]; then
  echo "OFFLINE REHEARSAL — scripted shortcuts, no model"
  export XDG_CONFIG_HOME="$out/rehearsal"
  runner=(python3 evals/apps/photo_rehearsal.py)
else
  runner=("${FREEFALL_BIN:-./target/release/freefall}" run --provider gemini)
  if [[ -n "${MODEL:-}" ]]; then runner+=(--model "$MODEL"); fi
fi
prompt="In Pinta make the open copy black and white and save it in place. Use Ctrl+Shift+g then Ctrl+s in one turn. Verify on the next screenshot. Do not open other files or apps."
echo "$prompt"
status=0
time "${runner[@]}" "$prompt" --display "$DISPLAY" --preset fast --max-steps 3 --audit-dir "$out/audit" </dev/null || status=$?
sleep 2
kill -INT "$rec"
wait "$rec" || [[ $? == 255 ]]
unset rec
python3 - "$out" "$MODE" <<'PY'
from PIL import Image, ImageChops
from pathlib import Path
import sys
folder = Path(sys.argv[1])
a, b = [Image.open(folder / name).convert("RGB") for name in ("before.png", "edit.png")]
if a.size != b.size or b.convert("L").convert("RGB").tobytes() != b.tobytes():
    sys.exit("Edit failed. Expected a grayscale copy at the original demo dimensions.")
if ImageChops.difference(a.convert("L"), b.convert("L")).getextrema()[1] > 12:
    sys.exit("Unexpected change to the image. Inspect the recording.")
print("Verified grayscale copy. Recording saved to", folder / (sys.argv[2] + ".mp4"))
PY
exit "$status"
RUN
