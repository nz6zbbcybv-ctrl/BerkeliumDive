"""One request through the real engine and berkelium-cloud, with a stand-in
company on this Mac. Uses Chat mode, so nothing is clicked or typed:
  cargo build && python3 app/mac/cloud/test/whole.py target/debug/berkelium"""
import http.server, json, os, subprocess, sys, tempfile, threading, time

here = os.path.dirname(os.path.abspath(__file__)); home = tempfile.mkdtemp()
tool = os.path.join(home, "cloud")
subprocess.run(["swiftc", "-D", "TESTING", "-target", f"{os.uname().machine}-apple-macos13.0", os.path.join(here, "../main.swift"), "-o", tool], check=True, stderr=subprocess.DEVNULL)
asked, slow = [], threading.Event()

class Company(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_): pass
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"]))); asked.append(body)
        if "SLOWLY" in json.dumps(body["messages"][-1]): slow.wait(5)
        data = json.dumps({"choices": [{"message": {"content": f"Answer {len(asked)}"}, "finish_reason": "stop"}]}).encode()
        try: self.send_response(200); self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
        except OSError: pass
server = http.server.ThreadingHTTPServer(("localhost", 0), Company); threading.Thread(target=server.serve_forever, daemon=True).start()
pipes = dict(stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
cloud = subprocess.Popen([tool], env={**os.environ, "BASE": f"http://localhost:{server.server_port}"}, **pipes)
# A home of its own, so that the person's history and settings stay as they are.
engine = subprocess.Popen([sys.argv[1], "serve"], env={**os.environ, "HOME": home}, stderr=subprocess.DEVNULL, **pipes)
def send(p, **m): p.stdin.write(json.dumps(m) + "\n"); p.stdin.flush()
ended, done = [], threading.Semaphore(0)
def up():
    for line in engine.stdout: # What the window does: pass it on.
        e = json.loads(line)
        if e["event"] == "think": send(cloud, think=e)
        elif e["event"] == "think_stop": send(cloud, stop=True)
        elif e["event"] == "finished": ended.append(e); done.release()
def down():
    for line in cloud.stdout:
        e = json.loads(line)
        if e.pop("event") == "thought": send(engine, cmd="thought", **e)
for f in up, down: threading.Thread(target=f, daemon=True).start()
def check(name, ok, got=""):
    print("ok" if ok else "FAILED", name, "" if ok else got)
    if not ok: cloud.kill(); engine.kill(); sys.exit(1)
def ask(goal): send(engine, cmd="start", goal=goal, mode="chat"); assert done.acquire(timeout=30), "no answer"; return ended[-1]

send(cloud, set="openai", key="good")
send(engine, cmd="online", provider="openai", model="m", sees=True)
send(engine, cmd="warm"); send(engine, cmd="hint", goal="what is the ti"); time.sleep(1)
check("nothing is sent while typing", not asked)
r = ask("What is the tide?"); check("an answer", r["outcome"] == "done" and r["message"] == "Answer 1", r)
check("it is told the truth about where it runs", "sent to the company" in asked[0]["messages"][0]["content"])
ask("And now?"); check("it remembers the talk", "Answer 1" in str(asked[1]["messages"]))
threading.Timer(0.8, lambda: send(engine, cmd="stop")).start(); began = time.time()
r = ask("SLOWLY please"); check("stop", r["outcome"] == "stopped" and time.time() - began < 2.5, r); slow.set()
r = ask("Again?"); check("works after a stop", r["outcome"] == "done", r)
send(engine, cmd="online", provider="openai", model="another", sees=True)
ask("Hello again there"); check("another model isn't told what was said before", "tide" not in str(asked[-1]["messages"]) and asked[-1]["model"] == "another")
n = len(asked); send(engine, cmd="online"); r = ask("And on this Mac?")
check("back to this Mac: nothing is sent", len(asked) == n and r["outcome"] == "stuck", r)
send(engine, cmd="online", provider="google", model="g", sees=True)
r = ask("No key here?"); check("a missing key is explained", "no key" in r.get("why", ""), r)
cloud.kill(); engine.kill()
