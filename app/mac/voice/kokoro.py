# Speaks with Kokoro, a small voice model on this Mac. It is started by the
# window after that has locked itself offline, so it is locked offline too.
#   stdin   {"say":…,"id":…,"voice":"af_heart"}, {"stop":true}
#   stdout  {"event":"ready"}, {"event":"sound","id":…,"pcm":…} (16 bit, 24 kHz),
#           {"event":"said","id":…}, {"event":"failed","id":…,"why":…}
import base64, glob, json, os, queue, re, sys, threading

out = os.fdopen(os.dup(1), "w")
os.dup2(2, 1)  # Libraries print things. Those must not end up between the events.
os.environ["HF_HUB_OFFLINE"] = "1"

def tell(**e):
    out.write(json.dumps(e) + "\n")
    out.flush()

folder = sys.argv[1]
asked, newest = queue.Queue(), [0]

def listen():
    for line in sys.stdin:
        try: m = json.loads(line)
        except ValueError: continue
        newest[0] += 1  # Whatever was being said before is over.
        if m.get("say"): asked.put((newest[0], m))
    os._exit(0)  # The window closed.

threading.Thread(target=listen, daemon=True).start()
try:
    import torch
    from kokoro import KModel, KPipeline
    model = KModel(repo_id="hexgrad/Kokoro-82M", config=f"{folder}/config.json", model=glob.glob(f"{folder}/kokoro-*.pth")[0]).eval()
    lines, voices = {}, {}

    def sounds(text, voice):
        # The first letter of a voice's name is its language.
        line = lines.get(voice[0]) or lines.setdefault(voice[0], KPipeline(lang_code=voice[0], repo_id="hexgrad/Kokoro-82M", model=model))
        if voice not in voices: voices[voice] = torch.load(f"{folder}/voices/{voice}.pt", weights_only=True)
        # One sentence at a time, so that the first is heard sooner.
        for part in re.split(r"(?<=[.!?…])\s+", text.strip()):
            for r in line(part, voice=voices[voice]):
                if r.audio is not None: yield (r.audio.clamp(-1, 1) * 32767).to(torch.int16).numpy().astype("<i2").tobytes()

    for _ in sounds("Done.", sys.argv[2]): pass  # The first time is slow.
except Exception as e:
    tell(event="failed", id=0, why=f"Kokoro couldn’t start: {e}")
    sys.exit(1)
tell(event="ready")
while True:
    turn, m = asked.get()
    try:
        for pcm in sounds(m["say"], os.path.basename(m["voice"])):
            if turn != newest[0]: break
            tell(event="sound", id=m["id"], pcm=base64.b64encode(pcm).decode())
        else: tell(event="said", id=m["id"])
    except Exception as e: tell(event="failed", id=m["id"], why=f"Kokoro couldn’t say that: {e}")
