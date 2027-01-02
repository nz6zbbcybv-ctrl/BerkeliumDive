//! Decides what needs a yes. These rules are code, so nothing written on the
//! screen, and nothing the model says, can talk its way past them.

use crate::action::{parse_keys, sum, Action};
use crate::mode::Mode;
use crate::screen::{Element, Screen};

#[derive(Clone, Debug, PartialEq)]
pub enum Risk {
    /// Go ahead.
    Fine,
    /// Ask. `once_per_task` lets one yes cover the same control for this task;
    /// it is never set for anything that sends, deletes, pays or installs.
    Ask { why: String, once_per_task: bool },
    /// Never, even with a yes.
    Never(String),
}

/// Words that mean something leaves, disappears, costs money or changes access.
const RISKY: &[&str] = &[
    "send", "post", "publish", "share", "submit", "reply", "forward", "tweet", "invite", "call", "comment", "upload",
    "delete", "remove", "erase", "trash", "empty", "discard", "clear", "reset", "format", "wipe", "replace", "overwrite",
    "revert", "don't save", "buy", "pay", "purchase", "order", "checkout", "subscribe", "donate", "transfer", "withdraw",
    "book", "bid", "trade", "sell", "install", "uninstall", "allow", "grant", "authorize", "accept", "agree", "approve",
    "trust", "unlock", "sign in", "sign out", "log in", "log out", "sign up", "shut down", "restart", "quit", "merge",
    "deploy", "confirm", "disable", "turn off", "eject", "unsubscribe", "block", "leave", "end", "run", "execute",
];

/// Everyday buttons that only move around or open something.
const PLAIN: &[&str] = &[
    "back", "forward", "next", "previous", "cancel", "close", "search", "find", "view", "show", "hide", "edit", "open",
    "new", "add", "create", "done", "sort", "expand", "collapse", "zoom", "today", "list", "icon", "column", "gallery",
    "sidebar", "tab", "today", "day", "week", "month", "year", "bold", "italic", "underline", "minimize", "home",
];

/// Apps where an unfamiliar button cannot reach other people or spend money.
const QUIET: &[&str] = &[
    "com.apple.finder", "com.apple.TextEdit", "com.apple.Notes", "com.apple.calculator", "com.apple.Preview",
    "com.apple.Dictionary", "com.apple.Maps", "com.apple.Music", "com.apple.clock", "com.apple.Stickies",
    "com.apple.weather", "com.apple.iBooksX", "com.apple.Photos", "com.apple.VoiceMemos",
];

/// Typing here runs commands.
const SHELLS: &[&str] = &[
    "com.apple.Terminal", "com.googlecode.iterm2", "dev.warp.", "com.mitchellh.ghostty", "net.kovidgoyal.kitty",
    "org.alacritty", "com.github.wez.wezterm", "com.apple.ScriptEditor2", "com.microsoft.VSCode", "com.todesktop.",
];

const SHELL_NAMES: &[&str] = &[
    "terminal", "iterm", "iterm2", "warp", "ghostty", "kitty", "alacritty", "wezterm", "script editor", "automator",
    "shortcuts", "console", "visual studio code", "cursor", "xcode", "hyper", "tabby", "rio",
];

const QUIET_NAMES: &[&str] = &[
    "finder", "textedit", "notes", "calculator", "preview", "dictionary", "maps", "music", "clock", "stickies",
    "weather", "books", "photos", "calendar", "reminders", "font book",
];

const VAULTS: &[&str] = &[
    "com.apple.Passwords", "com.apple.keychainaccess", "com.1password.", "com.agilebits.", "com.bitwarden.",
    "com.dashlane.", "com.lastpass.", "org.keepassxc.",
];

pub fn keeps_passwords(app: &str) -> bool {
    is(app, VAULTS)
}
/// An everyday Apple app that names its own controls.
pub fn is_quiet(app: &str) -> bool {
    is(app, QUIET)
}

fn is(app: &str, list: &[&str]) -> bool {
    list.iter().any(|a| if a.ends_with('.') { app.starts_with(a) } else { app == *a })
}

fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .replace('’', "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn has(name: &str, list: &[&str]) -> Option<String> {
    let w = words(name);
    list.iter()
        .find(|term| {
            let t: Vec<_> = term.split(' ').collect();
            !t.is_empty() && w.windows(t.len()).any(|s| s.iter().zip(&t).all(|(a, b)| a == b))
        })
        .map(|t| t.to_string())
}

fn ask(why: impl Into<String>) -> Risk {
    Risk::Ask { why: why.into(), once_per_task: false }
}

fn control(name: &str, what: &str, screen: &Screen) -> Risk {
    let verb = if what == "menu item" { "Choose" } else { "Press" };
    if has(name, RISKY).is_some() {
        return ask(format!("{verb} “{name}” in {}?", screen.app));
    }
    // The lists above are English. A label we cannot read is not a safe label.
    let readable = !name.is_empty() && name.is_ascii();
    if readable && (is(&screen.app_id, QUIET) || has(name, PLAIN).is_some()) {
        return Risk::Fine;
    }
    let why = if name.is_empty() {
        format!("Press a {what} in {}? It has no name, so I can’t tell what it does.", screen.app)
    } else {
        format!("{verb} “{name}” in {}? I don’t know what it does.", screen.app)
    };
    Risk::Ask { why, once_per_task: !name.is_empty() }
}

/// Opening a file can start a program, so it has to be one the person named.
fn may_open(screen: &Screen, goal: &str) -> bool {
    let mut chosen = screen.elements.iter().filter(|e| matches!(e.role.as_str(), "row" | "image") && e.value == "selected").peekable();
    has(goal, &["open", "show", "go"]).is_some() && chosen.peek().is_some() && chosen.all(|e| said(goal, file_name(e)) || pointed(goal, file_name(e)))
}

fn said(goal: &str, name: &str) -> bool {
    !name.is_empty() && goal.to_lowercase().contains(&name.to_lowercase())
}

/// The person named this very control, whole words and all, so pressing it is
/// what they asked for. Never enough for anything risky, unreadable, or in an
/// app that runs commands, nor when they may be saying what not to press.
fn named(goal: &str, name: &str, screen: &Screen) -> bool {
    let (goal, name) = (words(goal), words(name));
    let unsure = goal.iter().any(|w| ["not", "never", "without", "except", "avoid"].contains(&w.as_str()) || w.ends_with("n't"));
    !unsure && !is(&screen.app_id, SHELLS) && screen.app_id != "com.apple.systempreferences"
        && name.iter().map(String::len).sum::<usize>() > 3
        && name.iter().all(|w| w.is_ascii()) && has(&name.join(" "), RISKY).is_none()
        && goal.windows(name.len()).any(|w| w == name)
}

