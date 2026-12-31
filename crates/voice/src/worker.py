"""Private stdin/stdout protocol. No microphone, network or audio files."""

import json
import struct
import sys
from pathlib import Path

import numpy as np

weights = Path(sys.argv[1]).resolve(strict=True)
cuda = sys.argv[2] == "cuda"
native = weights.parent.parent / "speech-cuda" / "native"
if cuda and (native / "_pywhispercpp.so").is_file():
    sys.path.insert(0, str(native))
from pywhispercpp.model import Model

model = Model(
    str(weights),
    context_params={"use_gpu": cuda, "gpu_device": 0},
    n_threads=8,
    language="en",
    no_context=True,
    print_progress=False,
    print_realtime=False,
    temperature_inc=0.0,
)
stream = sys.stdin.buffer
while header := stream.read(4):
    (size,) = struct.unpack("<I", header)
    if not 0 < size <= 32000 * 120 or size % 2:
        break
    data = stream.read(size)
    if len(data) != size:
        break
    audio = np.frombuffer(data, dtype="<i2").astype(np.float32) / 32768
    # Give short VAD windows enough context and silence to terminate partial words.
    context = min(1500, max(512, len(audio) // 320 + 96))
    segments = model.transcribe(
        np.pad(audio, (0, 4800)),
        audio_ctx=context,
        initial_prompt=(
            "Hey Freefall. Voice controls, video editing, subtitles, photos and games."
            if sys.argv[-1] == "handsfree"
            else "Desktop commands. Text documents, filenames, .txt, .png, .jpg."
        ),
    )
    print(json.dumps(" ".join(s.text.strip() for s in segments)), flush=True)
