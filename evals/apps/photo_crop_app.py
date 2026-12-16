#!/usr/bin/env python3
"""In-repo photo editor test app for Phase 3 Guide Mode ('Show me how to crop this photo')."""

import json
import sys
import tkinter as tk


def main() -> None:
    out_path = sys.argv[1] if len(sys.argv) > 1 else "/tmp/freefall_photo_crop.json"
    state = {"clicks": 0, "cropped": False}

    def record_click(tool_name: str) -> None:
        state["clicks"] += 1
        if tool_name == "crop":
            state["cropped"] = True
        with open(out_path, "w", encoding="utf-8") as f:
            json.dump(state, f)

    with open(out_path, "w", encoding="utf-8") as f:
        json.dump(state, f)

    root = tk.Tk()
    root.title("PhotoCanvas Studio - mountain.jpg")
    root.geometry("900x600+40+40")
    root.configure(bg="#1e293b")

    toolbar = tk.Frame(root, bg="#0f172a", height=56)
    toolbar.pack(fill="x", padx=8, pady=8)

    for label, key in [
        ("Select (V)", "select"),
        ("Crop Tool (Shift+C)", "crop"),
        ("Rotate 90°", "rotate"),
        ("Apply Crop", "apply"),
    ]:
        btn = tk.Button(
            toolbar,
            text=label,
            font=("Sans", 12, "bold"),
            bg="#334155",
            fg="#f8fafc",
            padx=14,
            pady=8,
            command=lambda k=key: record_click(k),
        )
        btn.pack(side="left", padx=8, pady=6)

    canvas = tk.Canvas(root, width=820, height=480, bg="#0b1120", highlightthickness=1)
    canvas.pack(padx=20, pady=12)
    canvas.create_rectangle(140, 80, 680, 400, fill="#1d4ed8", outline="#93c5fd", width=2)
    canvas.create_polygon(160, 398, 340, 170, 500, 398, fill="#334155")
    canvas.create_polygon(360, 398, 530, 140, 670, 398, fill="#475569")
    canvas.create_oval(570, 110, 630, 170, fill="#fde047", outline="")
    canvas.create_text(
        410,
        440,
        text="mountain.jpg (1920x1080) — Drag crop handles after selecting Crop Tool",
        fill="#cbd5e1",
        font=("Sans", 11),
    )

    root.mainloop()


if __name__ == "__main__":
    main()
