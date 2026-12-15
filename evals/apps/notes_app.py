#!/usr/bin/env python3
import json, sys, tkinter as tk

out_path = sys.argv[1]
ready_path = sys.argv[2] if len(sys.argv) > 2 else None

root = tk.Tk()
root.title("Freefall Notes")
root.geometry("1280x720+0+0")
root.configure(bg="#f8fafc")

tk.Label(root, text="Freefall Notes", font=("Sans", 24, "bold"), bg="#f8fafc", fg="#0f172a").place(x=80, y=30)

tk.Label(root, text="Title:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=110)
title_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
title_entry.place(x=200, y=105, width=700, height=44)

tk.Label(root, text="Body:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=180)
body_text = tk.Text(root, font=("Sans", 15), bg="white", fg="#0f172a", relief="solid", bd=1)
body_text.place(x=200, y=180, width=700, height=300)

status_lbl = tk.Label(root, text="Unsaved", font=("Sans", 15, "bold"), bg="#f8fafc", fg="#64748b")
status_lbl.place(x=420, y=522)

def save_note(_event=None):
    data = {
        "title": title_entry.get().strip(),
        "body": body_text.get("1.0", "end-1c").strip(),
    }
    with open(out_path, "w") as f:
        json.dump(data, f)
    status_lbl.config(text="Saved!", fg="#15803d")

save_btn = tk.Button(
    root, text="Save Note", command=save_note,
    font=("Sans", 16, "bold"), bg="#2563eb", fg="white", activebackground="#1d4ed8"
)
save_btn.place(x=200, y=510, width=190, height=54)
root.bind("<Control-s>", save_note)
root.bind("<Control-S>", save_note)

root.update()
root.focus_force()
if ready_path:
    with open(ready_path, "w") as f:
        f.write("ok")
root.mainloop()
