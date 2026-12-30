"""Live Omarchy release smoke benchmark. Choose automatic routing, local-only or forced Gemini."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from PIL import Image, ImageChops, ImageStat

loaded = threading.Event()


class Page(BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<title>Freefall test page</title>Ready for launch")
        if self.path == "/launch" and "Chrome/" in self.headers.get("User-Agent", ""):
            loaded.set()

    def log_message(self, *_):
        pass


def active():
    return json.loads(subprocess.check_output(["hyprctl", "activewindow", "-j"]))


def benchmark(tmp, port, first, mode):
    root = tmp / "freefall/workflows"
    root.mkdir(parents=True)
    (root / "draft.txt").write_text("unchanged")
    shutil.copy("/usr/share/backgrounds/sway/Sway_Wallpaper_Blue_1366x768.png", root / "sky.png")
    # Wrap only the two real GUI programs for profile isolation and exact PID cleanup.
    for app, flags in [
        ("chromium", '--user-data-dir="$XDG_DATA_HOME/profile" --ozone-platform=wayland --no-first-run --no-default-browser-check --disable-background-networking --disable-sync'),
        ("zenity", ""),
    ]:
        launcher = tmp / app
        launcher.write_text(f'#!/bin/sh\necho $$ > "$XDG_DATA_HOME/{app}.pid"\nexec /usr/bin/{app} {flags} "$@"\n')
        launcher.chmod(0o700)
    env = dict(os.environ, XDG_DATA_HOME=str(tmp), PATH=f"{tmp}:{os.environ['PATH']}")
    goals = [
        f"Open http://127.0.0.1:{port}/launch in my browser.",
        'Save a text document called launch.txt that says "The launch is on Friday."',
        "Rename draft.txt to brief.txt and put it in the Planning folder.",
        "Make a 480 by 320 center crop of sky.png and save the resized image as banner.png.",
        "Show me launch.txt in a text viewer and then take me back to my browser.",
    ]
    browser = None
    def setup_browser():
        browser_proc = subprocess.Popen([str(tmp / "chromium"), "--new-window", f"http://127.0.0.1:{port}/launch"],
                         env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if not loaded.wait(8):
            raise RuntimeError("Fixture browser unavailable")
        for _ in range(120):
            w = active()
            if w.get("pid") == browser_proc.pid and "Freefall test page" in w.get("title", ""):
                return w["address"]
            time.sleep(0.05)
        raise RuntimeError("Fixture browser lost focus")

    if first > 2:
        (root / "launch.txt").write_text("The launch is on Friday.")
    passed = 0
    for i, goal in enumerate(goals):
        if i + 1 < first:
            continue
        deadline = time.monotonic() + 60
        idle = time.monotonic()
        cursor = None
        while time.monotonic() - idle < 4:
            if time.monotonic() > deadline:
                return passed
            pos = subprocess.check_output(["hyprctl", "cursorpos"])
            if pos != cursor:
                idle = time.monotonic()
                cursor = pos
            time.sleep(0.2)
        if i == 4 and first > 1:
            browser = setup_browser()
        print(goal, flush=True)
        start = time.monotonic()
        prefix = "/workflow --model " if mode == "gemini" else "/workflow "
        flags = ["--local-only"] if mode == "local" else ["--provider", "gemini"]
        proc = subprocess.Popen(["target/release/freefall", "run", prefix + goal, *flags],
                                env=env, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, text=True)
        viewer_seen = False
        while proc.poll() is None:
            if i == 4:
                w = active()
                viewer_seen |= w.get("class", "").lower() == "zenity" and w.get("title") == "launch.txt"
            time.sleep(0.02)
        output = proc.communicate()[0]
        elapsed = time.monotonic() - start
        print(output.strip(), flush=True)
        try:
            if i == 0:
                loaded.wait(3)
                for _ in range(40):
                    if "Freefall test page" in active().get("title", ""):
                        break
                    time.sleep(0.05)
                w = active()
                browser = w.get("address")
                ok = loaded.is_set() and "Freefall test page" in w.get("title", "")
            elif i == 1:
                ok = (root / "launch.txt").read_text() == "The launch is on Friday."
            elif i == 2:
                ok = not (root / "draft.txt").exists() and (root / "Planning/brief.txt").read_text() == "unchanged"
            elif i == 3:
                expected = Image.open(root / "sky.png").convert("RGB").crop((107, 0, 1259, 768)).resize((480, 320), Image.Resampling.BILINEAR)
                actual = Image.open(root / "banner.png").convert("RGB")
                ok = actual.size == expected.size and max(ImageStat.Stat(ImageChops.difference(expected, actual)).mean) < 2
            else:
                ok = viewer_seen and browser and active().get("address") == browser
        except OSError:
            ok = False
        route = next((line.split()[1] for line in output.splitlines()
                      if line.startswith("provider:") and len(line.split()) > 1), "unknown")
        expected = {"local": {"local"}, "gemini": {"gemini"}, "auto": {"local", "gemini"}}
        success = bool(ok and proc.returncode == 0 and "outcome:  Done(" in output
                       and route in expected[mode])
        passed += int(success)
        print(f"mode={mode} route={route} CLI {elapsed:.3f}s independent={ok} passed={success}", flush=True)
        if "Stopped(" in output or "429" in output or "RESOURCE_EXHAUSTED" in output:
            break
    return passed


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--first", type=int, choices=range(1, 6), default=1)
    parser.add_argument("--mode", choices=["auto", "local", "gemini"], default="auto",
                        help="auto uses Gemini on misses, local forbids model calls, gemini forces planning")
    args = parser.parse_args()
    first = args.first
    with tempfile.TemporaryDirectory() as folder, ThreadingHTTPServer(("127.0.0.1", 0), Page) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        tmp = Path(folder)
        try:
            score = benchmark(tmp, server.server_port, first, args.mode)
            print(f"{score}/{6-first}")
            raise SystemExit(int(score != 6-first))
        finally:
            for pid in tmp.glob("*.pid"):
                n = int(pid.read_text())
                try:
                    if f"XDG_DATA_HOME={folder}\0".encode() in Path(f"/proc/{n}/environ").read_bytes():
                        os.kill(n, 15)
                except ProcessLookupError:
                    pass
                except FileNotFoundError:
                    pass
            time.sleep(0.8)
