"""Voice Mode wake gate, media intent routing and versioned local edits."""

import json
import os
import queue
import re
import subprocess as sp
import sys
import tempfile
import threading
import time
from pathlib import Path

DATA = Path(sys.argv[1])
SPEECH = DATA / "speech-env/bin/python"
CUDA = sys.argv[2]
VIDEO = {".mp4", ".mov", ".mkv", ".webm"}
PHOTO = {".jpg", ".jpeg", ".png"}
WORDS = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
]
messages = queue.Queue()
cancel = threading.Event()
closing = threading.Event()
preview = None
preview_path = None
history = []
previous = None
awake_until = 0


def emit(kind, text):
    print(json.dumps([kind, text]), flush=True)


def terminate(p):
    if p and p.poll() is None:
        p.terminate()
        try:
            p.wait(1)
        except sp.TimeoutExpired:
            p.kill()
            p.wait()


def run(args, data=None, cwd=None, timeout=90):
    if cancel.is_set():
        raise InterruptedError()
    with sp.Popen(args, cwd=cwd, stdin=sp.PIPE, stdout=sp.PIPE, stderr=sp.PIPE) as p:
        deadline = time.monotonic() + timeout
        while True:
            try:
                out, err = p.communicate(data, timeout=0.1)
                break
            except sp.TimeoutExpired:
                data = None
                if cancel.is_set() or time.monotonic() > deadline:
                    terminate(p)
                    if cancel.is_set():
                        raise InterruptedError()
                    raise ValueError("Operation timed out")
        if cancel.is_set():
            raise InterruptedError()
        if p.returncode:
            print(err[-500:].decode(errors="replace"), file=sys.stderr)
            raise ValueError(f"{Path(args[0]).name} failed")
        return out


def show(path):
    global preview, preview_path
    image = path.suffix.lower() in PHOTO
    if image and preview_path == path and preview and preview.poll() is None:
        return
    terminate(preview)
    preview_path = None
    # Mute previews so recorded speech cannot issue commands.
    preview = sp.Popen(
        [
            "mpv",
            "--load-scripts=no",
            "--access-references=no",
            "--no-config",
            "--no-terminal",
            "--no-audio",
            "--no-sub-auto",
            "--image-display-duration=inf",
            "--autofit=780x520",
            "--title=Freefall Preview",
            "--",
            str(path),
        ],
        stdin=sp.DEVNULL,
        stdout=sp.DEVNULL,
    )
    if image:
        # Wait for this viewer to appear before starting an edit on Hyprland.
        deadline = time.monotonic() + 5
        while preview.poll() is None:
            if not os.environ.get("HYPRLAND_INSTANCE_SIGNATURE"):
                break
            clients = json.loads(run(["hyprctl", "clients", "-j"], timeout=2))
            if any(w.get("pid") == preview.pid and w.get("mapped") for w in clients):
                break
            if time.monotonic() >= deadline:
                terminate(preview)
                raise ValueError(f"Could not display {path.name}")
            if cancel.wait(0.08):
                raise InterruptedError()
        if preview.poll() is not None:
            raise ValueError(f"Could not display {path.name}")
        preview_path = path
    else:
        time.sleep(0.15)
    if preview.poll() not in (None, 0):
        emit("notice", "Preview unavailable · " + path.name)
    else:
        emit("notice", "Preview · " + path.name)


def source(kind, key):
    if key:
        key = key.strip('"“”‘’').strip()
        if not key:
            raise ValueError("Speak the filename")
    suffixes = VIDEO if kind == "video" else PHOTO
    folders = (
        ["Videos", "Downloads", "Desktop"]
        if kind == "video"
        else ["Pictures", "Downloads", "Desktop"]
    )
    paths = [DATA / "workflows", *[Path.home() / f for f in folders]]
    if not key:
        paths = paths[:2]
    matches = []
    for folder in paths:
        if not folder.is_dir():
            continue
        for p in folder.iterdir():
            if p.suffix.lower() not in suffixes or p.is_symlink() or not p.is_file():
                continue
            if key and key not in (p.name.lower(), p.stem.lower()):
                continue
            if not key and p.stem.endswith("-cutout"):
                continue
            matches.append(p)
            if len(matches) > 1:
                break
        if not key and matches:
            break
    if len(matches) != 1:
        raise ValueError(
            f"Name a single {kind}, for example Open the {kind} called launch"
        )
    return matches[0]


