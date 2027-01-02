# Security

## What runs

| Process | Does | Internet |
|---|---|---|
| `berkelium-app` | The window, microphone, speech recognition and voice | Blocked by macOS |
| `berkelium` | Reads apps, checks rules, acts, keeps the log | Blocked by macOS |
| `berkelium-eyes` | Off unless you turn it on. Takes a picture of one window, reads its words, then ends | Blocked by macOS |
| `berkelium-brain` | Runs the model | Blocked by macOS |
| `berkelium-voice` | Off unless you turn it on. Sends the words to be spoken to Fish Audio and plays the sound | **Allowed**, secure web connections only |
| `berkelium-cloud` | Off unless you turn it on. Sends questions to the online model you picked and brings back its answers | **Allowed**, secure web connections only |
| `berkelium-tools` | Off unless you turn on web search or add a connector. Passes on what a tool is asked, and brings back its answer | **Allowed**, secure web connections only, unless you add a program |
| Kokoro | Off unless you installed it. Speaks the result | Blocked by macOS |

Unless you turn on online models, web search, an online voice or a connector, no part of Berkelium Dive can go online.

With online models on, `berkelium-cloud` can. It is given your keys, and for each step of a request you sent, the request and what the window in front shows. It can't read your home folder, write files or start programs, it follows no redirects, and each key goes only to the company it belongs to. The address of another service is stored together with its key. macOS can't limit it to those addresses, so that part rests on [its code](app/mac/cloud/main.swift). Its answers are held to the same list of actions as a model on your Mac, and the same rules decide what needs your yes. Turning online models off ends it at once.

With the voice on, `berkelium-voice` can. It is given the words to say, your Fish Audio key and your voice settings. It can't read your home folder, write files or start programs, it contacts only `api.fish.audio`, and it follows no redirects. macOS can't limit it to one address, so that last part rests on [its code](app/mac/voice/main.swift). The key is kept in your keychain. The others talk through private pipes. No ports are opened. If the lock can't be applied, Berkelium Dive refuses to start.

With web search or connectors on, `berkelium-tools` can. It gets the details the model fills in for a tool, and the keys of your connectors. It follows no redirects and sends each key only to its own connector. It can't read your home folder, write files or start programs, **unless you add a connector that is a program.** Such a program needs to do those things, so then that lock is left off, and the program itself can do anything you can. The rules for its tools still apply, but nothing limits the program. Add only ones you trust. This rests on [its code](app/mac/tools/main.swift).

The lock ([crates/lock](crates/lock/src/lib.rs)) is a macOS sandbox profile that denies all networking, including name lookups, local ports and the system service that downloads files for other apps. Programs started by a locked process are locked too. Apple marks this interface as deprecated but uses it widely, and browsers rely on it.

## What we defend against

- **Text on screen giving orders.** A page can tell the model to do something, and local models do sometimes listen: in our first test both models tried to open Terminal because a note said to. So the rules don't depend on the model. Risky steps need a yes from you, and nothing on screen can supply it.
- **Made-up details.** An email address or long number that is not in your request, your answers or on screen is refused before it is typed.
- **Tools giving orders, or carrying things out.** What a tool returns is treated like text on the screen: it can't approve anything. Each use of a connector needs a yes that shows everything to be sent, unless you said it may read without asking. A connector's own word that a tool only reads counts only then, or in Full access. A web address nobody mentioned is asked about, because an address can carry data out. Nothing is sent to any tool while a password app is in front.
- **The screen changing.** Right before each click, the control's role and name are checked again. If they changed, nothing happens.
- **Losing your work.** Replacing most of a document asks first, however short it is. So does renaming or moving a file your request didn't point to, and opening one from Finder. A move counts as done only once the file is seen in its new folder.
- **Acting too soon.** Berkelium Dive thinks about a request while you are still typing or saying it, but does nothing until you send it. That early thought is not logged.
- **Seeing too much.** Pictures are off until you turn them on. Then one is taken only of the window being worked in, only when its app names almost nothing, and never in password apps or a window with a password field. It is kept in memory, not saved or logged, and gone in a moment. Before pressing something found in a picture, the model looks again at only that spot, without being told what to expect, and the rules judge that answer too. If another app's window is in front of the spot, nothing is pressed.
- **Giving things away.** In every mode, including Full access, it asks before answering yes to a window that asks for access, and before choosing a whole disk or home folder in an Open window.
- **Approving by accident.** "Approve" ignores input for half a second after a question appears, and Return never triggers it.

## What we don't defend against

- **Full access mode choosing badly.** It presses unfamiliar buttons, changes settings, and renames or moves files without asking. Only what can't be undone still needs a yes.
- **What Fish Audio does with the words,** if you use its voice.
- **What a company does with what it is sent,** if you pick its model. That includes any text in the window in front, private messages and documents too. Only password apps are held back.
- **What a search gives away.** The model words the search itself and has seen your screen. Addresses and long numbers are caught. Other private words may not be.
- **A dishonest connector.** In Full access, or if you let it read without asking, its claim that a tool only reads is believed.
- **Actions you approve.** An approved "Send" sends.
- **Apps that are online themselves.** Berkelium Dive can operate your browser. The rules cover that. The lock doesn't.
- **Every risky button.** The word lists will miss some. An everyday word such as "Open" or "Done" can have consequences in an unusual app.
- **A tampered copy of Berkelium Dive.** Build it yourself or check the signature.
- **Someone using your account.** The log in `~/Library/Application Support/Berkelium Dive/history.jsonl` is readable only by you, but not encrypted. It includes text Berkelium Dive typed.

## Reporting a problem

Please report privately through the repository's security advisories, not a public issue.
