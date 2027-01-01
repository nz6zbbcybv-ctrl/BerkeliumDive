"""Asks a local Ollama model to find each control drawn by draw.swift.
   ask.py FOLDER MODEL [every-nth]   Talks only to this Mac."""
import base64, json, re, sys, time, urllib.request
d, model = sys.argv[1:3]; step = int(sys.argv[3]) if len(sys.argv) > 3 else 1
T = json.load(open(f"{d}/targets.json"))[::step]; hits = near = 0; took = []; missed = []
yx = "gemma" in model
for t in T:
    say = f"This is a picture of an app's window. Find: {t['ask']}. Reply with only JSON: " + ('{"box_2d":[ymin,xmin,ymax,xmax]}' if yx else '{"bbox_2d":[xmin,ymin,xmax,ymax]}') + ", each from 0 to 1000 across the picture."
    body = {"model": model, "stream": False, "think": False, "keep_alive": "2m", "options": {"temperature": 0, "num_predict": 80},
            "messages": [{"role": "user", "content": say, "images": [base64.b64encode(open(f"{d}/{t['scene']}.png", "rb").read()).decode()]}]}
    s = time.time()
    r = json.load(urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:11434/api/chat", json.dumps(body).encode(), {"Content-Type": "application/json"}), timeout=120))
    took.append(time.time() - s)
    n = [float(v) for v in re.findall(r"-?\d+(?:\.\d+)?", r["message"]["content"].replace("box_2d", ""))][:4]
    ok = False
    if len(n) == 4:
        if yx: n = [n[1], n[0], n[3], n[2]]
        x, y = (n[0] + n[2]) / 2 * 1.28, (n[1] + n[3]) / 2 * .8
        ok = t["x"] <= x <= t["x"] + t["w"] and t["y"] <= y <= t["y"] + t["h"]
    hits += ok
    if not ok: missed.append(f"{t['scene']}: {t['ask']}")
print(f"{model}: {hits} of {len(T)} found, {sorted(took)[len(took)//2]:.2f} s each"); print("  missed:", "; ".join(missed))