def cutout(src, target):
    from PIL import Image, ImageChops

    emit("progress", "Vulkan · isolating foreground")
    folder = DATA / "cutout-env"
    with Image.open(src) as img:
        if img.width * img.height > 16000000:
            raise ValueError("Choose an image under 16 MP")
        image = img.convert("RGBA")
    mask = run(
        [folder / "bin/python", "-I", "-c", os.environ["FF_SEGMENT"]],
        image.resize((320, 320)).tobytes(),
        folder,
        20,
    )
    if min(mask) > 55 or max(mask) < 200:
        raise ValueError("No distinct subject")
    mask = Image.frombytes("L", (320, 320), mask).resize(image.size)
    image.putalpha(ImageChops.multiply(image.getchannel("A"), mask))
    image.save(target)


def video(src, edit, target):
    base = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "2",
        "-filter_threads",
        "1",
        "-protocol_whitelist",
        "file,pipe",
    ]
    seconds = float(
        run(
            [
                "ffprobe",
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
                src,
            ],
            timeout=8,
        )
    )
    if not 0 < seconds <= 120:
        raise ValueError("Choose a clip of up to two minutes")
    filters = []
    args = []
    if edit.startswith("trim "):
        n = int(edit.split()[1])
        if not 0 < n < seconds - 0.1:
            raise ValueError("Trim is longer than the clip")
        args = ["-ss", str(n)]
    elif edit == "vertical":
        filters = [
            "crop=w='trunc(min(iw,ih*9/16)/2)*2':h='trunc(min(ih,iw*16/9)/2)*2'",
            "scale=1080:1920",
            "setsar=1",
        ]
    elif edit == "square":
        filters = ["crop='min(iw,ih)':'min(iw,ih)'", "scale=1080:1080", "setsar=1"]
    elif edit == "fade":
        filters = ["fade=in:d=0.35", f"fade=out:st={max(0, seconds - 0.5)}:d=0.5"]
    elif edit == "subtitles":
        emit("progress", "Local Whisper · transcribing audio")
        pcm = run(
            base
            + [
                "-i",
                src,
                "-t",
                "120",
                "-vn",
                "-ar",
                "16000",
                "-ac",
                "1",
                "-f",
                "s16le",
                "pipe:1",
            ]
        )
        srt = run([SPEECH, "-I", "-c", os.environ["FF_CAPTIONS"], DATA, CUDA], pcm)
        if b"-->" not in srt:
            raise ValueError("No speech detected")
        (target.parent / "track.srt").write_bytes(srt)
        filters = ["subtitles=track.srt"]
    elif edit == "export":
        filters = ["scale='if(gt(iw,ih),1920,1080)':-2", "setsar=1"]
    elif edit != "mute":
        raise ValueError("Unknown edit")
    args = (
        base
        + args
        + [
            "-i",
            src,
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-t",
            "120",
            "-pix_fmt",
            "yuv420p",
        ]
    )
    if filters:
        args += ["-vf", ",".join(filters)]
    args += ["-an"] if edit == "mute" else ["-c:a", "aac"]
    try:
        emit("progress", "Encoding · NVIDIA NVENC")
        run(
            args + ["-c:v", "h264_nvenc", "-preset", "p3", "-cq", "19", target],
            cwd=target.parent,
        )
        emit("notice", "Encoded with NVENC")
    except ValueError:
        emit("progress", "NVENC unavailable · CPU encode")
        run(
            args
            + ["-y", "-c:v", "libx264", "-threads", "2", "-preset", "veryfast", target],
            cwd=target.parent,
        )


def render(src, edit):
    folder = DATA / "exports"
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder) as work:
        path = Path(work) / ("image.png" if edit == "cutout" else "video.mp4")
        if edit == "cutout":
            emit("progress", "Original · " + src.name)
            show(src)
            cutout(src, path)
        else:
            if src.suffix.lower() not in VIDEO:
                raise ValueError("Open a video first")
            video(src, edit, path)
        if cancel.is_set():
            raise InterruptedError()
        dest = folder / f"{edit.replace(' ', '-')}-{time.time_ns()}{path.suffix}"
        os.link(path, dest)
    history.append(dest)
    show(dest)
    return str(dest)


