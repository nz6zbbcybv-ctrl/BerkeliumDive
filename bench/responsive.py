#!/usr/bin/env python3
"""Times what a person waits for: a greeting, Stop, and the first step.

Runs the worker without its window. Every task is stopped before it could act.
Uses a temporary home folder, so your history and settings are left alone.
usage: responsive.py [WORKER] [MODEL]
"""
import json, os, subprocess, sys, tempfile, time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
worker = sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/release/berkelium"
home = Path(tempfile.mkdtemp(prefix="berkelium-home-"))
for d in (".ollama", ".lmstudio"):
    if (Path.home() / d).exists(): (home / d).symlink_to(Path.home() / d)
p = subprocess.Popen([worker, "serve"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, env={**os.environ, "HOME": str(home)})
def send(cmd, **more): p.stdin.write(json.dumps({"cmd": cmd, **more}) + "\n"); p.stdin.flush()
def until(*names):
    for line in p.stdout:
        e = json.loads(line)
        if e["event"] in names: return e
    sys.exit("The worker stopped.")
def timed(label, limit, e, t):
    s = time.time() - t
    ok = s <= limit
    print(f"{'PASS' if ok else 'FAIL'}  {label:<34} {s:6.2f} s  (at most {limit})  {e.get('message') or e.get('why') or e.get('outcome') or ''}", flush=True)
    return ok

good = []
try:
    send("status"); until("status")
    if len(sys.argv) > 2: send("choose_model", path=sys.argv[2])
    t = time.time(); send("start", goal="hi"); good.append(timed("greeting, model not loaded", 0.5, until("finished"), t))
    t = time.time(); send("start", goal="What does this window show?"); until("thinking"); time.sleep(0.5)
    t = time.time(); send("stop"); e = until("finished"); good.append(timed("stop while loading", 1, e, t) and e["outcome"] == "stopped")
    # Let it finish loading. Finishing "warm" is not announced, so wait a fair time.
    send("warm"); time.sleep(20)
    send("start", goal="What does this window show?"); until("thinking"); time.sleep(0.4)
    t = time.time(); send("stop"); e = until("finished"); good.append(timed("stop while thinking", 3, e, t) and e["outcome"] == "stopped")
    goal = "Which app is in front?"
    t = time.time(); send("start", goal=goal); e = until("finished"); cold = time.time() - t
    print(f"      a question, asked cold             {cold:6.2f} s  {e.get('message', '')}")
    goal = "What is the name of the app in front?"
    send("hint", goal=goal[:15]); time.sleep(0.2); send("hint", goal=goal); time.sleep(3)
    t = time.time(); send("start", goal=goal); good.append(timed("a question, thought about early", 0.5, until("finished"), t))
    send("hint", goal="Close every window"); time.sleep(0.3)
    t = time.time(); send("start", goal="hello"); good.append(timed("changing your mind", 1, until("finished"), t))
    send("start", goal="Describe this window in detail"); until("thinking")
    time.sleep(1.5); t = time.time(); send("stop"); good.append(timed("stop again, later", 3, until("finished"), t))
finally:
    p.stdin.close(); p.wait(timeout=20)
print(f"{sum(good)} of {len(good)}")
sys.exit(not all(good))