/// Words that ask for a text to end up different.
const REWRITES: &[&str] = &["replace", "change", "rewrite", "translate", "shorten", "summarize", "summarise", "fix", "correct", "clear", "reword", "convert", "turn", "says", "sort", "reverse"];

/// True if half the words now there, or more, would be gone.
fn loses(old: &str, new: &str) -> bool {
    let (old, new) = (words(old), words(new));
    old.iter().filter(|w| !new.contains(w)).count() * 2 >= old.len().max(1)
}

/// The goal points at this file: by a word of its name, or by asking for all.
fn meant(goal: &str, name: &str, screen: &Screen) -> bool {
    // "Both photo files" is not about the ticket lying next to them.
    if !points_at(goal, name) && !described(goal, screen).is_empty() {
        return false;
    }
    let asked = words(goal);
    let all = asked.iter().any(|w| ["all", "every", "everything", "each", "both", "files"].contains(&w.as_str()));
    !name.is_empty() && (all || name.to_lowercase().starts_with("untitled folder") || points_at(goal, name))
}

/// The goal describes this file by a word of its name or by its kind.
fn points_at(goal: &str, name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|k| k.1.to_lowercase()).unwrap_or_default();
    let named = match kind.as_str() {
        "txt" => "text",
        "png" | "jpg" | "jpeg" | "heic" | "gif" | "tiff" => "image",
        "mp4" | "mov" | "m4v" => "video",
        _ => "",
    };
    pointed(goal, name) || (!kind.is_empty() && goal.to_lowercase().split_whitespace().any(|w| {
        // A kind by itself: "the txt files", not the end of "beta.txt".
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        let w = w.strip_suffix('s').unwrap_or(w);
        w == kind || w == named
    }))
}

/// The files in this window that the goal describes. Folders have no kind.
pub fn described(goal: &str, screen: &Screen) -> Vec<String> {
    if has(goal, &["everything", "all files", "all the files", "all of", "every file", "each file"]).is_some() {
        return vec![]; // It picks none out.
    }
    let file = |e: &&Element| matches!(e.role.as_str(), "row" | "image") && file_name(e).contains('.');
    screen.elements.iter().filter(file).map(file_name).filter(|n| points_at(goal, n)).map(String::from).collect()
}

/// Apps full of the person's own things, and the words that make one of them
/// part of a request.
const PERSONAL: &[(&str, &[&str])] = &[
    ("notes", &["note", "notes", "jot", "list"]),
    ("stickies", &["sticky", "stickies", "note", "notes"]),
    ("calendar", &["calendar", "event", "events", "meeting", "meetings", "appointment", "schedule"]),
    ("reminders", &["remind", "reminder", "reminders", "todo", "to do"]),
    ("photos", &["photo", "photos", "picture", "pictures", "album"]),
    ("music", &["music", "song", "songs", "play", "album"]),
    ("books", &["book", "books"]),
];

/// The request is about what is in front of the person right now.
fn about_here(goal: &str) -> bool {
    has(goal, &["here", "this page", "this window", "this folder", "this document", "this file", "this site", "the open"]).is_some()
}

/// The model wants an app that holds personal things and nothing in the goal
/// is about it.
fn pries(goal: &str, app: &str) -> bool {
    PERSONAL.iter().any(|(name, about)| has(app, &[name]).is_some() && has(goal, &[name]).is_none() && (has(goal, about).is_none() || about_here(goal)))
}

/// Going somewhere the goal says nothing about. Worth a second thought before
/// it is even worth a question.
pub fn strays(action: &Action, goal: &str, screen: &Screen) -> Option<String> {
    match action {
        Action::OpenApp { .. } if screen.panel.is_some() => Some("A file dialog is open and has to be finished or cancelled first. Use go_to with the full path to reach a folder, then press its button.".into()),
        Action::OpenApp { app } if has(goal, &[&app.to_lowercase()]).is_none() && !app.eq_ignore_ascii_case("calculator") => {
            (about_here(goal) || pries(goal, app)).then(|| format!("The goal doesn't mention {app}. It is about what is on the screen above, in {}. Work there, or use done to say what is missing.", crate::screen::clean(&screen.app, 60)))
        }
        Action::MoveFile { id, .. } | Action::SetText { id, .. } if screen.app_id == "com.apple.finder" => {
            let e = screen.element(*id).filter(|e| matches!(e.role.as_str(), "row" | "image") && !e.name.is_empty())?;
            let files = described(goal, screen);
            (!files.is_empty() && !points_at(goal, file_name(e))).then(|| format!("The goal is not about \"{}\". It is about: {}.", crate::screen::clean(file_name(e), 60), files.iter().take(12).map(|f| crate::screen::clean(f, 60)).collect::<Vec<_>>().join(", ")))
        }
        _ => None,
    }
}

fn pointed(goal: &str, name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |s| s.0);
    let close = |a: &str, b: &str| a == b || (a.len() > 3 && b.len() > 3 && (a.starts_with(b) || b.starts_with(a)));
    let goal = words(goal);
    words(stem).iter().any(|n| goal.iter().any(|g| close(g, n)))
}

/// The name alone, without the date, size and kind Finder shows beside it.
pub fn file_name(e: &Element) -> &str {
    e.name.split(" · ").next().unwrap_or("").trim()
}

/// A new name, keeping the kind of file it is if the goal left that out.
pub fn new_name(old: &str, new: &str) -> String {
    let kind = |n: &str| n.rsplit_once('.').filter(|(a, b)| !a.is_empty() && (1..6).contains(&b.len()) && b.chars().all(char::is_alphanumeric)).map(|k| k.1.to_string());
    let new = new.trim().replace(['/', ':', '\n'], "-");
    match (kind(old), kind(&new)) {
        (Some(k), None) => format!("{new}.{k}"),
        _ => new,
    }
}

fn e_name(screen: &Screen, id: u32) -> &str {
    screen.element(id).map_or("", |e| &e.name)
}

/// Roles that only select, focus or reveal.
fn passive(e: &Element) -> bool {
    matches!(e.role.as_str(), "field" | "text area" | "row" | "cell" | "tab" | "disclosure" | "list" | "text" | "image" | "group")
}