def media_intent(text):
    """Extract action and arguments from speech without binding them to a demo."""
    words = set(text.split())
    if words & {"undo", "revert"} or re.fullmatch(
        r"(?:go |take me )?back(?: one (?:step|edit))?|(?:restore |show )?(?:the )?previous (?:edit|version)",
        text,
    ):
        return "undo"
    if words & {"retry", "redo"} or re.fullmatch(
        r"(?:try|do|run|repeat)(?: it| that| the last edit)?(?: again)?", text
    ):
        return "retry"
    if words & {"play", "start", "launch", "open"} and words & {
        "game",
        "orbit",
        "mole",
        "moles",
    }:
        return "game"
    if words & {"activity", "log"} and words & {"show", "view", "open", "display"}:
        return "activity"
    if words & {"background", "bg"} and words & {
        "remove",
        "erase",
        "delete",
        "cut",
        "isolate",
        "transparent",
    }:
        return "cutout"
    if words & {"open", "load", "show", "preview", "play", "display", "select"}:
        if re.search(r"\.(?:jpe?g|png|mp4|webm|mov|mkv)$", text):
            return "source"
        if words & {"exports", "files"} or {"file", "manager"} <= words:
            return "files"
        if words & {"picture", "photo", "image", "video", "clip", "movie"}:
            return "source"
        if words & {"it", "result", "output", "edit"} or "preview" in words:
            return "preview"
    if words & {"trim", "remove", "cut", "skip"} and words & {
        "second",
        "seconds",
        "sec",
    }:
        return "trim"
    if words & {"vertical", "portrait"} or "9:16" in text:
        return "vertical"
    if "square" in words or "1:1" in text:
        return "square"
    if words & {"subtitles", "subtitle", "captions", "caption", "subtitling"}:
        return "subtitles"
    if words & {"fade", "fades"}:
        return "fade"
    if "mute" in words or ("audio" in words and words & {"remove", "strip", "silence"}):
        return "mute"
    if words & {"export", "render"} or (
        "save" in words and words & {"clip", "video", "it", "result"}
    ):
        return "export"
    return None


def media_name(text):
    named = re.search(r"\b(?:called|named)\s+(.+)$", text)
    if named:
        return named[1]
    object_name = re.search(
        r"\b(?:from|of|open|show|load|select|display|preview|play)\s+(?:me\s+)?(.+)$",
        text,
    )
    if not object_name:
        return None
    key = re.sub(r"^(?:the|my|this|that|a|an)\s+", "", object_name[1])
    nouns = r"(?:edited |current )?(?:photo|image|picture|video|movie|clip|it|result|output|edit)"
    key = re.sub(rf"^{nouns}(?:\s+|$)|\s+{nouns}$", "", key).strip()
    return key or None


def execute(text):
    global previous
    intent = media_intent(text)
    if intent == "files":
        folder = DATA / "exports"
        folder.mkdir(parents=True, exist_ok=True)
        sp.Popen(["xdg-open", folder], stdin=sp.DEVNULL, stdout=sp.DEVNULL)
        return "Opened exports"
    workspace = re.fullmatch(r"(?:switch to )?workspace (\w+)", text)
    if workspace:
        value = workspace[1]
        if value in WORDS:
            value = str(WORDS.index(value))
        if value not in {str(i) for i in range(1, 11)}:
            raise ValueError("Choose workspace one to ten")
        run(
            ["hyprctl", "dispatch", "hl.dsp.focus({ workspace = " + value + " })"],
            timeout=3,
        )
        if json.loads(run(["hyprctl", "activeworkspace", "-j"], timeout=3))[
            "id"
        ] != int(value):
            raise ValueError("Workspace switch unverified")
        return "Workspace " + value
    if intent == "undo":
        if len(history) < 2:
            raise ValueError("Nothing to undo")
        history.pop()
        show(history[-1])
        return "Previous version restored"
    if intent == "retry":
        if previous is None:
            raise ValueError("No edit to retry")
        src, edit = previous
        return render(src, edit)
    if intent == "game":
        terminate(preview)
        emit("progress", "Orbit Tap · tracking the coral target")
        result = (
            run([sys.executable, "-I", "-c", os.environ["FF_ORBIT"]], timeout=30)
            .decode()
            .strip()
        )
        if not result.isdigit():
            return "Game closed"
        return f"Orbit Tap · {result} of 12 targets"
    if intent == "activity":
        terminate(preview)
        return "Activity visible"
    if intent == "preview":
        if not history:
            raise ValueError("Open a file first")
        show(history[-1])
        return history[-1].name
    if intent == "source":
        kind = (
            "video"
            if re.search(r"\b(video|clip|movie)\b|\.(mp4|mov|mkv|webm)$", text)
            else "photo"
        )
        key = media_name(text)
        if (
            not key
            and history
            and re.search(r"\b(edited|current|result|output)\b", text)
        ):
            show(history[-1])
            return history[-1].name
        src = source(kind, key)
        history[:] = [src]
        previous = None
        show(src)
        return "Opened " + src.name
    edit = intent
    if intent == "cutout":
        key = media_name(text)
        if key or not history or history[-1].suffix.lower() not in PHOTO:
            history[:] = [source("photo", key)]
    elif intent == "trim":
        duration = re.search(r"\b(\w+)\s+(?:seconds?|sec)\b", text)
        if not duration or re.search(r"\b(last|end|final)\b", text):
            raise ValueError("Specify the number of seconds to trim from the start")
        number = duration[1]
        if number in WORDS:
            number = str(WORDS.index(number))
        if not number.isdecimal() or len(number) > 3:
            raise ValueError("Specify a whole number of seconds")
        edit = "trim " + number
    if not edit:
        raise ValueError("Please clarify the action")
    if not history:
        raise ValueError("Open a video first")
    previous = (history[-1], edit)
    return render(*previous)


