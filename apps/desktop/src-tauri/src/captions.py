"""Decode a local voice track into a temporary SubRip file."""

import sys
from pathlib import Path

import numpy as np

data = Path(sys.argv[1])
cuda = sys.argv[2] == "cuda"
if cuda:
    sys.path.insert(0, str(data / "speech-cuda/native"))
from pywhispercpp.model import Model


def stamp(t):
    return f"{t // 360000:02}:{t // 6000 % 60:02}:{t // 100 % 60:02},{t % 100 * 10:03}"


model = Model(
    str(data / "models/ggml-small.en-q5_1.bin"),
    context_params={"use_gpu": cuda},
    n_threads=2,
    language="en",
    print_progress=False,
    print_realtime=False,
)
audio = np.frombuffer(sys.stdin.buffer.read(), dtype="<i2").astype(np.float32) / 32768
if not len(audio) or np.max(np.abs(audio)) < 0.006:
    raise ValueError("Silent video")
for i, s in enumerate(model.transcribe(audio, max_len=44, split_on_word=True), 1):
    text = s.text.strip().replace("\n", " ").replace("{", "").replace("}", "")
    if text and not text.startswith("["):
        print(f"{i}\n{stamp(s.t0)} --> {stamp(s.t1)}\n{text}\n")
