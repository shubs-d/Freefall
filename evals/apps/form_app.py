#!/usr/bin/env python3
import json, sys, tkinter as tk

out_path = sys.argv[1]
ready_path = sys.argv[2] if len(sys.argv) > 2 else None

root = tk.Tk()
root.title("Registration Form")
root.geometry("1280x720+0+0")
root.configure(bg="#f8fafc")

tk.Label(root, text="Team Registration Form", font=("Sans", 24, "bold"), bg="#f8fafc", fg="#0f172a").place(x=80, y=30)

tk.Label(root, text="Name:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=120)
name_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
name_entry.place(x=220, y=115, width=600, height=44)

tk.Label(root, text="Email:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=200)
email_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
email_entry.place(x=220, y=195, width=600, height=44)

tk.Label(root, text="Role:", font=("Sans", 16), bg="#f8fafc", fg="#334155").place(x=80, y=285)
role_var = tk.StringVar(value="None")
role_buttons = {}

def select_role(r):
    role_var.set(r)
    for name, b in role_buttons.items():
        b.config(bg="#2563eb" if name == r else "#e2e8f0", fg="white" if name == r else "#0f172a")

for idx, r in enumerate(["Engineer", "Designer", "PM"]):
    b = tk.Button(
        root, text=r, command=lambda r=r: select_role(r),
        font=("Sans", 15, "bold"), bg="#e2e8f0", fg="#0f172a"
    )
    b.place(x=220 + idx * 190, y=278, width=165, height=48)
    role_buttons[r] = b

status_lbl = tk.Label(root, text="Ready", font=("Sans", 15, "bold"), bg="#f8fafc", fg="#64748b")
status_lbl.place(x=460, y=412)

def submit_form():
    data = {
        "name": name_entry.get().strip(),
        "email": email_entry.get().strip(),
        "role": role_var.get(),
    }
    with open(out_path, "w") as f:
        json.dump(data, f)
    status_lbl.config(text="Submitted!", fg="#15803d")

submit_btn = tk.Button(
    root, text="Submit Form", command=submit_form,
    font=("Sans", 16, "bold"), bg="#16a34a", fg="white"
)
submit_btn.place(x=220, y=400, width=210, height=54)

root.update()
root.focus_force()
if ready_path:
    with open(ready_path, "w") as f:
        f.write("ok")
root.mainloop()
