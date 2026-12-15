#!/usr/bin/env python3
import json, sys, tkinter as tk

out_path = sys.argv[1]
ready_path = sys.argv[2] if len(sys.argv) > 2 else None

root = tk.Tk()
root.title("Local Search")
root.geometry("1280x720+0+0")
root.configure(bg="#f8fafc")

tk.Label(root, text="Freefall Local Search", font=("Sans", 24, "bold"), bg="#f8fafc", fg="#0f172a").place(x=80, y=30)

query_entry = tk.Entry(root, font=("Sans", 16), bg="white", fg="#0f172a", relief="solid", bd=1)
query_entry.place(x=80, y=105, width=680, height=48)

status_lbl = tk.Label(root, text="Enter a search query", font=("Sans", 15, "bold"), bg="#f8fafc", fg="#64748b")
status_lbl.place(x=80, y=170)

results_frame = tk.Frame(root, bg="#f8fafc")
results_frame.place(x=80, y=220, width=900, height=400)

def open_result(idx, title):
    with open(out_path, "w") as f:
        json.dump({"query": query_entry.get().strip(), "opened_index": idx, "title": title}, f)
    status_lbl.config(text=f"Opened result #{idx}: {title}", fg="#15803d")

def run_search(_event=None):
    q = query_entry.get().strip() or "topic"
    for w in results_frame.winfo_children():
        w.destroy()
    titles = [
        f"1. Overview of {q}",
        f"2. Getting Started with {q}",
        f"3. {q} Architecture & Benchmarks",
        f"4. {q} FAQ and Troubleshooting",
    ]
    for i, t in enumerate(titles, start=1):
        btn = tk.Button(
            results_frame, text=t, anchor="w", padx=16,
            command=lambda i=i, t=t: open_result(i, t),
            font=("Sans", 15), bg="white", fg="#1d4ed8", relief="solid", bd=1
        )
        btn.place(x=0, y=(i - 1) * 80, width=820, height=62)
    status_lbl.config(text=f"4 results for '{q}'", fg="#0f172a")

search_btn = tk.Button(
    root, text="Search", command=run_search,
    font=("Sans", 16, "bold"), bg="#2563eb", fg="white"
)
search_btn.place(x=780, y=105, width=160, height=48)
query_entry.bind("<Return>", run_search)

root.update()
root.focus_force()
if ready_path:
    with open(ready_path, "w") as f:
        f.write("ok")
root.mainloop()
