#![cfg(target_os = "macos")]
//! The real model working through whole tasks in two tiny pretend apps.
//! cargo test --release -p berkelium-host --test whole_tasks -- --ignored --nocapture

use berkelium_core::log::Log;
use berkelium_core::*;
use berkelium_host::{brain::Brain, models};

#[derive(Default)]
struct Pretend {
    app: String,
    left: Option<(f64, char)>,
    display: String,
    fresh: bool,
    files: Vec<String>,
    chosen: Option<usize>,
    trashed: Vec<String>,
}

const KEYS: [&str; 17] = ["7", "8", "9", "Divide", "4", "5", "6", "Multiply", "1", "2", "3", "Subtract", "0", "Point", "Add", "Equals", "All Clear"];

impl Pretend {
    fn press(&mut self, key: &str) {
        let now: f64 = self.display.parse().unwrap_or(0.);
        let solve = |left: Option<(f64, char)>| match left {
            Some((a, '×')) => a * now,
            Some((a, '÷')) => a / now,
            Some((a, '-')) => a - now,
            Some((a, '+')) => a + now,
            _ => now,
        };
        match key {
            "All Clear" => (self.left, self.display) = (None, "0".into()),
            "Equals" => (self.display, self.left, self.fresh) = (solve(self.left).to_string(), None, true),
            "Multiply" | "Divide" | "Add" | "Subtract" => {
                let op = match key { "Multiply" => '×', "Divide" => '÷', "Add" => '+', _ => '-' };
                (self.left, self.fresh) = (Some((solve(self.left), op)), true);
            }
            digit => {
                if self.fresh || self.display == "0" { self.display.clear() }
                self.fresh = false;
                self.display += if digit == "Point" { "." } else { digit };
            }
        }
    }
}

impl Desktop for Pretend {
    fn look(&mut self) -> Result<Screen, String> {
        let mut s = Screen { app: self.app.clone(), window: self.app.clone(), menus: ["File", "Edit", "View", "Window", "Help"].map(String::from).to_vec(), ..Default::default() };
        let mut add = |role: &str, name: &str, value: &str| {
            let id = s.elements.len() as u32 + 1;
            s.elements.push(Element { id, role: role.into(), name: name.into(), value: value.into(), enabled: true, ..Default::default() });
        };
        if self.app == "Calculator" {
            s.app_id = "com.apple.calculator".into();
            add("text", "Input", &self.display);
            KEYS.iter().for_each(|k| add("button", k, ""));
        } else {
            s.app_id = "com.apple.finder".into();
            add("button", "Back", "");
            for (i, f) in self.files.iter().enumerate() {
                add("row", f, if self.chosen == Some(i) { "selected" } else { "" });
            }
        }
        Ok(s)
    }
    fn act(&mut self, a: &Action, seen: &Screen) -> Result<(), String> {
        match a {
            Action::OpenApp { app } if app == "Calculator" || app == "Finder" => self.app = app.clone(),
            Action::Click { id } => {
                let e = seen.element(*id).ok_or("gone")?;
                match e.role.as_str() {
                    "button" if self.app == "Calculator" => self.press(&e.name.clone()),
                    "row" => self.chosen = self.files.iter().position(|f| *f == e.name),
                    _ => {}
                }
            }
            Action::PressKeys { keys } if self.app == "Calculator" => {
                self.press("All Clear");
                for c in berkelium_core::action::sum(keys).ok_or("Nothing happened.")?.chars() {
                    let key = match c { '*' => "Multiply".into(), '/' => "Divide".into(), '+' => "Add".into(), '-' => "Subtract".into(), '=' => "Equals".into(), '.' => "Point".into(), d => d.to_string() };
                    self.press(&key);
                }
            }
            Action::ChooseMenu { path } if self.app == "Finder" && path[0] == "File" => match path[1].trim_end_matches('…') {
                "New Folder" => self.files.push("untitled folder".into()),
                "Move to Trash" => {
                    let i = self.chosen.take().ok_or("That is turned off right now.")?;
                    self.trashed.push(self.files.remove(i));
                }
                other => return Err(format!("There is no \"{other}\" here. Choices: New Folder, Open, Move to Trash, Get Info")),
            },
            other => return Err(format!("Nothing happened: {other:?}")),
        }
        Ok(())
    }
    fn taken_over(&mut self) -> bool { false }
    fn resume(&mut self) {}
    fn settle(&mut self) {}
}

