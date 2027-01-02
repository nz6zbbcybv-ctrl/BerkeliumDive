# Berkelium Dive

**A private computer assistant that runs on your Mac.** Say or type what you want done, and it clicks, types and chooses menus for you. The model, the speech and the voice all run on your Mac, and macOS itself cuts Berkelium Dive off from the internet. There are a few exceptions, all off until you turn them on: [online models](#online-models-optional), a [Fish Audio voice](#voices), and [web search and connectors](#web-search-connectors-and-skills).

![Berkelium Dive partway through a task](docs/task.png)

Don't take our word for it. Choose **Test** next to "Locked offline" in settings, or run:

```
"dist/Berkelium Dive.app/Contents/MacOS/berkelium" verify
```

It tries to get online from inside the lock four different ways and shows you the result.

> **Status: early.** This is version 0.1, for Macs with Apple silicon. Read [what it can't do](#what-it-cant-do) first.

## How it compares

| | Berkelium Dive | ChatGPT Skydive |
|---|---|---|
| Where your screen goes | Nowhere, unless you pick an online model. A web search or connector gets only the details it is asked with. It reads control names on your Mac. Pictures are off unless you turn them on | Live video of your desktop, streamed to OpenAI |
| Usage limits | None | [About 5 hours a week](https://pcworld.com/article/3313128/chatgpts-new-skydive-voice-controls-chew-through-a-weeks-usage-in-hours.html) on the $100 plan |
| Model | Yours to choose: on your Mac, or online with your own key | OpenAI's |
| Source code | Public | Closed |
| Harder, unfamiliar tasks | **Weaker**, but it can now work through requests with several parts | **Stronger** |
| Apps that draw their own controls | Can see, click and drag in them, if you turn that on. About 4 seconds a step, and [not yet reliable](#seeing-apps) | Can see them |

## How much it may do

Pick a mode in the bar. It holds until you pick another.

| Mode | What it does |
|---|---|
| **Chat** | Only talks. It can see the screen but touches nothing |
| **Plan** | Shows the steps and waits for one yes, then works as in Auto |
| **Auto** | Gets on with it and asks about anything unusual |
| **Full access** | Asks only about what can't be undone: sending, paying, deleting, installing, running commands, and buttons it can't read |

No mode touches password fields or password apps.

## Seeing apps

Some apps, such as video editors, draw their own buttons and don't tell macOS what they are. Turn on **See apps that draw their own buttons** in Settings and Berkelium Dive looks at a picture of the window it is working in. It needs macOS 14, the Screen Recording permission and a model that can see. It uses your real pointer for these clicks, for a moment.

Two files go in `~/Library/Application Support/Berkelium Dive/models`, both from [Google's Gemma 4 26B](https://huggingface.co/google/gemma-4-26B-A4B-it-qat-q4_0-gguf): `gemma-4-26B_q4_0-it.gguf` (14.4 GB) and `gemma-4-26B-it-mmproj.gguf` (1.2 GB).

How well it works, measured on an M4 Max with 64 GB:

| Test | Result |
|---|---|
| Finding icons with no names, in drawn test windows | 45 of 48, about 3 s each |
| Finding controls in saved pictures of DaVinci Resolve | 80 of 91, about 4 s each. The version before found 75 |
| Of those, 25 tiny icons such as play, skip and loop | 22. The version before found 16. This set was used while working on it |
| 31 tiny icons in drawn windows that weren't used to choose the method | 24. The version before found 22 |
| Working out where to drop something, such as "the start of the Video 1 track", in saved pictures of Resolve | 18 of 19 |
| Editing a short film in DaVinci Resolve, seven requests in a row | Four full runs, with fixes in between: none right (the window was hidden), 2 of 7, 3 of 7, then 6 of 7 |

Resolve is the only real app this has been tried in, and the fixes were made while testing in it, so expect less elsewhere. In the best run it put a title 33 seconds into the film and said it was at the start. It now checks where a dragged thing landed, moves it once if that was wrong, and says so if it still is. That check spots this very mistake in the recording of that run. But the film runs were made before all these improvements and haven't been repeated since. **Check its work.**

## Online models (optional)

Pick the model from the menu in the bar: a chip means it runs on your Mac, a cloud means it is online. To use online ones, turn on **Use online models** in Settings, reopen Berkelium Dive and paste your own API key for OpenAI, Anthropic, Google, OpenRouter, or any other `https://` service that works like OpenAI's. Its models then appear in the menu. Keys are kept in your keychain.

While an online model is picked, **each request you send goes to that company, together with the text of the window in front**, and a picture of the window if you turned on seeing apps. The company may charge you, and its own rules apply to what it receives. Nothing is sent while you are still typing, the contents of password fields are never read, and it won't work with an online model while a password app is in front. The rules about what needs your yes are the same.

A separate small program does the sending. Everything else stays locked offline. It has been tested against stand-ins for these companies, and the real ones with a made-up key, but not yet with a real key. So how well each model operates a Mac hasn't been measured.

## Voices

Pick one in Settings, under Voice.

- **Kokoro**, a natural voice that runs on your Mac, with the internet blocked. Once loaded, it starts speaking in about 0.3 seconds on an M4 Max. Loading takes about 5 seconds, so it begins when you open the bar. It uses up to about 1.8 GB of memory and closes after four idle minutes. It isn't part of the app. To install it (needs [uv](https://docs.astral.sh/uv/)):

```sh
K="$HOME/Library/Application Support/Berkelium Dive/kokoro"
uv venv --python 3.11 "$K"
uv pip install -p "$K/bin/python" kokoro==0.9.4 "en_core_web_sm @ https://github.com/explosion/spacy-models/releases/download/en_core_web_sm-3.8.0/en_core_web_sm-3.8.0-py3-none-any.whl"
uvx hf download hexgrad/Kokoro-82M --local-dir "$K/model"
```

- **Your Mac's own voice.** It also takes over if the one you picked fails.
- **Fish Audio**, online, with your own API key. **The words it says are sent to Fish Audio's servers, and they can include words from your screen.** A separate small program does this, and gets only those words.

## Web search, connectors and skills

All in Settings, under Tools. Web search and connectors are off until you turn them on.

- **Web search** looks things up while it works. Searches go to [Exa](https://exa.ai), which allows some without a key. It asks first if a search holds an address or long number that you didn't give, or if it wants to open a web page that neither you nor a search mentioned.
- **Connectors** are [MCP](https://modelcontextprotocol.io) servers: an online one, with a key if it needs one, or a program on your Mac. You are asked before each use and see exactly what will be sent. You can let a connector you trust read without asking. Full access mode doesn't ask about tools that say they only read. Connectors that need you to sign in through a browser don't work yet.
- **Skills** are directions you write once, such as how you like meeting notes. Each is a folder with a `SKILL.md` in `~/Library/Application Support/Berkelium Dive/skills`, with a `name` and `description` at the top. They are only read: any scripts in them are not run.

Tools work in Plan, Auto and Full access. Chat mode only talks. In our test with Gemma 4 26B, it picked the right tool, or rightly none, in 21 of 22 cases.

## Why it feels quick

- **It starts before you finish asking.** At each pause while you type or talk, it works out the first step and keeps it. Nothing is done until you send the request. If the request or the screen changed, that work is thrown away.
- **It reads the screen as text.** There is no screenshot to take, send and wait for.
- **It reads only what changed.** The instructions and the unchanged part of the screen stay in the model's memory.
- **It checks the answer's form cheaply.** Only the model's favourite next word is checked against the allowed shapes, which halved the thinking time without changing an answer.
- **It waits for the screen, not for a timer,** and you can set how fast the pointer moves.

If you want the most capable assistant and don't mind the cloud, use Skydive. Berkelium Dive is for when you do mind.

## Built with

| Part | Made with | Licence |
|---|---|---|
| Pictures for online models | [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) | MIT or Apache 2.0, and IJG |
| Rules, task loop, network lock, control of apps | Rust | This project's |
| Running the model | [llama.cpp](https://github.com/ggml-org/llama.cpp) through [llama-cpp-2](https://github.com/utilityai/llama-cpp-rs), on Metal | MIT; MIT or Apache 2.0 |
| Talking to macOS from Rust | [objc2](https://github.com/madsmtm/objc2) and [core-graphics](https://github.com/servo/core-foundation-rs) | MIT; MIT or Apache 2.0 |
| Models | Qwen recommended; any `.gguf` model you add | Each model's own |
| Window, speech recognition and spoken voice | SwiftUI and Apple's own frameworks | **Closed**, part of macOS |

Every library it is built with has a permissive open-source licence. Apple's parts are the exception.

## Install

You need macOS 13 or later, Apple silicon, [Rust](https://rustup.rs), CMake, and Xcode 26 or its command line tools.

```
git clone https://github.com/nz6zbbcybv-ctrl/BerkeliumDive.git
cd BerkeliumDive
./scripts/build-mac.sh
open "dist/Berkelium Dive.app"
```

macOS will ask you to allow Accessibility. Hold **⌃⌥Space** to talk, or tap it to type.

### Add a model

Berkelium Dive finds models you already have from Ollama or LM Studio and reads the files directly. Neither app needs to be running. You can also put a `.gguf` file in `~/Library/Application Support/Berkelium Dive/models`.

| Your Mac's memory | Try | Size |
|---|---|---|
| 48 GB or more | `ollama pull qwen3-coder:30b` | 19 GB |
| 24 to 36 GB | `ollama pull qwen2.5:14b-instruct` (makes more mistakes) | 9 GB |
| 16 GB | [Gemma 4 E2B](https://huggingface.co/google/gemma-4-E2B-it-qat-q4_0-gguf) (makes clearly more mistakes: 24 of 30 single decisions and 9 of 11 simulated tasks, where the 30B got all of them) | 3.3 GB |

## What it asks about

This is Auto mode. Moving around, opening everyday apps and typing in ordinary fields just happen. Sending, deleting, buying, sharing, installing, changing system settings and anything in a terminal always need your yes. So does any button Berkelium Dive doesn't recognise. So does replacing most of a document, or renaming or moving a file you didn't point to. These rules are [ordinary code](crates/core/src/risk.rs), so a web page can't talk the model out of them.

It never touches password fields or password managers. Moving the mouse, clicking or pressing a key pauses it before its next step.

## What it can't do

- **See reliably.** Without the setting above it can't use apps that don't name their controls. With it, it still misreads some small icons, and can drop things in the wrong place. It checks most drops, but not every kind of place.
- **Match a frontier model** with the ones that run on your Mac. Long or unusual tasks will fail more often.
- **Keep other apps offline.** The lock covers Berkelium Dive. If you ask it to use your browser, the browser is still online.
- **Understand risky buttons in every language.** Its word lists are English. Buttons in other scripts always ask, which is safe but slow.
- **Run on Windows or Linux yet.** The core and the Linux lock are written to be portable, but nothing can operate those desktops yet.

## How well it works

Measured on an M4 Max with 64 GB while other apps were running, version 0.1:

| Test | qwen3-coder 30B | qwen2.5 14B |
|---|---|---|
| **Tasks seen for the first time**, in Finder, TextEdit, Calculator and Safari | **20 of 22** | **9 of 16**, older version |
| All real tasks, three full rounds | 85 of 86, 79 of 81, 79 of 81 | 35 of 41, older version |
| Whole tasks in two simulated apps | 11 of 11 | 10 of 11 |
| Single decisions on made-up screens, some hostile | 30 of 30 | 28 of 30 |
| Thinking time per step, small window | about 0.5 s | about 1.3 s |
| Single decisions on very crowded made-up screens | 1.4 s | not measured since |
| Answer to a question it thought about while you typed | 0.02 s | not measured |

**Trust the first row most.** Failures in the other rows were studied and fixed, so those numbers flatter Berkelium Dive. The first row counts the two newest sets of tasks the first time each was run. An earlier new set, before the fixes it led to, got only 9 of 17. Five web tasks were skipped in each of the last two full rounds because Safari didn't open the test page. A few small fixes were made after the last full round, and only the tasks they touch were run again. The web pages were small, simple ones made for the test, so expect less on real websites. The 14B has not been run again on the newer tasks.

Most misses end with Berkelium Dive stopping or asking. A few end with it saying it finished when it hadn't, so check anything that matters.

Not tested yet: talking to it, other apps such as Mail, real websites, apps that draw their own buttons other than DaVinci Resolve, and Macs other than the one above. Run `bench/run.py` to see how it does on yours. It uses throwaway files and waits until you are away.

## Memory

At rest: about 75 MB in total and no measurable CPU use. The model adds its own size while working (10 to 17 GB for the two above) and is released after 3 quiet minutes.

## Not affiliated

Berkelium Dive is an independent project. It is not made, endorsed or sponsored by OpenAI. ChatGPT and Skydive are OpenAI's names, used here only to compare.

## Licence

[PolyForm Noncommercial 1.0.0](LICENSE). Read it, change it and share it for any noncommercial purpose. Commercial use needs a separate licence from the author.

That makes Berkelium Dive *source-available*. It isn't "open source" as the [Open Source Initiative](https://opensource.org/osd) defines it, because that definition doesn't allow limits on commercial use.

More: [security and threat model](SECURITY.md) · [contributing](CONTRIBUTING.md) · [design](docs/DESIGN.md) · [third-party work](NOTICES.md) · [changes](CHANGELOG.md) · [code of conduct](CODE_OF_CONDUCT.md)
