#!/usr/bin/env python3
import json, os, sys, tkinter as tk

work_dir = sys.argv[1]
out_path = sys.argv[2]
ready_path = sys.argv[3] if len(sys.argv) > 3 else None

root = tk.Tk()
root.title("Simple File Manager")
root.geometry("1280x720+0+0")
root.configure(bg="#f8fafc")

tk.Label(root, text="File Manager", font=("Sans", 24, "bold"), bg="#f8fafc", fg="#0f172a").place(x=80, y=30)

selected_var = tk.StringVar(value="")
status_lbl = tk.Label(root, text="Select a file to rename", font=("Sans", 15, "bold"), bg="#f8fafc", fg="#64748b")
status_lbl.place(x=80, y=540)

files_frame = tk.Frame(root, bg="#f8fafc")
files_frame.place(x=80, y=100, width=500, height=280)
file_buttons = {}

def refresh_files():
    for w in files_frame.winfo_children():
        w.destroy()
    file_buttons.clear()
    for idx, name in enumerate(sorted(os.listdir(work_dir))):
        b = tk.Button(
            files_frame, text=name, anchor="w", padx=14,
            command=lambda n=name: select_file(n),
            font=("Sans", 15), bg="white", fg="#0f172a", relief="solid", bd=1
        )
        b.place(x=0, y=idx * 68, width=440, height=54)
        file_buttons[name] = b

def select_file(name):
    selected_var.set(name)
    for n, b in file_buttons.items():
        b.config(bg="#2563eb" if n == name else "white", fg="white" if n == name else "#0f172a")
    status_lbl.config(text=f"Selected: {name}", fg="#0f172a")

tk.Label(root, text="New Name:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=410)
new_name_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
new_name_entry.place(x=220, y=405, width=420, height=44)

def do_rename():
    src = selected_var.get()
    dst = new_name_entry.get().strip()
    if not src or not dst:
        status_lbl.config(text="Select a file and enter a new name", fg="#b91c1c")
        return
    os.rename(os.path.join(work_dir, src), os.path.join(work_dir, dst))
    with open(out_path, "w") as f:
        json.dump({"renamed_from": src, "renamed_to": dst}, f)
    refresh_files()
    status_lbl.config(text=f"Renamed {src} -> {dst}", fg="#15803d")

rename_btn = tk.Button(
    root, text="Rename File", command=do_rename,
    font=("Sans", 16, "bold"), bg="#2563eb", fg="white"
)
rename_btn.place(x=660, y=403, width=200, height=48)

refresh_files()
root.update()
root.focus_force()
if ready_path:
    with open(ready_path, "w") as f:
        f.write("ok")
root.mainloop()
