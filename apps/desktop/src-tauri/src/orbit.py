"""Orbit Tap. A small reaction game with a separate pixel-only player."""

import random
import subprocess
import tkinter as tk

from PIL import Image

root = tk.Tk()
root.title("Freefall  /  Orbit Tap")
root.configure(bg="#081525")
board = tk.Canvas(root, width=660, height=540, bg="#081525", highlightthickness=0)
board.pack(expand=True)
ink, muted, aqua = "#eef5ff", "#93acc9", "#48e6d0"


def label(x, y, text, size, fill=ink, anchor="w"):
    return board.create_text(
        x, y, text=text, font=("Sans", size, "bold"), fill=fill, anchor=anchor
    )


label(38, 40, "ORBIT  /  TAP", 19)
label(38, 76, "PIXEL PLAYER     •     LOCAL", 10, aqua)
score = label(620, 40, "00   /   12", 19, aqua, "e")
status = label(620, 76, "READY", 10, muted, "e")
spots = [(113 + i * 145, 165 + j * 128) for i in range(4) for j in range(3)]


def circle(x, y, r, color, **kwargs):
    return board.create_oval(
        x - r, y - r, x + r, y + r, fill=color, outline="", **kwargs
    )


for x, y in spots:
    circle(x, y, 54, "#203850")
    circle(x, y, 52, "#102238")
    circle(x, y, 6, "#29425a")
label(38, 503, "Hit the coral signal before it disappears", 11, muted)
label(620, 503, "ESC   Exit", 11, muted, "e")
hits = turns = 0
last = None


def next_round():
    global turns, last
    board.delete("signal")
    board.delete("ping")
    if turns == 12:
        board.itemconfigure(status, text="ROUND COMPLETE")
        print(hits, flush=True)
        root.after(1600, root.destroy)
        return
    turns += 1
    last = random.choice([s for s in spots if s != last])
    x, y = last
    circle(x, y, 47, "#823944", tags="signal")
    circle(x, y, 40, "#ff654f", tags="signal")
    circle(x - 12, y - 8, 5, "#221433", tags="signal")
    circle(x + 12, y - 8, 5, "#221433", tags="signal")
    board.create_arc(
        x - 12,
        y - 3,
        x + 12,
        y + 16,
        start=200,
        extent=140,
        style="arc",
        width=3,
        outline=ink,
        tags="signal",
    )
    board.itemconfigure(status, text=f"SIGNAL    {turns:02}")
    root.after(930, next_round)


def hit(event):
    global hits
    if not any(
        "signal" in board.gettags(i)
        for i in board.find_overlapping(event.x, event.y, event.x, event.y)
    ):
        return
    board.delete("signal")
    hits += 1
    board.itemconfigure(score, text=f"{hits:02}   /   12")
    circle(event.x, event.y, 29, aqua, tags="ping")
    board.create_text(
        event.x,
        event.y,
        text="+1",
        font=("Sans", 14, "bold"),
        fill="#091426",
        tags="ping",
    )


def player():
    # Read only this X11 drawable. Never capture another application or send global input.
    try:
        pixels = subprocess.check_output(
            [
                "magick",
                "import",
                "-silent",
                "-window",
                str(board.winfo_id()),
                "-resize",
                "132x108!",
                "-depth",
                "8",
                "rgb:-",
            ],
            timeout=1,
            stderr=subprocess.DEVNULL,
        )
        frame = Image.frombytes("RGB", (132, 108), pixels)
        points = [
            (i % 132, i // 132)
            for i, (r, g, b) in enumerate(frame.get_flattened_data())
            if r > 228 and 68 < g < 131 and b < 112
        ]
        if len(points) > 45:
            x, y = [round((sum(axis) / len(points) + 0.5) * 5) for axis in zip(*points)]
            board.event_generate("<ButtonPress-1>", x=x, y=y)
            board.event_generate("<ButtonRelease-1>", x=x, y=y)
    except (OSError, ValueError, subprocess.SubprocessError):
        pass
    root.after(230, player)


board.bind("<Button-1>", hit)
root.bind("<Escape>", lambda _: root.destroy())
root.after(850, next_round)
root.after(1100, player)
root.mainloop()
