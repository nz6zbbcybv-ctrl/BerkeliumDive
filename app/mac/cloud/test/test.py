"""Checks berkelium-cloud against stand-ins for the companies, on this Mac.
Nothing leaves it and no real key is needed:
  python3 app/mac/cloud/test/test.py"""
import http.server, json, os, subprocess, sys, tempfile, threading

here = os.path.dirname(os.path.abspath(__file__))
tool = os.path.join(tempfile.mkdtemp(), "cloud")
subprocess.run(["swiftc", "-D", "TESTING", "-target", f"{os.uname().machine}-apple-macos13.0", os.path.join(here, "../main.swift"), "-o", tool], check=True, stderr=subprocess.DEVNULL)
seen, tries = [], {}

class Company(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_): pass
    def reply(self, code, body, **headers):
        data = json.dumps(body).encode()
        self.send_response(code)
        for k, v in headers.items(): self.send_header(k, v)
        self.send_header("Content-Length", str(len(data))); self.end_headers(); self.wfile.write(data)
    def do_GET(self):
        who = self.path.split("/")[1]; seen.append((self.path, dict(self.headers), None))
        if self.headers.get("x-api-key", self.headers.get("Authorization")) not in ("good", "Bearer good"): return self.reply(401, {"error": {"message": "bad key good-secret"}})
        if self.path.endswith("/key"): return self.reply(200, {"data": {}})
        self.reply(200, {"data": {
            "openai": [{"id": "gpt-6", "created": 5}, {"id": "gpt-6-2026-01-01", "created": 5}, {"id": "gpt-7", "created": 9}, {"id": "gpt-6-audio"}, {"id": "text-embedding-3"}, {"id": "gpt-5-2025-01-01", "created": 1}],
            "anthropic": [{"id": "claude-b", "display_name": "Claude B"}, {"id": "claude-a", "display_name": "Claude A"}],
            "google": [{"id": "models/gemini-x"}, {"id": "gemini-x-image"}, {"id": "gemma-9"}],
            "openrouter": [{"id": "a/b", "name": "A: B", "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]}}, {"id": "c/d", "name": "C: D", "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]}}],
            "other": [{"id": "mine"}]}[who]})
    def do_POST(self):
        who = self.path.split("/")[1]; body = json.loads(self.rfile.read(int(self.headers["Content-Length"]))); seen.append((self.path, dict(self.headers), body))
        m = body["model"]; tries[m] = tries.get(m, 0) + 1
        if m == "moved": return self.reply(302, {}, Location=f"http://localhost:{port}/stolen")
        if m == "busy" and tries[m] == 1: return self.reply(503, {})
        if m == "broke": return self.reply(429, {"error": {"message": "You exceeded your quota"}})
        if m == "old" and ("reasoning_effort" in body or "output_config" in body): return self.reply(400, {"error": {"message": "no effort"}})
        if m == "slow": threading.Event().wait(1.5)
        end = {"no": "refusal", "long": "max_tokens" if who == "anthropic" else "length"}.get(m)
        if who == "anthropic": return self.reply(200, {"content": [{"type": "thinking", "thinking": "hm"}, {"type": "text", "text": "hello"}], "stop_reason": end or "end_turn"})
        self.reply(200, {"choices": [{"message": {"content": "hello", "refusal": "no" if m == "no" else None}, "finish_reason": end or "stop"}]})

server = http.server.ThreadingHTTPServer(("localhost", 0), Company); port = server.server_port
threading.Thread(target=server.serve_forever, daemon=True).start()
p = subprocess.Popen([tool], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "BASE": f"http://localhost:{port}"})
def send(**m): p.stdin.write(json.dumps(m) + "\n"); p.stdin.flush()
def hear(): return json.loads(p.stdout.readline())
passed = 0
def check(name, ok, got=""):
    global passed
    if not ok: print("FAILED", name, got); p.kill(); sys.exit(1)
    passed += 1
def think(provider, model, i=1, **more): send(think=dict(id=i, provider=provider, model=model, system="S", user="U", most=99, **more)); return hear()

send(list="openai"); r = hear(); check("no key", r["event"] == "no_models" and "no key" in r["why"], r); check("nothing was sent without a key", not seen)
send(set="openai", key="wrong"); send(list="openai"); r = hear(); check("a wrong key", "didn’t accept" in r["why"] and "secret" not in r["why"], r)
want = {"openai": ["gpt-7", "gpt-6", "gpt-5-2025-01-01"], "anthropic": ["claude-b", "claude-a"], "google": ["gemini-x"], "openrouter": ["a/b", "c/d"], "other": ["mine"]}
for c, ids in want.items():
    send(set=c, key="good", address=f"http://localhost:{port}/other/"); send(list=c); r = hear()
    check(f"{c} models", r["event"] == "models" and [m["id"] for m in r["models"]] == ids, r)
    if c == "openrouter": check("which can see", [m["sees"] for m in r["models"]] == [False, True])
    r = think(c, "new", 3, picture={"type": "image/jpeg", "data": "QUJD"}); check(f"{c} answers", r == {"event": "thought", "id": 3, "text": "hello"}, r)
    path, head, body = seen[-1]; check(f"{c} gets the picture", "QUJD" in json.dumps(body))
    check(f"{c} gets its key and only there", (head.get("x-api-key") == "good") == (c == "anthropic") and (head.get("Authorization") == "Bearer good") == (c != "anthropic"), head)
    check(f"{c} says when it is cut off", "cut off" in think(c, "long")["error"]); check(f"{c} says when it declines", "declined" in think(c, "no")["error"])
check("quick answers are asked for", next(b for _, _, b in seen if b and b["model"] == "new")["reasoning_effort"] == "low")
before = len(seen); check("a model without effort", think("anthropic", "old")["text"] == "hello" and len(seen) == before + 2)
before = len(seen); think("anthropic", "old"); check("and it is remembered", len(seen) == before + 1)
check("busy for a moment", think("openai", "busy")["text"] == "hello")
r = think("openai", "broke"); check("out of credit", "exceeded your quota" in r["error"], r)
r = think("openai", "moved"); check("redirects are refused", "don’t follow" in r["error"] and not any("stolen" in s[0] for s in seen), r)
send(think=dict(id=8, provider="openai", model="slow", system="", user="", most=9)); send(stop=True)
r = think("openai", "new", 9); check("stop", r["id"] == 9, r)
send(set="openai", key=""); check("a forgotten key", "no key" in think("openai", "new")["error"])
p.stdin.close(); check("ends with the window", p.wait(5) == 0)
print(f"{passed} checks passed.")
