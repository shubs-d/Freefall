#!/usr/bin/env bash
# Exercise the live compositor without sending frames or typing anything.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --release -p freefall-cli
cargo test --locked -p freefall-platform-linux --test atspi_live --no-run
out=$(mktemp -d)
echo "Local audit files in $out"
run_local() {
  time ./target/release/freefall run "$1" --local-only --audit-dir "$out"
}
run_local "current workspace"
run_local "active window"
GTK_A11Y=atspi GDK_BACKEND=wayland python3 - <<'PY' &
import gi
gi.require_version("Gtk","4.0")
from gi.repository import Gtk,GLib
app = Gtk.Application(application_id="org.freefall.A11yProbe")
def activate(app):
    window=Gtk.ApplicationWindow(application=app,title="Freefall AT-SPI probe")
    entry=Gtk.PasswordEntry()
    box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    box.append(entry)
    other=Gtk.Entry()
    other.set_placeholder_text("Normal")
    box.append(other)
    window.set_child(box)
    window.present()
    entry.grab_focus()
    GLib.timeout_add_seconds(15,app.quit)
app.connect("activate",activate)
app.run([])
PY
probe=$!
trap 'kill "$probe" 2>/dev/null || true' EXIT
sleep 1
class=$(hyprctl activewindow -j | python3 -c 'import json,sys; w=json.load(sys.stdin); assert w["title"]=="Freefall AT-SPI probe" and w["pid"]==int(sys.argv[1]);print(w["class"])' "$probe")
echo "Probe class $class"
cargo test --locked -p freefall-platform-linux --test atspi_live -- --ignored --nocapture

# The probe is still focused. Refuse any dispatch while the protected field has focus.
if run_local "focus org.freefall.A11yProbe" >"$out/blocked" 2>&1; then
  echo "Unexpected success with a protected field" >&2
  exit 1
fi
grep -q 'secure credential' "$out/blocked"
echo "Verified local policy handoff"

# Optionally exercise actual focus changes between two disposable windows.
if [[ ${1:-} == --focus ]]; then
  GDK_BACKEND=wayland zenity --info --text='Freefall temporary focus test' --title='Freefall focus test' --timeout=10 &
  helper=$!
  trap 'kill "$probe" "$helper" 2>/dev/null || true' EXIT
  sleep 1
  hyprctl activewindow -j | python3 -c 'import json,sys; assert json.load(sys.stdin)["pid"]==int(sys.argv[1])' "$helper"
  run_local "focus org.freefall.A11yProbe"
  hyprctl activewindow -j | python3 -c 'import json,sys; assert json.load(sys.stdin)["pid"]==int(sys.argv[1])' "$probe"
fi