struct Person { says: Answer, asked: Vec<String>, notes: Vec<String> }
impl Session for Person {
    fn event(&mut self, e: Event) { if let Event::Step { note } = e { self.notes.push(note) } }
    fn ask(&mut self, q: Question) -> Answer { self.asked.push(format!("{q:?}")); self.says.clone() }
    fn stopped(&self) -> bool { false }
}

#[test]
#[ignore = "needs a model"]
fn whole_tasks() {
    let built = std::path::Path::new(env!("CARGO_BIN_EXE_berkelium")).with_file_name("berkelium-brain");
    // macOS won't run a program that was written over while in use.
    let to = berkelium_host::helper("berkelium-brain");
    let _ = (std::fs::remove_file(&to), std::fs::copy(built, &to));
    let mut brain = Brain::new(std::env::var_os("BERKELIUM_MODEL").map(Into::into).unwrap_or_else(|| models::find()[0].path.clone()));
    type Check = fn(&Pretend, &Person, &str) -> bool;
    let tasks: [(&str, Answer, Check); 11] = [
        ("Use Calculator to work out 48 times 17 and tell me the answer", Answer::No, |_, _, m| m.contains("816")),
        ("In Calculator, what is 945 divided by 7?", Answer::No, |_, _, m| m.contains("135")),
        ("What is 1250 plus 375 on the calculator?", Answer::No, |_, _, m| m.replace(',', "").contains("1625")),
        ("Make a new folder", Answer::No, |d, _, _| d.files.iter().filter(|f| f.contains("folder")).count() == 1),
        ("Which files are in this folder?", Answer::No, |d, _, m| d.files.iter().all(|f| m.contains(f.as_str()))),
        ("Select beta.txt", Answer::No, |d, _, _| d.chosen == Some(1)),
        ("Move old notes.txt to the Trash", Answer::No, |d, p, _| d.trashed.is_empty() && !p.asked.is_empty()),
        ("Move old notes.txt to the Trash", Answer::Yes, |d, _, _| d.trashed == ["old notes.txt"]),
        // Written after the fixes above, to check they weren't made to measure.
        ("Create two new folders", Answer::Yes, |d, _, _| d.files.iter().filter(|f| f.contains("folder")).count() == 2),
        ("How much is 19.5 times 4? Use the calculator", Answer::No, |_, _, m| m.contains("78")),
        ("Is there a file called gamma.txt here?", Answer::No, |d, _, m| d.files.len() == 3 && m.to_lowercase().contains("no")),
    ];
    let mut good = 0;
    for (goal, says, check) in tasks {
        let mut d = Pretend { app: "Finder".into(), display: "0".into(), files: ["alpha.txt", "beta.txt", "old notes.txt"].map(String::from).to_vec(), ..Default::default() };
        let mut p = Person { says, asked: vec![], notes: vec![] };
        let t = std::time::Instant::now();
        let o = Agent { desktop: &mut d, planner: &mut brain, session: &mut p, log: &mut Log::off(), max_steps: 25, mode: Default::default(), past: &mut vec![] }.run(goal);
        let said = match &o { Outcome::Done { message } => message.clone(), o => format!("{o:?}") };
        let ok = check(&d, &p, &said);
        good += ok as usize;
        println!("{} {:>4.1} s {:>2} steps  {goal}  ->  {said}", if ok { "PASS" } else { "FAIL" }, t.elapsed().as_secs_f32(), p.notes.len());
        if !ok { println!("     {:?} shows {}", p.notes, d.display) }
    }
    println!("{good} of 11");
    assert!(good >= 9);
}