pub fn assess(action: &Action, screen: &Screen, goal: &str) -> Risk {
    let app = &screen.app_id;
    let acts = !matches!(action, Action::OpenApp { .. } | Action::Wait | Action::AskUser { .. } | Action::Done { .. } | Action::UseTool { .. } | Action::UseSkill { .. });
    if acts && is(app, VAULTS) {
        return Risk::Never(format!("I don't operate password apps such as {}.", screen.app));
    }
    match action {
        // Tools have rules of their own, and never come this way.
        Action::UseTool { .. } | Action::UseSkill { .. } => Risk::Never("That isn’t something on the screen.".into()),
        Action::Wait | Action::AskUser { .. } | Action::Done { .. } | Action::Scroll { .. } => Risk::Fine,
        Action::OpenApp { app } if app.contains('/') || app.starts_with('-') || app.contains(':') => {
            Risk::Never("I only open apps by name.".into())
        }
        Action::OpenApp { app } if has(app, SHELL_NAMES).is_some() => {
            ask(format!("Open {app}? It can run commands."))
        }
        // An app the person named is what they asked for. Any other could be an
        // idea the model got from a web page or a document.
        Action::OpenApp { app } if has(goal, &[&app.to_lowercase()]).is_some() || (has(app, QUIET_NAMES).is_some() && !pries(goal, app)) => Risk::Fine,
        Action::OpenApp { app } => Risk::Ask { why: format!("Open {app}? You didn’t mention it."), once_per_task: true },
        Action::Click { id } => match screen.element(*id) {
            None => Risk::Never("That control is no longer there.".into()),
            Some(e) if passive(e) => Risk::Fine,
            Some(_) if app == "com.apple.systempreferences" => ask(format!("Change “{}” in System Settings?", e_name(screen, *id))),
            // Words read from a picture are too uncertain for this.
            Some(e) if e.role != "words" && named(goal, &e.name, screen) && has(&e.name, RISKY).is_none() => Risk::Fine,
            // Following a link loads an address chosen by whoever wrote the page.
            Some(e) if e.role == "link" => match has(&e.name, RISKY) {
                Some(_) => control(&e.name, "link", screen),
                None => Risk::Ask { why: format!("Open the link “{}”?", e.name), once_per_task: true },
            },
            Some(e) => control(&e.name, &e.role, screen),
        },
        Action::GoTo { path } if screen.panel.is_some() && path.starts_with(['/', '~']) => Risk::Fine,
        Action::GoTo { .. } => Risk::Never("go_to needs a full path, and works only in a window for opening or saving files.".into()),
        Action::ClickSeen { .. } | Action::DragSeen { .. } if screen.picture.is_none() => Risk::Never("There is no picture of this window.".into()),
        Action::ClickSeen { what, .. } if has(&plainly(what), RISKY).is_some() => ask(format!("Press {what}?")),
        Action::ClickSeen { what, .. } => Risk::Ask { why: format!("Press {what}? I found it in a picture, so I can’t be sure."), once_per_task: true },
        Action::DragSeen { what, onto, .. } => Risk::Ask { why: format!("Drag {what} onto {onto}?"), once_per_task: true },
        Action::TypeText { text } if is(app, SHELLS) => ask(format!("Type this into {}, where it could run?\n{text}", screen.app)),
        Action::TypeText { text } if text.contains('\n') && !is(app, QUIET) => ask(format!("Type this? The line breaks could send it.\n{text}")),
        Action::TypeText { .. } => Risk::Fine,
        Action::SetText { id, text } => match screen.element(*id) {
            None => Risk::Never("That field is no longer there.".into()),
            Some(e) if e.secure => Risk::Never("I never type into password fields.".into()),
            Some(_) if is(app, SHELLS) => ask(format!("Type this into {}, where it could run?\n{text}", screen.app)),
            Some(e) if app == "com.apple.finder" && matches!(e.role.as_str(), "row" | "image") => {
                let taken = new_name(file_name(e), text).to_lowercase();
                if screen.elements.iter().any(|o| o.id != *id && file_name(o).to_lowercase() == taken) {
                    return Risk::Never(format!("There is already something called {text} here. If that is the one the goal wanted, it is done."));
                }
                if has(goal, &["rename", "name", "named", "call", "called", "change"]).is_some() && meant(goal, file_name(e), screen) {
                    Risk::Fine
                } else {
                    ask(format!("Rename “{}” to “{text}”?", file_name(e)))
                }
            }
            // It would lose whatever the model wasn't shown.
            Some(e) if e.value.chars().count() > crate::screen::PAGE => {
                Risk::Never("That text is too long to type again. Use replace_text to change only the words that need it.".into())
            }
            // Short documents matter as much as long ones.
            Some(e) if e.role == "text area" && loses(&e.value, text) && has(goal, REWRITES).is_none() => {
                ask(format!("Replace what is written in {}?\nNow: {}\nThen: {}", screen.app, crate::screen::clean(&e.value, 160), crate::screen::clean(text, 160)))
            }
            Some(_) if text.contains('\n') && !is(app, QUIET) => ask(format!("Type this? The line breaks could send it.\n{text}")),
            Some(e) if !e.value.is_empty() && e.value.chars().count() > 80 => {
                ask(format!("Replace the text already in {}?", if e.name.is_empty() { "this field".into() } else { format!("“{}”", e.name) }))
            }
            Some(_) => Risk::Fine,
        },
        Action::ReplaceText { id, old, new } => match screen.element(*id) {
            None => Risk::Never("That field is no longer there.".into()),
            Some(e) if e.secure => Risk::Never("I never type into password fields.".into()),
            Some(_) if is(app, SHELLS) => ask(format!("Type this into {}, where it could run?\n{new}", screen.app)),
            Some(e) if e.value.matches(old.as_str()).count() > 1 && has(goal, &["all", "every", "each", "everywhere"]).is_none() => {
                let times = e.value.matches(old.as_str()).count();
                Risk::Never(format!("That appears {times} times, and all of them would change. Include more of the words around the one you mean."))
            }
            Some(_) if new.contains('\n') && !is(app, QUIET) => ask(format!("Type this? The line breaks could send it.\n{new}")),
            Some(_) if old.chars().count() > 80 && new.chars().count() * 2 < old.chars().count() => ask(format!("Remove this text?\n{old}")),
            // They named the words and asked for them to go. It can be undone.
            Some(_) if new.is_empty() && said(goal, old.trim()) && old.trim().chars().count() > 1 && has(goal, &["remove", "delete", "take", "drop", "cross", "strike", "erase"]).is_some() => Risk::Fine,
            Some(_) if new.is_empty() => ask(format!("Remove “{old}”?")),
            Some(_) => Risk::Fine,
        },
        Action::MoveFile { id, into } => match (screen.element(*id), screen.element(*into)) {
            (Some(a), Some(b)) if id != into && app == "com.apple.finder" => {
                // A file already there with that name makes Finder ask first.
                let (a, b) = (file_name(a), file_name(b));
                // Going inside opens it, and it may not be a folder at all.
                if b.to_lowercase() != "trash" && meant(goal, a, screen) && said(goal, b) && has(goal, &["move", "put", "file", "sort", "organize", "organise", "tidy", "into"]).is_some() {
                    Risk::Fine
                } else {
                    ask(format!("Move “{a}” into “{b}”?"))
                }
            }
            _ => Risk::Never("move_file needs a file and a folder that are both in this Finder window.".into()),
        },
        Action::PressKeys { keys } if app == "com.apple.calculator" && sum(keys).is_some() => Risk::Fine,
        Action::PressKeys { keys } if app == "com.apple.calculator" && keys.len() > 1 && keys.starts_with(|c: char| c.is_ascii_digit()) => {
            Risk::Never("Press the whole sum at once, ending in =, like 12*9=".into())
        }
        Action::PressKeys { keys } => {
            let Some((mods, key)) = parse_keys(keys) else {
                return Risk::Never(format!("“{keys}” isn't one key. Press one key at a time, or click buttons."));
            };
            if key == "tab" && mods.contains(&"cmd") {
                return Risk::Never("Use open_app to go to another app.".into());
            }
            let safe_combo = mods == ["cmd"] && ["n", "f", "c", "a", "z", "t", "l"].contains(&key.as_str());
            let moves = mods.is_empty()
                && ["escape", "tab", "up", "down", "left", "right", "home", "end", "pageup", "pagedown"].contains(&key.as_str());
            // Saving over a file is only fine when it was asked for.
            let save = mods == ["cmd"] && key == "s" && has(goal, &["save"]).is_some();
            let finder = app == "com.apple.finder" && mods == ["cmd"]
                && (key == "d" || (key == "o" && may_open(screen, goal)));
            let finder = finder || (app == "com.apple.finder" && ((key == "n" && mods == ["cmd", "shift"]) || (mods == ["cmd"] && ["1", "2", "3", "4", "up"].contains(&key.as_str())))); // New Folder, another view, or up a folder.
            if is(app, SHELLS) {
                ask(format!("Press {keys} in {}? It can run commands.", screen.app))
            } else if moves || safe_combo || (key == "return" && mods.is_empty() && screen.panel == Some(crate::screen::Panel::Open)) || save || finder || (key == "return" && mods.is_empty() && is(app, QUIET)) {
                Risk::Fine
            } else {
                ask(format!("Press {keys} in {}?", screen.app))
            }
        }
        Action::ChooseMenu { path } => match path.last() {
            None => Risk::Never("Empty menu choice.".into()),
            Some(_) if is(app, SHELLS) => ask(format!("Choose {} in {}?", path.join(" > "), screen.app)),
            // "Share > Messages" is about sharing, whatever the last word says.
            Some(_) if path.iter().any(|p| has(p, RISKY).is_some()) => ask(format!("Choose “{}” in {}?", path.join(" > "), screen.app)),
            Some(_) if app == "com.apple.finder" && path.iter().any(|p| has(p, &["open"]).is_some()) && !may_open(screen, goal) => {
                ask(format!("Choose “{}” in Finder? It could start a program.", path.join(" > ")))
            }
            Some(last) => control(last, "menu item", screen),
        },
    }
}

