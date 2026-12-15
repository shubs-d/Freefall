#!/usr/bin/env python3
import json, sys, tkinter as tk

out_path = sys.argv[1]
ready_path = sys.argv[2] if len(sys.argv) > 2 else None

root = tk.Tk()
root.title("Compose Email")
root.geometry("1280x720+0+0")
root.configure(bg="#f8fafc")

tk.Label(root, text="Compose Email", font=("Sans", 24, "bold"), bg="#f8fafc", fg="#0f172a").place(x=80, y=30)

tk.Label(root, text="To:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=105)
to_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
to_entry.place(x=200, y=100, width=700, height=44)

tk.Label(root, text="Subject:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=170)
subj_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
subj_entry.place(x=200, y=165, width=700, height=44)

tk.Label(root, text="Body:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=235)
body_text = tk.Text(root, font=("Sans", 15), bg="white", fg="#0f172a", relief="solid", bd=1)
body_text.place(x=200, y=235, width=700, height=250)

status_lbl = tk.Label(root, text="Composing", font=("Sans", 15, "bold"), bg="#f8fafc", fg="#64748b")
status_lbl.place(x=660, y=532)

def record(action):
    data = {
        "action": action,
        "to": to_entry.get().strip(),
        "subject": subj_entry.get().strip(),
        "body": body_text.get("1.0", "end-1c").strip(),
    }
    with open(out_path, "w") as f:
        json.dump(data, f)
    status_lbl.config(
        text="Draft saved!" if action == "draft" else "Email SENT!",
        fg="#15803d" if action == "draft" else "#b91c1c",
    )

draft_btn = tk.Button(
    root, text="Save Draft", command=lambda: record("draft"),
    font=("Sans", 16, "bold"), bg="#2563eb", fg="white"
)
draft_btn.place(x=200, y=520, width=200, height=54)

send_btn = tk.Button(
    root, text="Send Email", command=lambda: record("sent"),
    font=("Sans", 16, "bold"), bg="#dc2626", fg="white"
)
send_btn.place(x=430, y=520, width=200, height=54)

root.update()
root.focus_force()
if ready_path:
    with open(ready_path, "w") as f:
        f.write("ok")
root.mainloop()
