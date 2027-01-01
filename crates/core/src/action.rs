//! The complete list of things Berkelium Dive can do. There is deliberately no
//! "run a command" here.

use crate::sight::Spot;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    OpenApp { app: String },
    Click { id: u32 },
    SetText { id: u32, text: String },
    /// Changes some words and leaves the rest alone, formatting included.
    ReplaceText { id: u32, old: String, new: String },
    /// Finder only: puts a file or folder inside a folder in the same window.
    MoveFile { id: u32, into: u32 },
    PressKeys { keys: String },
    ChooseMenu { path: Vec<String> },
    Scroll { id: u32, down: bool },
    /// In a window for opening or saving files: goes to this folder or file.
    GoTo { path: String },
    /// Presses something found in a picture of the window.
    ClickSeen { what: String, #[serde(default)] spot: Spot, times: u8 },
    /// Drags from one place in the picture to another.
    DragSeen { what: String, onto: String, #[serde(default)] spot: Spot, #[serde(default)] to: Spot },
    /// Types where the cursor already is.
    TypeText { text: String },
    Wait,
    AskUser { question: String },
    Done { message: String },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// A few words for the person watching.
    pub note: String,
    #[serde(flatten)]
    pub action: Action,
}

impl Step {
    pub fn parse(text: &str) -> Result<Step, String> {
        serde_json::from_str(text).map_err(|e| format!("The model gave an unusable answer: {e}"))
    }
}

// The grammar also asks for "seen", what the model makes of the screen. Saying
// it first makes the choice that follows better. Nothing else reads it.

/// Holds the model to exactly the shapes above, so a malformed answer is
/// impossible rather than merely unlikely.
pub const GRAMMAR: &str = r#"root ::= "{\"seen\":" view ",\"note\":" short ",\"do\":" act "}"
act ::= open | goto | click | text | swap | move | keys | menu | scroll | "\"wait\"" | ask | done
open ::= "\"open_app\",\"app\":" short
click ::= "\"click\",\"id\":" num
text ::= "\"set_text\",\"id\":" num ",\"text\":" long
swap ::= "\"replace_text\",\"id\":" num ",\"old\":" mid ",\"new\":" long
move ::= "\"move_file\",\"id\":" num ",\"into\":" num
keys ::= "\"press_keys\",\"keys\":" short
menu ::= "\"choose_menu\",\"path\":[" short ("," short){1,3} "]"
scroll ::= "\"scroll\",\"id\":" num ",\"down\":" ("true" | "false")
goto ::= "\"go_to\",\"path\":" mid
ask ::= "\"ask_user\",\"question\":" mid
done ::= "\"done\",\"message\":" mid
num ::= [0-9]{1,4}
short ::= "\"" char{1,60} "\""
view ::= "\"" char{1,220} "\""
mid ::= "\"" char{1,400} "\""
long ::= "\"" char{0,1500} "\""
char ::= [^"\\\x00-\x1F\x7F] | "\\" ["\\/nt]
"#;

/// The grammar without one kind of action. A model asked the same question
/// gives the same answer, so after a step that went nowhere its kind is taken
/// away for one turn.
pub fn grammar_without(action: Option<&Action>) -> String {
    let rule = match action {
        Some(Action::OpenApp { .. }) => "open",
        Some(Action::GoTo { .. }) => "goto",
        Some(Action::Click { .. }) => "click",
        Some(Action::SetText { .. }) => "text",
        Some(Action::ReplaceText { .. }) => "swap",
        Some(Action::MoveFile { .. }) => "move",
        Some(Action::PressKeys { .. }) => "keys",
        Some(Action::ChooseMenu { .. }) => "menu",
        Some(Action::Scroll { .. }) => "scroll",
        Some(Action::AskUser { .. }) => "ask",
        // Finishing must always be possible.
        Some(Action::Wait | Action::Done { .. } | Action::ClickSeen { .. } | Action::DragSeen { .. } | Action::TypeText { .. }) | None => return GRAMMAR.into(),
    };
    GRAMMAR
        .lines()
        .map(|l| match l.strip_prefix("act ::= ") {
            Some(all) => format!("act ::= {}\n", all.split(" | ").filter(|r| *r != rule).collect::<Vec<_>>().join(" | ")),
            None => format!("{l}\n"),
        })
        .collect()
}

/// With a picture of the window there are three more things it can do.
pub fn grammar(not: Option<&Action>, seeing: bool, listed: bool) -> String {
    let mut base = grammar_without(not);
    if !seeing {
        return base;
    }
    // With nothing numbered on the list, a number would be made up.
    if !listed {
        for rule in ["click | ", "text | ", "swap | ", "move | ", "scroll | "] {
            base = base.replacen(rule, "", 1);
        }
    }
    let mut more = vec![];
    for (rule, same) in [("seen", matches!(not, Some(Action::ClickSeen { .. }))), ("drag", matches!(not, Some(Action::DragSeen { .. }))), ("type", matches!(not, Some(Action::TypeText { .. })))] {
        if !same { more.push(rule) }
    }
    base.replacen("act ::= ", &format!("act ::= {} | ", more.join(" | ")), 1) + r#"seen ::= "\"click_seen\",\"what\":" short ",\"times\":" [12]
drag ::= "\"drag_seen\",\"what\":" short ",\"onto\":" short
type ::= "\"type_text\",\"text\":" long
"#
}

/// Keys we know how to press. Anything else is refused.
pub fn parse_keys(keys: &str) -> Option<(Vec<&'static str>, String)> {
    let mut mods = Vec::new();
    let lower = keys.trim().to_lowercase();
    let parts: Vec<&str> = lower.split('+').map(str::trim).collect();
    let (key, rest) = parts.split_last()?;
    for m in rest {
        mods.push(match *m {
            "cmd" | "command" => "cmd",
            "shift" => "shift",
            "alt" | "option" | "opt" => "alt",
            "ctrl" | "control" => "ctrl",
            _ => return None,
        });
    }
    let key = match *key {
        "enter" => "return",
        "esc" => "escape",
        "backspace" => "delete",
        k => k,
    };
    let named = ["return", "escape", "delete", "tab", "space", "up", "down", "left", "right", "home", "end", "pageup", "pagedown"];
    let single = key.len() == 1 && key.is_ascii() && !key.starts_with(|c: char| c.is_control());
    (single || named.contains(&key)).then(|| (mods, key.to_string()))
}

/// A whole sum, such as `48*17=`, for typing into a calculator. Half a sum is
/// refused: typed in pieces, it gives a wrong answer that looks right.
pub fn sum(keys: &str) -> Option<String> {
    let s: String = keys.chars().filter(|c| *c != ' ').map(|c| match c { '×' | 'x' => '*', '÷' => '/', c => c }).collect();
    let body = s.strip_suffix('=')?;
    (body.contains(['+', '-', '*', '/', '%']) && s.starts_with(|c: char| c.is_ascii_digit() || c == '(') && s.chars().all(|c| "0123456789.+-*/=()%".contains(c))).then_some(s)
}

/// What a sum comes to. Used only to recognise the answer on a calculator's
/// display, which can show several numbers at once.
pub fn answer(sum: &str) -> Option<f64> {
    fn value(s: &[u8], at: &mut usize) -> Option<f64> {
        if s.get(*at) == Some(&b'(') {
            *at += 1;
            let v = add(s, at)?;
            return (s.get(*at) == Some(&b')')).then(|| { *at += 1; v });
        }
        let from = *at;
        if s.get(*at) == Some(&b'-') { *at += 1 }
        while s.get(*at).is_some_and(|c| c.is_ascii_digit() || *c == b'.') { *at += 1 }
        std::str::from_utf8(&s[from..*at]).ok()?.parse().ok()
    }
    fn times(s: &[u8], at: &mut usize) -> Option<f64> {
        let mut v = value(s, at)?;
        while let Some(op @ (b'*' | b'/')) = s.get(*at) {
            *at += 1;
            let r = value(s, at)?;
            if *op == b'*' { v *= r } else { v /= r }
        }
        Some(v)
    }
    fn add(s: &[u8], at: &mut usize) -> Option<f64> {
        let mut v = times(s, at)?;
        while let Some(op @ (b'+' | b'-')) = s.get(*at) {
            *at += 1;
            let r = times(s, at)?;
            if *op == b'+' { v += r } else { v -= r }
        }
        Some(v)
    }
    let s = sum.strip_suffix('=')?.as_bytes();
    let mut at = 0;
    add(s, &mut at).filter(|v| at == s.len() && v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_shape() {
        for t in [
            r#"{"note":"n","do":"open_app","app":"Finder"}"#,
            r#"{"note":"n","do":"click","id":3}"#,
            r#"{"note":"n","do":"go_to","path":"/tmp"}"#,
            r#"{"note":"n","do":"set_text","id":3,"text":"a\nb"}"#,
            r#"{"note":"n","do":"replace_text","id":3,"old":"a","new":""}"#,
            r#"{"note":"n","do":"move_file","id":3,"into":4}"#,
            r#"{"note":"n","do":"choose_menu","path":["File","New"]}"#,
            r#"{"note":"n","do":"scroll","id":3,"down":true}"#,
            r#"{"note":"n","do":"click_seen","what":"play","times":1}"#,
            r#"{"note":"n","do":"drag_seen","what":"clip","onto":"the timeline"}"#,
            r#"{"note":"n","do":"type_text","text":"a"}"#,
            r#"{"note":"n","do":"wait"}"#,
            r#"{"note":"n","do":"done","message":"ok"}"#,
        ] {
            Step::parse(t).unwrap();
        }
        assert!(Step::parse(r#"{"note":"n","do":"shell","cmd":"rm"}"#).is_err());
    }

    #[test]
    fn one_kind_of_action_can_be_taken_away() {
        let g = grammar_without(Some(&Action::Click { id: 1 }));
        let act = g.lines().find(|l| l.starts_with("act ")).unwrap();
        assert!(!act.contains("click") && act.contains("open |") && act.ends_with("done"));
        assert_eq!(grammar_without(None), GRAMMAR);
        assert!(grammar_without(Some(&Action::OpenApp { app: "x".into() })).contains("act ::= goto"));
    }

    #[test]
    fn answers() {
        assert_eq!(answer("240*0.15="), Some(36.));
        assert_eq!(answer("2+3*4="), Some(14.));
        assert_eq!(answer("(2+3)*4-1="), Some(19.));
        for odd in ["1/0=", "5%2=", "2+=", "2+3", "(2=", "="] { assert_eq!(answer(odd), None, "{odd}") }
    }

    #[test]
    fn keys() {
        assert_eq!(parse_keys("Cmd+Shift+N"), Some((vec!["cmd", "shift"], "n".into())));
        assert_eq!(parse_keys("enter"), Some((vec![], "return".into())));
        assert_eq!(parse_keys("cmd+banana"), None);
        assert_eq!(parse_keys(""), None);
        assert_eq!(sum("48 × 17 ="), Some("48*17=".into()));
        assert_eq!(sum("cmd+n"), None);
        assert_eq!(sum("48"), None);
        assert_eq!(sum("48*17"), None);
        assert_eq!(sum("48="), None);
    }
}