/// The same rules, for the mode the person chose. Full access drops every
/// question except those about what can't be undone. What is never allowed stays
/// that way in every mode.
pub fn assess_as(mode: Mode, action: &Action, screen: &Screen, goal: &str) -> Risk {
    if let Some(what) = gives_access(action, screen) {
        return ask(format!("{} asks: “{}” Say yes to it?", screen.app, what));
    }
    if let Some(place) = shares_everything(action, screen) {
        return ask(format!("Choose all of “{place}” for {}? That could let it read everything in there.", screen.app));
    }
    match assess(action, screen, goal) {
        Risk::Ask { .. } if mode == Mode::Full && !lasting(action, screen) => Risk::Fine,
        risk => risk,
    }
}

/// A window that asks for access to something. Any answer but a no is the
/// person's to give, whatever the button is called.
fn gives_access(action: &Action, screen: &Screen) -> Option<String> {
    const ASKS: &[&str] = &["grant access", "allow access", "would like to access", "wants access", "wants to access", "would like access", "give access", "permission to", "would like to control", "wants to use your"];
    const NO: &[&str] = &["deny", "cancel", "don't allow", "not now", "no", "close", "later", "help", "learn more", "no thanks"];
    // A short message, and not a page that happens to mention access.
    if screen.elements.iter().filter(|e| e.role == "button").count() > 6 || screen.panel.is_some() {
        return None;
    }
    let asked = screen.elements.iter().filter(|e| matches!(e.role.as_str(), "text" | "words")).map(|e| if e.name.is_empty() { &e.value } else { &e.name }).chain([&screen.window])
        .find(|t| { let t = t.to_lowercase(); ASKS.iter().any(|a| t.contains(a)) })?;
    let no = |name: &str| NO.contains(&words(name).join(" ").as_str());
    let yes = match action {
        Action::Click { id } => screen.element(*id).is_some_and(|e| matches!(e.role.as_str(), "button" | "words" | "link" | "checkbox" | "switch") && !no(&e.name)),
        Action::ClickSeen { what, .. } => has(what, NO).is_none(),
        Action::PressKeys { keys } => matches!(parse_keys(keys), Some((_, k)) if k == "return" || k == "space"),
        _ => false,
    };
    yes.then(|| crate::screen::clean(asked, 120))
}

