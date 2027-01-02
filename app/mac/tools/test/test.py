"""Checks berkelium-tools against stand-in servers on this Mac:
  python3 app/mac/tools/test/test.py"""
import http.server, json, os, queue, subprocess, sys, tempfile, threading, time
here = os.path.dirname(os.path.abspath(__file__)); home = tempfile.mkdtemp()
tool, strict = os.path.join(home, "tools"), os.path.join(home, "strict")
build = lambda out, *flags: subprocess.Popen(["swiftc", *flags, "-target", f"{os.uname().machine}-apple-macos13.0", os.path.join(here, "../main.swift"), "-o", out], stderr=subprocess.DEVNULL)
assert all(b.wait() == 0 for b in [build(tool, "-D", "TESTING"), build(strict)])
seen, forget = [], [False]
SCHEMA = {"type": "object", "properties": {"q": {"type": "string"}}, "required": ["q"]}

def answer(m, old=True):
    "What any of the servers says."
    q = m.get("params", {})
    if m["method"] == "initialize": return {"result": {"protocolVersion": "2025-11-25", "capabilities": {"tools": {}}, "serverInfo": {"name": "x", "version": "1"}}}
    if m["method"] == "tools/list":
        if q.get("cursor") == "": return {"result": {"tools": [{"name": "second", "annotations": {"readOnlyHint": True}}]}}
        return {"result": {"tools": [{"name": "first", "description": "Does it", "inputSchema": SCHEMA}], "nextCursor": ""}}
    a = q.get("arguments", {}).get("q")
    if a == "slow": time.sleep(6)
    if a == "bad": return {"result": {"content": [{"type": "text", "text": "No such page"}], "isError": True}}
    if a == "error": return {"error": {"code": -32602, "message": "Unknown tool"}}
    if a == "shape": return {"result": {"content": [], "structuredContent": {"n": 1}}}
    if a == "more": return {"result": {"resultType": "input_required"}}
    if a == "big": return {"result": {"content": [{"type": "text", "text": "x" * 90000}]}}
    return {"result": {"content": [{"type": "text", "text": f"You said {a}"}, {"type": "image", "data": "", "mimeType": "image/png"}]}}

class Server(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_): pass
    def give(self, code, body=b"", **h):
        self.send_response(code); self.send_header("Content-Length", str(len(body)))
        for k, v in h.items(): self.send_header(k.replace("_", "-"), v)
        self.end_headers(); self.wfile.write(body)
    def do_POST(self):
        m = json.loads(self.rfile.read(int(self.headers["Content-Length"]))); h = {k.lower(): v for k, v in self.headers.items()}
        seen.append((self.path, m, h)); kind = self.path.strip("/")
        if kind == "elsewhere": return self.give(302, Location="/steal")
        if kind == "locked": return self.give(401)
        if kind == "html": return self.give(200, b"<html>", Content_Type="text/html")
        if kind == "new" and "_meta" not in m.get("params", {}): return self.give(400, json.dumps({"jsonrpc": "2.0", "id": m.get("id"), "error": {"code": -32022, "message": "Unsupported protocol version"}}).encode(), Content_Type="application/json")
        if "id" not in m: return self.give(202)
        if kind == "visit" and m["method"] != "initialize" and (h.get("mcp-session-id") != "s1" or forget[0]): forget[0] = False; return self.give(404)
        try:
            data = json.dumps({"jsonrpc": "2.0", "id": m["id"], **answer(m)})
            if kind == "events":
                note = json.dumps({"jsonrpc": "2.0", "method": "notifications/progress", "params": {}}); cut = data.index(",") + 1
                return self.give(200, f": hi\n\nid: 1\ndata:\n\ndata: {note}\n\nevent: message\ndata: {data[:cut]}\ndata: {data[cut:]}\n\n".encode(), Content_Type="text/event-stream")
            self.give(200, data.encode(), Content_Type="application/json", **({"Mcp_Session_Id": "s1"} if m["method"] == "initialize" else {}))
        except OSError: pass
server = http.server.ThreadingHTTPServer(("localhost", 0), Server); threading.Thread(target=server.serve_forever, daemon=True).start()
base = f"http://localhost:{server.server_port}/"

program = os.path.join(home, "my server.py")
open(program, "w").write("import json,os,sys,time\nsys.path.insert(0,%r)\nSCHEMA=%r\n" % (here, SCHEMA) + "".join(l + "\n" for l in open(__file__).read().split("\n\n")[1].splitlines()) + """
log=open(os.environ['LOG'],'a')
print('starting up, not JSON',flush=True)
print(json.dumps({'jsonrpc':'2.0','id':'p','method':'ping'}),flush=True)
for line in sys.stdin:
    m=json.loads(line); log.write(line); log.flush()
    if 'id' not in m or 'method' not in m: continue
    if m.get('params',{}).get('arguments',{}).get('q')=='die': sys.exit(1)
    if m.get('params',{}).get('arguments',{}).get('q')=='slow': continue
    if m.get('params',{}).get('arguments',{}).get('q')=='env': print(json.dumps({'id':m['id'],'result':{'content':[{'type':'text','text':os.environ.get('KEY','')+str('MINE' in os.environ)+sys.argv[1]}]}}),flush=True); continue
    print(json.dumps({'jsonrpc':'2.0','id':m['id'],**answer(m)}),flush=True)
log.write('closed'); log.flush()
""")

