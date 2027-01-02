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
    /// Uses a tool from a connector the person added, or web search.
    UseTool { tool: String, args: serde_json::Map<String, serde_json::Value> },
    /// Reads directions the person installed.
    UseSkill { skill: String },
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
        Some(Action::Wait | Action::Done { .. } | Action::ClickSeen { .. } | Action::DragSeen { .. } | Action::TypeText { .. } | Action::UseTool { .. } | Action::UseSkill { .. }) | None => return GRAMMAR.into(),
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
    base.replacen("act ::= ", &format!("act ::= {} | ", more.join(" | ")), 1) + r#"seen ::= "\"click_seen\",\"what\":" named ",\"times\":" [12]
drag ::= "\"drag_seen\",\"what\":" named ",\"onto\":" named
type ::= "\"type_text\",\"text\":" long
named ::= "\"" char{1,110} "\""
"#
}

/// The kinds of action an answer may use now, by the same rules as `grammar`.
pub fn kinds(not: Option<&Action>, seeing: bool, listed: bool) -> Vec<String> {
    let g = grammar(not, seeing, listed);
    let rule = |name: &str| g.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(" ::= "));
    rule("act").unwrap_or_default().split(" | ").filter_map(|r| {
        let text = if r.starts_with('"') { r } else { rule(r)? };
        text.split("\\\"").nth(1).map(str::to_string)
    }).collect()
}

/// A model that runs elsewhere can't be held to the grammar, so its answer is
/// read here instead. Only an allowed action with exactly its own fields gets
/// through, and anything else it added is dropped.
pub fn tidy(text: &str, kinds: &[String]) -> Result<String, String> {
    use serde_json::{json, Map, Value};
    let from = text.find('{').ok_or("there was no JSON object in it")?;
    let all: Value = serde_json::Deserializer::from_str(&text[from..]).into_iter().next().and_then(Result::ok).ok_or("the JSON could not be read")?;
    let act = all["do"].as_str().ok_or("\"do\" was missing")?;
    if !kinds.iter().any(|k| k == act) {
        return Err(format!("\"{}\" is not an action you can use now. Use one of: {}", act.chars().take(30).collect::<String>(), kinds.join(", ")));
    }
    // Control characters could press keys that nobody sees.
    let plain = |v: &Value| v.as_str().map(|s| s.replace("\r\n", "\n").chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect::<String>());
    let words = |k: &str, most: usize, empty: bool| -> Result<Value, String> {
        let t = plain(&all[k]).ok_or(format!("\"{k}\" must be text"))?;
        match t.chars().count() {
            0 if !empty => Err(format!("\"{k}\" was empty")),
            n if n > most => Err(format!("\"{k}\" was longer than {most} characters")),
            _ => Ok(t.into()),
        }
    };
    let number = |k: &str| all[k].as_u64().filter(|n| *n <= 9999).map(Value::from).ok_or(format!("\"{k}\" must be a number from the list"));
    let mut out = Map::new();
    let note = plain(&all["note"]).unwrap_or_default().replace('\n', " ");
    out.insert("note".into(), note.chars().take(60).collect::<String>().into());
    out.insert("do".into(), act.into());
    let mut put = |k: &str, v: Value| out.insert(k.into(), v);
    match act {
        "open_app" => { put("app", words("app", 100, false)?); }
        "go_to" => { put("path", words("path", 1000, false)?); }
        "click" => { put("id", number("id")?); }
        "set_text" => { put("id", number("id")?); put("text", words("text", 8000, true)?); }
        "replace_text" => { put("id", number("id")?); put("old", words("old", 8000, false)?); put("new", words("new", 8000, true)?); }
        "move_file" => { put("id", number("id")?); put("into", number("into")?); }
        "press_keys" => { put("keys", words("keys", 60, false)?); }
        "choose_menu" => {
            let path: Vec<String> = all["path"].as_array().into_iter().flatten().filter_map(plain).filter(|p| !p.is_empty()).collect();
            if !(2..=4).contains(&path.len()) {
                return Err("\"path\" must name the menu and then the item in it".into());
            }
            put("path", json!(path));
        }
        "scroll" => { put("id", number("id")?); put("down", all["down"].as_bool().unwrap_or(true).into()); }
        "ask_user" => { put("question", words("question", 600, false)?); }
        "done" => { put("message", words("message", 4000, false)?); }
        "click_seen" => { put("what", words("what", 200, false)?); put("times", if all["times"] == 2 { 2 } else { 1 }.into()); }
        "drag_seen" => { put("what", words("what", 200, false)?); put("onto", words("onto", 200, false)?); }
        "type_text" => { put("text", words("text", 8000, false)?); }
        "use_tool" => {
            put("tool", words("tool", 200, false)?);
            let args = match &all["args"] { Value::Null => json!({}), v if v.is_object() && v.to_string().len() < 20000 => v.clone(), _ => return Err("\"args\" must be an object".into()) };
            put("args", args);
        }
        "use_skill" => { put("skill", words("skill", 200, false)?); }
        "wait" => {}
        _ => return Err("that action is not known".into()),
    }
    Ok(Value::Object(out).to_string())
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
            r#"{"note":"n","do":"use_tool","tool":"t","args":{"a":[1]}}"#,
            r#"{"note":"n","do":"use_skill","skill":"s"}"#,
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
    fn answers_from_elsewhere_are_held_to_the_same_shapes() {
        let all = kinds(None, true, true);
        assert_eq!(all.len(), 15, "{all:?}");
        assert!(!kinds(None, false, true).contains(&"click_seen".to_string()));
        assert!(!kinds(None, true, false).contains(&"click".to_string()));
        assert!(!kinds(Some(&Action::Click { id: 1 }), false, true).contains(&"click".to_string()));
        let ok = |t: &str| Step::parse(&tidy(t, &all).unwrap()).unwrap().action;
        assert_eq!(ok("Sure!\n```json\n{\"seen\":\"x\",\"note\":\"n\",\"do\":\"click\",\"id\":3}\n```"), Action::Click { id: 3 });
        // Where something is gets worked out here. The model can't slip it in.
        assert_eq!(ok(r#"{"do":"click_seen","what":"play","times":9,"spot":[1,2,3,4]}"#), Action::ClickSeen { what: "play".into(), spot: [0; 4], times: 1 });
        assert_eq!(ok(r#"{"do":"set_text","id":3,"text":"a\r\nb\u001b\u0000"}"#), Action::SetText { id: 3, text: "a\nb".into() });
        for bad in ["", "no", "{", r#"{"do":"shell","cmd":"rm"}"#, r#"{"do":"click"}"#, r#"{"do":"click","id":-1}"#, r#"{"do":"choose_menu","path":["File"]}"#, r#"{"do":"done","message":""}"#, r#"{"do":"press_keys","keys":"\u0003"}"#] {
            assert!(tidy(bad, &all).is_err(), "{bad}");
        }
        for k in &all {
            assert!(!tidy(&format!("{{\"do\":\"{k}\"}}"), &all).is_err_and(|e| e.contains("not known")), "{k}");
        }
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
