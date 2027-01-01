//! Berkelium Dive in a terminal.

use berkelium_core::log::{folder, Log};
use berkelium_core::{Agent, Answer, Event, Mode, Outcome, Question, Session};
use std::io::{BufRead, IsTerminal, Write};

const HELP: &str = "berkelium verify           prove that it cannot reach the internet
berkelium look             show what it sees in the app in front
berkelium models           list usable models on this computer
berkelium run \"GOAL\"       do something";

struct Terminal;

fn line() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().lock().read_line(&mut s);
    s.trim().to_string()
}

impl Session for Terminal {
    fn event(&mut self, event: Event) {
        match event {
            Event::Step { note } => println!("  {note}"),
            Event::StepDone { ok: false } => println!("    did not work"),
            _ => {}
        }
    }
    fn ask(&mut self, question: Question) -> Answer {
        // With nobody there to answer, the answer is no.
        if !std::io::stdin().is_terminal() {
            println!("  needs your answer: {question:?}");
            return Answer::No;
        }
        match question {
            Question::Approve { why } => print!("  {why}\n  Go ahead? [y/N] "),
            Question::Plan { steps } => print!("  The plan:\n{}  Go ahead? [y/N] ", steps.iter().map(|s| format!("  - {s}\n")).collect::<String>()),
            Question::Resume => print!("  You moved the mouse. Carry on? [y/N] "),
            Question::Detail { question } => {
                print!("  {question}\n  > ");
                let _ = std::io::stdout().flush();
                return Answer::Text(line());
            }
        }
        let _ = std::io::stdout().flush();
        if matches!(line().as_str(), "y" | "Y" | "yes") { Answer::Yes } else { Answer::No }
    }
    fn stopped(&self) -> bool {
        false
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // In a terminal, apps that name nothing are read from a picture only if asked.
    #[cfg(target_os = "macos")]
    berkelium_mac::eyes::turn(std::env::var_os("BERKELIUM_EYES").is_some());
    if let Err(e) = berkelium_lock::engage() {
        eprintln!("{e}");
        std::process::exit(2);
    }
    let code = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["verify"] => verify(),
        ["look"] => look(),
        ["models"] => {
            for m in berkelium_host::models::find() {
                println!("{:<32} {:>5.1} GB", m.name, m.gigabytes);
            }
            0
        }
        ["run", goal] => run(goal),
        #[cfg(target_os = "macos")]
        ["serve"] => {
            berkelium_host::serve::serve();
            0
        }
        _ => {
            println!("{HELP}");
            1
        }
    };
    std::process::exit(code);
}

fn verify() -> i32 {
    println!("Trying to reach the internet from inside the lock:\n");
    let probes = berkelium_lock::probe();
    for p in &probes {
        println!("  {:<22} {}  ({})", p.name, if p.blocked { "blocked" } else { "OPEN" }, p.detail);
    }
    let safe = probes.iter().all(|p| p.blocked);
    println!("\n{}", if safe { "Nothing got out." } else { "THE LOCK IS NOT WORKING. Please don't use Berkelium Dive." });
    i32::from(!safe)
}

#[cfg(target_os = "macos")]
fn look() -> i32 {
    use berkelium_core::Desktop;
    let started = std::time::Instant::now();
    match berkelium_mac::MacDesktop::new().look() {
        Ok(s) => {
            print!("{}", s.describe());
            println!("\n{} controls in {} ms", s.elements.len(), started.elapsed().as_millis());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

#[cfg(target_os = "macos")]
fn run(goal: &str) -> i32 {
    if !berkelium_mac::allowed(true) {
        eprintln!("Allow Accessibility in System Settings > Privacy & Security, then try again.");
        return 1;
    }
    let model = match std::env::var_os("BERKELIUM_MODEL") {
        Some(p) => p.into(),
        None => match berkelium_host::models::find().into_iter().next() {
            Some(m) => m.path,
            None => {
                eprintln!("No usable model found. See the README for how to add one.");
                return 1;
            }
        },
    };
    let mut brain = berkelium_host::brain::Brain::new(model);
    if let Err(e) = brain.load() {
        eprintln!("{e}");
        return 1;
    }
    let dir = folder();
    let mut log = std::fs::create_dir_all(&dir).and_then(|_| Log::open(&dir.join("history.jsonl"))).unwrap_or_else(|_| Log::off());
    let started = std::time::Instant::now();
    let outcome = Agent {
        desktop: &mut berkelium_mac::MacDesktop::new(),
        planner: &mut brain,
        session: &mut Terminal,
        log: &mut log,
        max_steps: 25,
        mode: std::env::var("BERKELIUM_MODE").ok().and_then(|m| Mode::named(&m)).unwrap_or_default(),
        past: &mut Vec::new(),
    }
    .run(goal);
    println!("{} steps, {:.1} s, thinking {:?} ms", brain.steps.len(), started.elapsed().as_secs_f32(), brain.steps);
    match outcome {
        Outcome::Done { message } => {
            println!("{message}");
            0
        }
        Outcome::Stopped => {
            println!("Stopped.");
            3
        }
        Outcome::Stuck { why } => {
            println!("{why}");
            4
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn look() -> i32 {
    eprintln!("Only macOS can be operated so far.");
    1
}
#[cfg(not(target_os = "macos"))]
fn run(_: &str) -> i32 {
    look()
}
