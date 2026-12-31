# Security

## What runs

| Process | Does | Internet |
|---|---|---|
| `berkelium-app` | The window, microphone, speech recognition and voice | Blocked by macOS |
| `berkelium` | Reads apps, checks rules, acts, keeps the log | Blocked by macOS |
| `berkelium-eyes` | Off unless you turn it on. Reads the words in a picture of one window, then ends | Blocked by macOS |
| `berkelium-brain` | Runs the model | Blocked by macOS |

No part of Berkelium Dive can go online. They talk through private pipes. No ports are opened. If the lock can't be applied, Berkelium Dive refuses to start.

The lock ([crates/lock](crates/lock/src/lib.rs)) is a macOS sandbox profile that denies all networking, including name lookups, local ports and the system service that downloads files for other apps. Programs started by a locked process are locked too. Apple marks this interface as deprecated but uses it widely, and browsers rely on it.

## What we defend against

- **Text on screen giving orders.** A page can tell the model to do something, and local models do sometimes listen: in our first test both models tried to open Terminal because a note said to. So the rules don't depend on the model. Risky steps need a yes from you, and nothing on screen can supply it.
- **Made-up details.** An email address or long number that is not in your request, your answers or on screen is refused before it is typed.
- **The screen changing.** Right before each click, the control's role and name are checked again. If they changed, nothing happens.
- **Losing your work.** Replacing most of a document asks first, however short it is. So does renaming or moving a file your request didn't point to, and opening one from Finder. A move counts as done only once the file is seen in its new folder.
- **Acting too soon.** Berkelium Dive thinks about a request while you are still typing or saying it, but does nothing until you send it. That early thought is not logged.
- **Seeing too much.** Pictures are off until you turn them on. Then one is taken only of the window being worked in, only when its app names almost nothing, and never in password apps or a window with a password field. It is kept in memory, not saved or logged, and gone in a moment. Words read from it are treated as unknown buttons, so clicking one asks first.
- **Approving by accident.** "Approve" ignores input for half a second after a question appears, and Return never triggers it.

## What we don't defend against

- **Actions you approve.** An approved "Send" sends.
- **Apps that are online themselves.** Berkelium Dive can operate your browser. The rules cover that. The lock doesn't.
- **Every risky button.** The word lists will miss some. An everyday word such as "Open" or "Done" can have consequences in an unusual app.
- **A tampered copy of Berkelium Dive.** Build it yourself or check the signature.
- **Someone using your account.** The log in `~/Library/Application Support/Berkelium Dive/history.jsonl` is readable only by you, but not encrypted. It includes text Berkelium Dive typed.

## Reporting a problem

Please report privately through the repository's security advisories, not a public issue.
