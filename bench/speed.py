#!/usr/bin/env python3
"""How long the model takes to choose a step, for a small and a crowded screen.

It talks to the model process directly and touches nothing on the screen.
usage: speed.py MODEL.gguf [BRAIN]
"""
import json, re, subprocess, sys, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
brain = sys.argv[2] if len(sys.argv) > 2 else ROOT / "target/release/berkelium-brain"
raw = lambda f, start, end: re.search(re.escape(start) + r"(.*?)" + re.escape(end), (ROOT / f).read_text(), re.S)[1]
SYSTEM = raw("crates/core/src/prompt.rs", 'SYSTEM: &str = r#"', '"#;')
GRAMMAR = raw("crates/core/src/action.rs", 'GRAMMAR: &str = r#"', '"#;')

def user(goal, controls, history="none"):
    rows = "".join(f'{i} row "report-{i * 37 % 911}.pdf · {i} KB · Yesterday at 10:{i % 60:02}"\n' for i in range(1, controls + 1))
    return (f"Goal: {goal}\n\n--- screen starts ---\nApp: Finder\nWindow: Downloads\nMenus: File, Edit, View, Go, Window, Help\n{rows}"
            f"--- screen ends ---\nFinder is already open and in front.\n\nSteps so far:\n{history}\n\nThe goal, from the person you work for: {goal}\n"
            "If the screen already shows the answer or the finished result, use done. Otherwise choose the next step.")

t = time.time()
p = subprocess.Popen([brain, sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
p.stdout.readline()
print(f"load {time.time() - t:.1f} s")
for name, goal, n, h in [("small, first", "Make a new folder", 15, "none"), ("small, again", "Make a new folder", 15, "1. Chose File > New Folder"),
                         ("crowded, first", "Make a new folder", 260, "none"), ("crowded, again", "Make a new folder", 260, "1. Chose File > New Folder"), ("chat, crowded", "hi", 260, "none")]:
    p.stdin.write(json.dumps({"system": SYSTEM, "user": user(goal, n, h), "grammar": GRAMMAR, "max_tokens": 700}) + "\n"); p.stdin.flush()
    r = json.loads(p.stdout.readline())
    print(f"{name:<15} {r['millis'] / 1000:5.1f} s  read {r['prompt_tokens'] - r['reused_tokens']:>5} of {r['prompt_tokens']:>5}  wrote {r['output_tokens']:>3}  {(r.get('text') or r.get('error'))[:230]}", flush=True)
p.stdin.close(); p.wait()