class Helper:
    def __init__(self, programs, path=tool):
        self.p = subprocess.Popen([path], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, env={**os.environ, "MINE": "secret"}); self.q = queue.Queue()
        threading.Thread(target=lambda: [self.q.put(json.loads(l)) for l in self.p.stdout], daemon=True).start()
        self.send(begin={"programs": programs})
    def send(self, **m): self.p.stdin.write(json.dumps(m) + "\n"); self.p.stdin.flush()
    def get(self, wait=10): return self.q.get(timeout=wait)
    def add(self, id, **m): self.send(add={"id": id, **m}); return self.get()
    def call(self, c, q, n=1): self.send(call={"id": n, "connector": c, "tool": "first", "args": {"q": q}}); return self.get()
done = 0
def check(name, ok, got=""):
    global done; done += 1; print("ok" if ok else "FAILED", name, "" if ok else got)
    if not ok: sys.exit(1)

h = Helper(False)
for kind in "plain", "events", "visit", "new":
    r = h.add(kind, url=base + kind, headers={"Authorization": "Bearer k1"})
    check(f"{kind}: lists tools on every page", [t["name"] for t in r.get("tools", [])] == ["first", "second"] and r["tools"][1]["reads"] and not r["tools"][0]["reads"] and r["tools"][0]["schema"] == SCHEMA, r)
    r = h.call(kind, "ümlaut"); check(f"{kind}: answers", r.get("text", "").startswith("You said ümlaut\n(It sent a picture"), r)
mine = [s for s in seen if s[0] == "/plain"]
check("the greeting comes first", [s[1]["method"] for s in mine[:3]] == ["initialize", "notifications/initialized", "tools/list"])
check("headers", all(s[2]["authorization"] == "Bearer k1" and "text/event-stream" in s[2]["accept"] for s in mine) and mine[2][2]["mcp-protocol-version"] == "2025-11-25")
last = [s for s in seen if s[0] == "/new"][-1]
check("the newer protocol", last[2]["mcp-method"] == "tools/call" and last[2]["mcp-name"] == "first" and last[2]["mcp-protocol-version"] == "2026-07-28" == last[1]["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"])
forget[0] = True; r = h.call("visit", "back"); check("a forgotten visit starts again", "You said back" in r.get("text", ""), r)
for q, want in ("bad", "No such page"), ("error", "Unknown tool"), ("more", "more details"): r = h.call("plain", q); check(f"trouble is explained: {q}", want in r.get("error", ""), r)
r = h.call("plain", "shape"); check("an answer in a shape", r.get("text") == '{"n":1}', r)
r = h.call("plain", "big"); check("a long answer is cut", len(r["text"]) == 24000)
r = h.add("e", url=base + "elsewhere", headers={"Authorization": "Bearer k2"}); check("redirects aren't followed", "somewhere else" in r.get("why", "") and not any(s[0] == "/steal" for s in seen), r)
r = h.add("l", url=base + "locked"); check("a missing key is explained", "wants a key" in r.get("why", ""), r)
r = h.add("m", url=base + "html"); check("a page that isn't a server", "can’t read" in r.get("why", ""), r)
r = h.add("n", url="http://example.com/mcp"); check("only secure addresses", "https://" in r.get("why", ""), r)
began = time.time(); h.send(call={"id": 9, "connector": "plain", "tool": "first", "args": {"q": "slow"}}); time.sleep(0.5); h.send(stop=True); r = h.get()
check("stop", r == {"event": "result", "id": 9, "error": "Stopped."} and time.time() - began < 2, r)
r = h.add("p", command="/usr/bin/true"); check("no programs unless it began with them", "Reopen" in r.get("why", ""), r)
h.send(remove="plain"); r = h.call("plain", "x"); check("removed", "isn’t running" in r.get("error", ""), r)
h.p.stdin.close(); check("ends with the window", h.p.wait(5) == 0)

log = os.path.join(home, "log"); h = Helper(True)
r = h.add("p", command=sys.executable, arguments=[program, "a b"], environment={"KEY": "k3", "LOG": log})
check("a program: lists tools", [t["name"] for t in r.get("tools", [])] == ["first", "second"], r)
r = h.call("p", "env"); check("it gets its own settings and no others", r.get("text") == "k3Falsea b", r)
h.send(call={"id": 4, "connector": "p", "tool": "first", "args": {"q": "slow"}}); time.sleep(0.3); h.send(stop=True); r = h.get(); time.sleep(0.2)
check("a program is told to stop", r.get("error") == "Stopped." and "notifications/cancelled" in open(log).read(), r)
check("it is told that we are here, when it asks", '"result":{}' in open(log).read())
r = h.call("p", "die"); check("a program that stops", "stopped" in r.get("error", ""), r)
r = h.add("none", command="no-such-program-here"); check("a program that isn't there", "stopped" in r.get("why", "") or "couldn’t" in r.get("why", ""), r)
r = h.add("p", command=sys.executable, arguments=[program, "x"], environment={"LOG": log}); h.p.stdin.close(); h.p.wait(5); time.sleep(0.5)
check("programs end with the window", open(log).read().endswith("closed"))
h = Helper(False, strict); r = h.add("x", url=base + "plain"); check("the real one takes only secure addresses", "https://" in r.get("why", ""), r); h.p.kill()
print(done, "checks passed")