def receive():
    try:
        for line in sys.stdin:
            original = json.loads(line).strip()
            text = original.lower().strip(" .!?,")
            if text in (
                "stop",
                "cancel",
                "stop now",
                "stop the game",
                "hey freefall stop",
            ):
                cancel.set()
                messages.put("!stop")
            else:
                messages.put(original)
    finally:
        closing.set()
        cancel.set()
        messages.put(None)


def session():
    global awake_until
    threading.Thread(target=receive, daemon=True).start()
    emit("sleep", "Say Hey Freefall")
    while not closing.is_set():
        try:
            text = messages.get(
                timeout=max(0.01, awake_until - time.monotonic())
                if awake_until
                else None
            )
        except queue.Empty:
            awake_until = 0
            emit("sleep", "Say Hey Freefall")
            continue
        if text is None:
            break
        if text == "!stop":
            terminate(preview)
            awake_until = 0
            emit("stop", "Stopped · say Hey Freefall")
            cancel.clear()
            continue
        if cancel.is_set():
            continue
        wake = re.match(r"^hey[, ]+free ?fall\b[\s,.!?]*", text, re.I)
        if wake:
            text = text[wake.end() :]
        elif time.monotonic() > awake_until:
            continue
        # Keep punctuation and case for URLs, file paths and desktop dictation.
        original = text
        text = " ".join(text.lower().strip(' “”".!?').split())
        text = re.sub(r"^(?:(?:could|can|would) you )?(?:please,? )?", "", text)
        text = re.sub(r",? please$", "", text)
        if text in ("go to sleep", "stop listening"):
            awake_until = 0
            emit("sleep", "Say Hey Freefall")
            terminate(preview)
            continue
        awake_until = time.monotonic() + 90
        if not text:
            emit("awake", "Listening for a command")
            continue
        if os.environ.get("FF_SCOPED") == "1":
            emit("agent", original)
            continue
        if re.search(r"\b(?:never|not|don.t|cancel)\b", text):
            emit("notice", "No action taken")
            continue
        if not media_intent(text) and not re.fullmatch(
            r"(?:switch to )?workspace \w+", text
        ):
            if re.search(
                r"\b(background|cutout|subtitle|subtitles|trim|orbit)\b", text
            ):
                emit("error", "Please clarify the edit or name the file")
            else:
                emit("agent", original)
            continue
        emit("start", text)
        try:
            result = execute(text)
            if not cancel.is_set():
                emit("done", result)
        except InterruptedError:
            pass
        except (
            OSError,
            ValueError,
            ImportError,
            KeyError,
            sp.SubprocessError,
        ) as error:
            if cancel.is_set():
                continue
            emit("error", str(error))
        awake_until = time.monotonic() + 90


if __name__ == "__main__":
    try:
        session()
    finally:
        terminate(preview)