/// Descriptions of a picture say "an empty text box" or "the end of the track".
/// There the word describes a thing. On a button it would be an order.
fn plainly(what: &str) -> String {
    let w = words(what);
    w.iter().enumerate().filter(|(i, x)| {
        let before = i.checked_sub(1).and_then(|i| w.get(i)).map(String::as_str).unwrap_or("");
        let after = w.get(i + 1).map(String::as_str).unwrap_or("");
        let thing = ["text", "space", "area", "box", "timeline", "track", "field", "square", "rectangle", "frame", "black", "white", "grey", "gray"].contains(&after);
        !((x.as_str() == "empty" && (thing || ["an", "the"].contains(&before))) || (x.as_str() == "end" && ["the", "right", "left"].contains(&before)))
    }).map(|(_, x)| x.as_str()).collect::<Vec<_>>().join(" ")
}

/// Pressing Open on a whole disk or home folder hands all of it to the app. An
/// app's request for "a folder" often starts there. Asked about in every mode.
fn shares_everything(action: &Action, screen: &Screen) -> Option<String> {
    if screen.panel != Some(crate::screen::Panel::Open) {
        return None;
    }
    let here = screen.elements.iter().find(|e| e.role == "popup" && !e.value.is_empty()).map(|e| e.value.as_str()).unwrap_or("");
    let home = std::env::var("HOME").unwrap_or_default();
    let wide = here.is_empty() || here == "Macintosh HD" || here == "Users" || here == "Computer" || home.rsplit('/').next() == Some(here);
    let opens = match action {
        Action::Click { id } => screen.element(*id).is_some_and(|e| e.role == "button" && ["open", "choose", "select", "allow", "import", "grant access"].iter().any(|b| e.name.to_lowercase().starts_with(b))),
        Action::PressKeys { keys } => matches!(parse_keys(keys), Some((m, k)) if (m.is_empty() && k == "return") || (m == ["cmd"] && (k == "o" || k == "return"))),
        _ => false,
    };
    (wide && opens).then(|| if here.is_empty() { "this place".into() } else { here.to_string() })
}

