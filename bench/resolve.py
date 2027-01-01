#!/usr/bin/env python3
"""Has Berkelium Dive edit a video in DaVinci Resolve, one request at a time.
   resolve.py LOG STEP...      Each STEP is a request in plain words.

It runs only while Resolve is in front, and ends the moment another project is
open or the person is back. Nobody is there to answer, so questions count as no."""
import json, os, subprocess, sys, threading, time
from pathlib import Path
ROOT = Path(__file__).resolve().parent.parent
UP = os.environ.get("UP")
ID, MINE = "com.blackmagic-design.DaVinciResolveLite", "Berkelium Dive test"
def sh(*a): return subprocess.run(a, capture_output=True, text=True).stdout.strip()
def events(s): return sh("osascript", "-e", f'tell application "System Events" to {s}')
def front(): return events("get bundle identifier of first process whose frontmost is true")
def titles(): return events('get name of every window of (first process whose bundle identifier is "%s")' % ID)
def other():
    """The name of the project that is open, if it isn't ours. The main window is the largest and is named after it."""
    out = sh("osascript", "-e", 'tell application "System Events" to tell (first process whose bundle identifier is "%s")' % ID, "-e", 'set o to ""', "-e", "repeat with w in windows", "-e", "set s to size of w", "-e", "set o to o & (item 1 of s) * (item 2 of s) & tab & (name of w) & linefeed", "-e", "end repeat", "-e", "return o", "-e", "end tell")
    rows = [(float(a), b) for a, _, b in (l.partition("\t") for l in out.splitlines()) if a.replace(".", "").replace("E+", "").isdigit()]
    if rows and max(rows)[0] > 1_500_000 and max(rows)[1] not in (MINE, "missing value", "", "Window") and max(rows)[1].strip(): return max(rows)[1]
log = open(sys.argv[1], "a")
def say(**k): k["at"] = time.time(); log.write(json.dumps(k) + "\n"); log.flush(); print({a: b for a, b in k.items() if a != "at"}, flush=True)
env = dict(os.environ, BERKELIUM_EYES="1", BERKELIUM_MODE=os.environ.get("BERKELIUM_MODE", "full"))
for goal in sys.argv[2:]:
    sh("open", "-b", ID)
    events('tell (first process whose bundle identifier is "%s") to perform action "AXRaise" of (first window whose name is "%s")' % (ID, MINE)); time.sleep(1)
    for _ in range(40):
        if front() == ID: break
        time.sleep(.5)
    else: say(stopped="Resolve is not in front"); sys.exit(2)
    if other(): say(stopped="another project is open: not touching it"); sys.exit(3)
    began = time.time(); say(goal=goal)
    p = subprocess.Popen([ROOT / "target/release/berkelium", "run", goal], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=env)
    reader = threading.Thread(target=lambda: [say(line=l.rstrip()) for l in p.stdout]); reader.start()
    while p.poll() is None:
        time.sleep(.25)
        # A drag puts a see-through window over the whole screen, so look twice,
        # and never stop with the mouse button held down.
        if other() and (time.sleep(2) or other()): p.kill(); subprocess.run(["swift", UP]) if UP else None; say(stopped="another project opened"); sys.exit(3)
        if time.time() - began > float(os.environ.get("LIMIT", 240)): p.kill(); say(stopped="took too long"); break
    reader.join(3)
    say(code=p.returncode, seconds=round(time.time() - began, 1), windows=titles())
    if p.returncode != 0 and os.environ.get("ON") != "1": sys.exit(1)