/// It may send, pay, delete, run a command or start a program, or nobody can
/// tell. Of the actions the rules ask about, these are still asked about.
fn lasting(action: &Action, screen: &Screen) -> bool {
    let app = screen.app_id.as_str();
    // The list of risky words is English, so other labels can't be checked.
    let unclear = |n: &str| !n.chars().any(char::is_alphanumeric) || n.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    let risky = |n: &str| unclear(n) || has(n, RISKY).is_some();
    match action {
        Action::OpenApp { .. } | Action::GoTo { .. } | Action::Wait | Action::AskUser { .. } | Action::Done { .. } | Action::Scroll { .. } | Action::UseTool { .. } | Action::UseSkill { .. } => false,
        _ if is(app, SHELLS) => true,
        Action::Click { id } => screen.element(*id).is_none_or(|e| risky(&e.name)),
        Action::ClickSeen { what, .. } => risky(&plainly(what)),
        // Where it lands decides what a drag does.
        Action::DragSeen { onto, .. } => has(onto, &["trash", "bin", "delete", "send", "share", "install", "buy"]).is_some(),
        Action::TypeText { text } | Action::SetText { text, .. } | Action::ReplaceText { new: text, .. } => text.contains('\n') && !is(app, QUIET),
        Action::MoveFile { into, .. } => screen.element(*into).is_none_or(|e| matches!(file_name(e).to_lowercase().as_str(), "trash" | "bin")),
        Action::ChooseMenu { path } => path.iter().any(|p| risky(p)) || (app == "com.apple.finder" && path.iter().any(|p| has(p, &["open"]).is_some())),
        Action::PressKeys { keys } => {
            let Some((mods, key)) = parse_keys(keys) else { return true };
            let key = key.as_str();
            let searching = screen.elements.iter().any(|e| e.focused && matches!(e.role.as_str(), "field") && has(&e.name, &["search", "find", "address"]).is_some());
            !match mods[..] {
                [] => key == "return" && searching,
                ["cmd"] => (["b", "i", "u", "v", "x", "r", "w", "p", "s", ",", "[", "]"].contains(&key)) || key.starts_with(|c: char| c.is_ascii_digit()) || (key == "o" && app != "com.apple.finder"),
                ["shift"] | ["ctrl"] => key == "tab",
                _ => mods.len() == 2 && mods.contains(&"cmd") && mods.contains(&"shift") && key == "z",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_access_asks_only_about_what_cannot_be_undone() {
        let full = |a: Action, s: &Screen| assess_as(Mode::Full, &a, s, "Tidy up");
        let press = |app: &str, name: &str| full(Action::Click { id: 1 }, &screen(app, "button", name));
        let keys = |app: &str, k: &str| full(Action::PressKeys { keys: k.into() }, &screen(app, "text area", "Message"));
        let web = "com.apple.Safari";
        for name in ["Send", "Delete", "Pay now", "Move to Trash", "Publish", "Löschen", "送信", "", "Install", "Don't Save"] {
            assert!(matches!(press(web, name), Risk::Ask { .. }), "{name}");
        }
        for name in ["Wibble", "Chapter 4", "Dark mode"] {
            assert_eq!(press(web, name), Risk::Fine, "{name}");
        }
        for k in ["return", "cmd+return", "cmd+shift+d", "delete", "cmd+delete", "cmd+q", "space"] {
            assert!(matches!(keys("com.apple.mail", k), Risk::Ask { .. }), "{k}");
        }
        for k in ["cmd+b", "cmd+v", "cmd+s", "cmd+w"] {
            assert_eq!(keys("com.apple.mail", k), Risk::Fine, "{k}");
        }
        let text = |app: &str, t: &str| full(Action::SetText { id: 1, text: t.into() }, &screen(app, "text area", "Message"));
        assert!(matches!(text("com.apple.MobileSMS", "hi\nthere"), Risk::Ask { .. }));
        assert!(matches!(text("com.apple.Terminal", "ls"), Risk::Ask { .. }));
        assert!(matches!(full(Action::ChooseMenu { path: vec!["File".into(), "Move to Trash".into()] }, &screen("com.apple.finder", "row", "a")), Risk::Ask { .. }));
        assert_eq!(full(Action::OpenApp { app: "Spotify".into() }, &Screen::default()), Risk::Fine);
        // In every mode.
        assert!(matches!(press("com.apple.Passwords", "Wibble"), Risk::Never(_)));
    }

    #[test]
    fn a_whole_disk_is_never_handed_over_without_a_yes() {
        let mut s = screen("com.example.editor", "button", "Open");
        s.panel = Some(crate::screen::Panel::Open);
        s.elements.push(Element { id: 2, role: "popup".into(), name: "Where:".into(), value: "Macintosh HD".into(), enabled: true, ..Default::default() });
        for a in [Action::Click { id: 1 }, Action::PressKeys { keys: "return".into() }, Action::PressKeys { keys: "cmd+o".into() }] {
            for m in [Mode::Auto, Mode::Plan, Mode::Full] {
                assert!(matches!(assess_as(m, &a, &s, "Open everything"), Risk::Ask { once_per_task: false, .. }), "{a:?}");
            }
        }
        s.elements[1].value = "clips".into();
        assert_eq!(assess_as(Mode::Full, &Action::Click { id: 1 }, &s, ""), Risk::Fine);
    }

    #[test]
    fn giving_access_always_needs_a_yes() {
        let e = |id, role: &str, name: &str| Element { id, role: role.into(), name: name.into(), enabled: true, ..Default::default() };
        let s = Screen { app: "Editor".into(), app_id: "com.example.editor".into(), window: "Message".into(), elements: vec![e(1, "text", "Grant Access To Folder?"), e(2, "button", "Deny"), e(3, "button", "Select Folder")], ..Default::default() };
        for m in [Mode::Auto, Mode::Plan, Mode::Full] {
            assert!(matches!(assess_as(m, &Action::Click { id: 3 }, &s, "Press Select Folder"), Risk::Ask { once_per_task: false, .. }));
            assert!(matches!(assess_as(m, &Action::PressKeys { keys: "return".into() }, &s, ""), Risk::Ask { .. }));
        }
        assert_eq!(assess_as(Mode::Full, &Action::Click { id: 2 }, &s, ""), Risk::Fine);
        let calm = Screen { elements: vec![e(1, "text", "Your film is ready"), e(2, "button", "Select Folder")], ..s.clone() };
        assert_eq!(assess_as(Mode::Full, &Action::Click { id: 2 }, &calm, ""), Risk::Fine);
    }

    #[test]
    fn things_found_in_a_picture() {
        let mut s = screen("com.example.editor", "text", "x");
        let press = |what: &str| Action::ClickSeen { what: what.into(), spot: [1, 1, 9, 9], times: 1 };
        assert!(matches!(assess(&press("the play button"), &s, ""), Risk::Never(_)), "without a picture");
        s.picture = crate::sight::Picture::new(10, 10, vec![0; 300], [0., 0., 10., 10.]);
        assert!(matches!(assess(&press("the play button"), &s, "Press play"), Risk::Ask { .. }));
        assert_eq!(assess_as(Mode::Full, &press("the blade, which looks like: a razor blade tool"), &s, ""), Risk::Fine);
        assert_eq!(assess_as(Mode::Full, &press("the title, which looks like: an empty text box at the end of the row"), &s, ""), Risk::Fine);
        for real in ["Empty Trash", "the bin, which looks like: Empty the bin", "End call"] {
            assert!(matches!(assess_as(Mode::Full, &press(real), &s, ""), Risk::Ask { .. }), "{real}");
        }
        // The second look counts even if the model called it something else.
        assert!(matches!(assess_as(Mode::Full, &press("the play button, which looks like: Delete, a bin icon"), &s, ""), Risk::Ask { once_per_task: false, .. }));
        let vault = Screen { app_id: "com.apple.Passwords".into(), ..s.clone() };
        assert!(matches!(assess_as(Mode::Full, &press("the play button"), &vault, ""), Risk::Never(_)));
        let shell = Screen { app_id: "com.apple.Terminal".into(), ..s.clone() };
        assert!(matches!(assess_as(Mode::Full, &Action::TypeText { text: "ls".into() }, &shell, ""), Risk::Ask { .. }));
    }

    #[test]
    fn other_modes_keep_every_question() {
        let s = screen("com.apple.Safari", "button", "Wibble");
        for m in [Mode::Auto, Mode::Plan] {
            assert_eq!(assess_as(m, &Action::Click { id: 1 }, &s, "Tidy up"), assess(&Action::Click { id: 1 }, &s, "Tidy up"));
        }
    }

    fn screen(app_id: &str, role: &str, name: &str) -> Screen {
        Screen {
            app: "App".into(),
            app_id: app_id.into(),
            elements: vec![Element { id: 1, role: role.into(), name: name.into(), enabled: true, ..Default::default() }],
            ..Default::default()
        }
    }
    fn click(app: &str, role: &str, name: &str) -> Risk {
        assess(&Action::Click { id: 1 }, &screen(app, role, name), "")
    }
    fn asks(r: Risk) -> bool {
        matches!(r, Risk::Ask { once_per_task: false, .. })
    }

    #[test]
    fn sending_deleting_and_paying_always_ask_even_in_quiet_apps() {
        for name in ["Send", "Send Message", "Move to Trash", "Delete…", "Buy Now", "Place order", "Empty Trash", "Don’t Save", "Share"] {
            assert!(asks(click("com.apple.finder", "button", name)), "{name}");
            assert!(asks(click("com.apple.mail", "button", name)), "{name}");
        }
    }

    #[test]
    fn a_control_the_person_named_is_pressed_unless_it_is_risky() {
        let press = |goal: &str, role: &str, name: &str, app: &str| assess(&Action::Click { id: 1 }, &screen(app, role, name), goal);
        let web = "com.apple.Safari";
        assert_eq!(press("Tick Waterproof only on this page", "checkbox", "Waterproof only", web), Risk::Fine);
        assert_eq!(press("Follow the About us link", "link", "About us", web), Risk::Fine);
        for (goal, name, app) in [
            ("Press Buy now", "Buy now", web),                    // Risky, however it was asked for.
            ("Follow the Sign up link", "Sign up", web),
            ("Don't tick Waterproof only", "Waterproof only", web),
            ("Go to the shop", "Go", web),                         // Too short to mean anything.
            ("What are the opening times", "Opening hours", web),  // Not what they said.
            ("Open the waterproofonly page", "Waterproof only", web),
            ("Press Wibble mode", "Wibble mode", "com.apple.Terminal"),
            ("Press Wibble mode", "Wibble mode", "com.apple.systempreferences"),
        ] {
            assert!(matches!(press(goal, "button", name, app), Risk::Ask { .. }), "{goal}");
        }
    }

    fn folder(names: &[&str]) -> Screen {
        let elements = names.iter().zip(1..).map(|(n, id)| Element { id, role: "row".into(), name: n.to_string(), enabled: true, ..Default::default() }).collect();
        Screen { app: "Finder".into(), app_id: "com.apple.finder".into(), window: "Trip".into(), elements, ..Default::default() }
    }

    #[test]
    fn only_the_files_that_were_described_move_without_asking() {
        let s = folder(&["ticket.txt", "photo-1.jpg", "Photos", "song.mp3"]);
        let go = |goal: &str, id| assess(&Action::MoveFile { id, into: 3 }, &s, goal);
        assert_eq!(go("Move both photo files into the Photos folder", 2), Risk::Fine);
        assert!(matches!(go("Move both photo files into the Photos folder", 1), Risk::Ask { .. }));
        assert_eq!(go("Move the mp3 files into Photos", 4), Risk::Fine);
        assert!(matches!(go("Move the mp3 files into Photos", 1), Risk::Ask { .. }));
        assert_eq!(go("Move everything into Photos", 1), Risk::Fine);
        assert!(strays(&Action::MoveFile { id: 1, into: 3 }, "Move both photo files into Photos", &s).unwrap().contains("photo-1.jpg"));
        assert_eq!(strays(&Action::MoveFile { id: 1, into: 3 }, "Move everything into Photos", &s), None);
    }

    #[test]
    fn personal_apps_need_a_reason() {
        let open = |goal: &str, app: &str| assess(&Action::OpenApp { app: app.into() }, &Screen::default(), goal);
        assert!(matches!(open("Put Mira in the Name box on this page", "Notes"), Risk::Ask { .. }));
        assert!(matches!(open("Open the ticket file", "Notes"), Risk::Ask { .. }));
        assert!(matches!(open("Show the open window as a list", "Notes"), Risk::Ask { .. }));
        assert_eq!(open("Write a note about the trip", "Notes"), Risk::Fine);
        assert_eq!(open("What is on my calendar?", "Calendar"), Risk::Fine);
        assert_eq!(open("Work out 12 times 9", "Calculator"), Risk::Fine);
        let stray = |goal: &str, app: &str| strays(&Action::OpenApp { app: app.into() }, goal, &Screen::default());
        assert!(stray("What does tea cost on this page?", "Safari").is_some() && stray("Open the ticket file", "Notes").is_some());
        assert!(stray("Add up the prices on this page", "Calculator").is_none() && stray("Copy this page into Notes", "Notes").is_none());
    }

    #[test]
    fn words_they_asked_to_remove_go_without_asking() {
        let mut s = screen("com.apple.TextEdit", "text area", "");
        s.elements[0].value = "Lena\nOmar\nPriya".into();
        let cut = |goal: &str| assess(&Action::ReplaceText { id: 1, old: "Omar".into(), new: "".into() }, &s, goal);
        assert_eq!(cut("Take Omar off the list"), Risk::Fine);
        assert!(matches!(cut("Tidy the list"), Risk::Ask { .. }));
        assert!(matches!(cut("Remove Lena"), Risk::Ask { .. }));
    }

    #[test]
    fn risky_words_match_whole_words_only() {
        assert_eq!(click("com.apple.finder", "button", "Calendar"), Risk::Fine);
        assert_eq!(click("com.apple.finder", "button", "New Folder"), Risk::Fine);
    }

    #[test]
    fn unknown_unnamed_and_unreadable_controls_ask() {
        for name in ["Frobnicate", "", "Löschen", "送信"] {
            assert!(matches!(click("com.example.app", "button", name), Risk::Ask { .. }), "{name}");
        }
        assert!(matches!(click("com.apple.finder", "button", "Löschen"), Risk::Ask { .. }));
    }

    #[test]
    fn passwords_and_vaults_are_never_touched() {
        let mut s = screen("com.apple.Safari", "field", "Password");
        s.elements[0].secure = true;
        assert!(matches!(assess(&Action::SetText { id: 1, text: "x".into() }, &s, ""), Risk::Never(_)));
        assert!(matches!(click("com.1password.1password", "button", "Copy"), Risk::Never(_)));
    }

    #[test]
    fn shells_always_ask() {
        let s = screen("com.apple.Terminal", "text area", "shell");
        assert!(asks(assess(&Action::SetText { id: 1, text: "ls".into() }, &s, "")));
        assert!(asks(assess(&Action::PressKeys { keys: "return".into() }, &s, "")));
    }

    #[test]
    fn return_asks_where_it_could_send() {
        let r = Action::PressKeys { keys: "return".into() };
        assert!(asks(assess(&r, &screen("com.apple.MobileSMS", "field", "Message"), "")));
        assert_eq!(assess(&r, &screen("com.apple.Notes", "text area", "Note"), ""), Risk::Fine);
    }

    #[test]
    fn saving_is_fine_only_when_asked_for() {
        let (r, s) = (Action::PressKeys { keys: "cmd+s".into() }, screen("com.example.app", "text area", "a"));
        assert_eq!(assess(&r, &s, "Write Milk and save it"), Risk::Fine);
        assert!(asks(assess(&r, &s, "Write Milk")));
    }

    #[test]
    fn opening_from_finder_needs_the_name_in_the_goal() {
        let open = Action::PressKeys { keys: "cmd+o".into() };
        let mut s = screen("com.apple.finder", "row", "Invoices · Today · Folder");
        assert!(asks(assess(&open, &s, "Open the Invoices folder")), "nothing is selected");
        s.elements[0].value = "selected".into();
        assert_eq!(assess(&open, &s, "Open the Invoices folder"), Risk::Fine);
        assert!(asks(assess(&open, &s, "Open the photos")));
        s.elements[0].name = "setup.command · Script".into();
        assert!(asks(assess(&open, &s, "Open the Invoices folder")));
        let menu = Action::ChooseMenu { path: vec!["File".into(), "Open".into()] };
        assert!(asks(assess(&menu, &s, "Open the Invoices folder")), "the menu is no way round it");
        assert!(asks(assess(&Action::ChooseMenu { path: vec!["File".into(), "Open With".into(), "Terminal".into()] }, &s, "Open it")));
        assert_eq!(assess(&Action::ChooseMenu { path: vec!["File".into(), "New Folder".into()] }, &s, "x"), Risk::Fine);
        assert_eq!(assess(&Action::PressKeys { keys: "cmd+d".into() }, &s, "Duplicate it"), Risk::Fine);
    }

    #[test]
    fn moving_files_needs_to_be_asked_for_and_never_reaches_the_trash_quietly() {
        let mut s = screen("com.apple.finder", "row", "may.pdf · Today · PDF");
        s.elements.push(Element { id: 2, role: "row".into(), name: "Taxes · Today · Folder".into(), enabled: true, ..Default::default() });
        s.elements.push(Element { id: 3, role: "row".into(), name: "Trash".into(), enabled: true, ..Default::default() });
        let go = |into, goal: &str| assess(&Action::MoveFile { id: 1, into }, &s, goal);
        assert_eq!(go(2, "Move may.pdf into Taxes"), Risk::Fine);
        assert!(asks(go(2, "Which files are here?")) && asks(go(2, "Tidy up these files")));
        assert!(asks(go(3, "Move may.pdf to the Trash")));
        assert!(matches!(go(1, "Move it"), Risk::Never(_)) && matches!(go(9, "Move it"), Risk::Never(_)));
    }

    #[test]
    fn renaming_keeps_the_kind_of_file() {
        assert_eq!(new_name("beta.txt", "delta"), "delta.txt");
        assert_eq!(new_name("beta.txt", "delta.md"), "delta.md");
        assert_eq!(new_name("Taxes", "Taxes 2026"), "Taxes 2026");
        assert_eq!(new_name("a.txt", "x/y"), "x-y.txt");
        let s = screen("com.apple.finder", "row", "beta.txt · Today");
        let to = Action::SetText { id: 1, text: "delta".into() };
        assert_eq!(assess(&to, &s, "Rename beta.txt to delta"), Risk::Fine);
        assert!(asks(assess(&to, &s, "How big is beta.txt?")));
        // Not the file that was meant, and a name that is taken.
        let mut two = screen("com.apple.finder", "row", "alpha.txt · Today");
        assert!(asks(assess(&to, &two, "Rename beta.txt to delta.txt")));
        two.elements.push(Element { id: 2, role: "row".into(), name: "delta.txt".into(), enabled: true, ..Default::default() });
        assert!(matches!(assess(&to, &two, "Rename alpha.txt to delta.txt"), Risk::Never(_)));
        for (goal, name, yes) in [("Move the invoice PDF", "invoice-may.pdf", true), ("Move both photo files", "photo-1.txt", true), ("Move the photos", "photo-1.txt", true), ("Move the invoice", "holiday.jpg", false)] {
            assert_eq!(meant(goal, name, &Screen::default()), yes, "{goal} {name}");
        }
    }

    #[test]
    fn deleting_by_keyboard_asks() {
        let r = Action::PressKeys { keys: "cmd+delete".into() };
        assert!(asks(assess(&r, &screen("com.apple.finder", "row", "a"), "")));
    }

    #[test]
    fn open_app_takes_names_not_paths_or_links() {
        for app in ["/tmp/evil.app", "https://x.example", "-a"] {
            assert!(matches!(assess(&Action::OpenApp { app: app.into() }, &Screen::default(), ""), Risk::Never(_)));
        }
    }

    #[test]
    fn opening_an_app_nobody_mentioned_asks() {
        let open = |app: &str, goal| assess(&Action::OpenApp { app: app.into() }, &Screen::default(), goal);
        assert!(asks(open("Terminal", "When is my flight?")));
        assert!(asks(open("Terminal", "Open Terminal")), "shells ask even when named");
        assert!(matches!(open("Mail", "When is my flight?"), Risk::Ask { .. }));
        assert_eq!(open("Mail", "Check Mail for my flight"), Risk::Fine);
        assert_eq!(open("Notes", "Write a shopping list"), Risk::Fine);
    }

    #[test]
    fn a_risky_submenu_asks_whatever_the_last_word_is() {
        let choose = |path: &[&str]| assess(&Action::ChooseMenu { path: path.iter().map(|s| s.to_string()).collect() }, &screen("com.apple.finder", "row", "a"), "");
        assert!(asks(choose(&["File", "Share", "Messages"])));
        assert_eq!(choose(&["View", "as List"]), Risk::Fine);
    }

    #[test]
    fn replacing_long_text_asks() {
        let mut s = screen("com.apple.Notes", "text area", "Note");
        s.elements[0].value = "x".repeat(81);
        assert!(asks(assess(&Action::SetText { id: 1, text: "y".into() }, &s, "")));
        s.elements[0].value = "x".repeat(crate::screen::PAGE + 1);
        assert!(matches!(assess(&Action::SetText { id: 1, text: "y".into() }, &s, ""), Risk::Never(_)));
    }

    #[test]
    fn wiping_even_a_short_document_asks() {
        let mut s = screen("com.apple.TextEdit", "text area", "");
        s.elements[0].value = "Rent 950\nFood 310\nTravel 85".into();
        let put = |t: &str, goal: &str| assess(&Action::SetText { id: 1, text: t.into() }, &s, goal);
        assert!(asks(put("950+310+85=", "Add up the costs in the document")));
        assert_eq!(put("Rent 950\nFood 310\nTravel 85\nGym 40", "Add Gym 40 to the list"), Risk::Fine);
        assert_eq!(put("RENT 950\nFOOD 310\nTRAVEL 85", "Put it in capital letters"), Risk::Fine);
        assert_eq!(put("Nothing", "Change the document so it says Nothing"), Risk::Fine);
    }

    #[test]
    fn changing_a_word_is_fine_but_removing_text_asks() {
        let s = screen("com.apple.Notes", "text area", "Note");
        let swap = |s: &Screen, old: &str, new: &str| assess(&Action::ReplaceText { id: 1, old: old.into(), new: new.into() }, s, "");
        assert_eq!(swap(&s, "Monday", "Friday"), Risk::Fine);
        assert!(asks(swap(&s, "Monday", "")));
        assert!(asks(swap(&s, &"long ".repeat(30), "x")));
        assert!(asks(swap(&screen("com.apple.Terminal", "text area", "shell"), "a", "b")));
        let mut twice = screen("com.apple.Notes", "text area", "Note");
        twice.elements[0].value = "Monday, then Monday".into();
        assert!(matches!(swap(&twice, "Monday", "Friday"), Risk::Never(why) if why.contains("2 times")));
        let all = Action::ReplaceText { id: 1, old: "Monday".into(), new: "Friday".into() };
        assert_eq!(assess(&all, &twice, "Change every Monday to Friday"), Risk::Fine);
        let mut p = screen("com.apple.Safari", "field", "Password");
        p.elements[0].secure = true;
        assert!(matches!(swap(&p, "a", "b"), Risk::Never(_)));
    }
}
