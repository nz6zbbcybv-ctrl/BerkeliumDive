//! Runs behind a window. Commands arrive on stdin and events leave on stdout,
//! one JSON object per line, so any window on any system can sit in front.
//! When the window closes, stdin ends, and everything here ends with it.

use crate::{brain::{Brain, Wire}, models};
use berkelium_core::log::{folder, Log};
use berkelium_core::{agent::open_only, prompt, Agent, Answer, Desktop, Event, Mode, Outcome, Question, Session};
use berkelium_mac::MacDesktop;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const IDLE_MINUTES: u64 = 3;

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Command {
    Status,
    Start {
        goal: String,
        #[serde(default)]
        mode: Mode,
    },
    Answer { yes: bool, text: Option<String> },
    Stop,
    Warm,
    /// What has been typed or said so far. Nothing is done about it yet.
    Hint { goal: String },
    /// How long the pointer is shown before each action, in milliseconds.
    Pace { millis: u64 },
    /// Whether apps that name nothing may be read from a picture of their window.
    Eyes {
        on: bool,
        #[serde(default)]
        ask: bool,
    },
    Verify,
    ChooseModel { path: PathBuf },
    RequestAccess,
    ClearHistory,
}

enum Work {
    Goal(String, Mode),
    Warm,
    Hint(String, u64),
    Model(PathBuf),
}

#[derive(Default)]
struct Shared {
    answers: Mutex<Option<Sender<Answer>>>,
    stop: AtomicBool,
    wire: Mutex<Wire>,
    busy: AtomicBool,
    /// The number of the newest hint. Older ones aren't worth finishing.
    hint: AtomicU64,
    /// The hint being worked on.
    hinted: Mutex<String>,
    pace: AtomicU64,
}

impl Shared {
    /// Gives up on whatever is being thought about early. Returns the number
    /// the next hint should carry.
    fn drop_hint(&self) -> u64 {
        let n = self.hint.fetch_add(1, Ordering::SeqCst) + 1;
        if !self.hinted.lock().unwrap().is_empty() {
            self.wire.lock().unwrap().cancel();
        }
        n
    }
}

fn emit(event: &Value) {
    let mut out = std::io::stdout().lock();
    // If the window has gone there is nobody to tell.
    let _ = writeln!(out, "{event}").and_then(|_| out.flush());
}

fn emit_as(kind: &str, value: impl serde::Serialize) {
    let mut v = serde_json::to_value(value).unwrap_or_else(|_| json!({}));
    v["event"] = kind.into();
    emit(&v);
}

pub fn serve() {
    let _ = std::fs::create_dir_all(folder());
    let shared = Arc::new(Shared { pace: AtomicU64::new(120), ..Default::default() });
    let (work, inbox) = channel();
    let theirs = shared.clone();
    std::thread::spawn(move || worker(theirs, inbox));

    let mut model: Option<PathBuf> = None;
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(command) = serde_json::from_str(&line) else { continue };
        match command {
            Command::Status => {
                let found = models::find();
                if model.as_ref().is_none_or(|m| !m.exists()) {
                    let saved = std::fs::read_to_string(folder().join("model")).ok().map(PathBuf::from);
                    model = saved.filter(|m| found.iter().any(|f| f.path == *m)).or_else(|| found.first().map(|m| m.path.clone()));
                    if let Some(m) = &model {
                        let _ = work.send(Work::Model(m.clone()));
                    }
                }
                emit_as("status", json!({
                    "accessibility": berkelium_mac::allowed(false),
                    "eyes": berkelium_mac::eyes::allowed(false),
                    "models": found,
                    "model": model,
                    "idle_minutes": IDLE_MINUTES,
                    "memory": models::memory_gb().round(),
                }));
            }
            Command::Start { goal, mode } => {
                if !shared.busy.swap(true, Ordering::SeqCst) {
                    shared.stop.store(false, Ordering::SeqCst);
                    // If this very request is being thought about, let that finish.
                    if *shared.hinted.lock().unwrap() != goal {
                        shared.drop_hint();
                    }
                    shared.wire.lock().unwrap().clear();
                    let _ = work.send(Work::Goal(goal, mode));
                }
            }
            Command::Answer { yes, text } => {
                if let Some(tx) = shared.answers.lock().unwrap().take() {
                    let _ = tx.send(match (yes, text) {
                        (false, _) => Answer::No,
                        (true, Some(t)) => Answer::Text(t),
                        (true, None) => Answer::Yes,
                    });
                }
            }
            Command::Stop => {
                shared.stop.store(true, Ordering::SeqCst);
                shared.answers.lock().unwrap().take(); // Dropping it counts as a no.
                shared.wire.lock().unwrap().cancel();
            }
            Command::Warm => {
                if !shared.busy.load(Ordering::SeqCst) {
                    shared.wire.lock().unwrap().clear();
                }
                let _ = work.send(Work::Warm);
            }
            Command::Hint { goal } => {
                if !shared.busy.load(Ordering::SeqCst) && *shared.hinted.lock().unwrap() != goal {
                    let n = shared.drop_hint();
                    shared.wire.lock().unwrap().clear();
                    let _ = work.send(Work::Hint(goal, n));
                }
            }
            Command::Pace { millis } => shared.pace.store(millis.min(1000), Ordering::SeqCst),
            Command::Verify => {
                std::thread::spawn(|| {
                    let probes = berkelium_lock::probe();
                    let open: Vec<_> = probes.iter().filter(|p| !p.blocked).map(|p| p.name).collect();
                    emit(&json!({ "event": "verified", "tried": probes.len(), "open": open }));
                });
            }
            Command::ChooseModel { path } => {
                if models::find().iter().any(|m| m.path == path) {
                    let _ = std::fs::write(folder().join("model"), path.to_string_lossy().as_bytes());
                    model = Some(path.clone());
                    let _ = work.send(Work::Model(path));
                }
            }
            Command::Eyes { on, ask } => {
                berkelium_mac::eyes::turn(on);
                if on && ask {
                    berkelium_mac::eyes::allowed(true);
                }
            }
            Command::RequestAccess => {
                berkelium_mac::allowed(true);
            }
            Command::ClearHistory => {
                let _ = std::fs::write(folder().join("history.jsonl"), "");
            }
        }
    }
    // The window closed. Nothing may act after this.
    std::process::exit(0);
}

/// One thread owns the desktop and the model, so only one task can ever run.
fn worker(shared: Arc<Shared>, inbox: Receiver<Work>) {
    let mut brain: Option<Brain> = None;
    let mut past = Vec::new();
    loop {
        match inbox.recv_timeout(Duration::from_secs(20)) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if let Some(b) = &mut brain {
                    b.unload_if_idle(Duration::from_secs(IDLE_MINUTES * 60));
                }
            }
            Ok(Work::Model(path)) => {
                let new = Brain::new(path);
                *shared.wire.lock().unwrap() = new.wire();
                brain = Some(new);
            }
            // Loading, and reading the instructions, start when the person begins
            // to ask, not when they finish.
            Ok(Work::Warm) => {
                if let Some(b) = &mut brain {
                    if b.load().is_ok() {
                        b.read_ahead(prompt::SYSTEM, "Goal:");
                    }
                }
            }
            // Think about the first step while the person is still asking.
            Ok(Work::Hint(goal, n)) => {
                let current = || shared.hint.load(Ordering::SeqCst) == n;
                let (Some(b), true) = (&mut brain, current()) else { continue };
                if prompt::small_talk(&goal).is_some() || open_only(&goal).is_some() || !berkelium_mac::allowed(false) || b.load().is_err() {
                    continue;
                }
                *shared.hinted.lock().unwrap() = goal.clone();
                if let (Ok(screen), true) = (MacDesktop::new().look(), current()) {
                    // A picture can change before it is used, so it isn't thought about early.
                    if screen.picture.is_none() {
                        b.think_ahead(prompt::SYSTEM, &prompt::user(&goal, &[], &screen));
                    }
                }
                shared.hinted.lock().unwrap().clear();
            }
            Ok(Work::Goal(goal, mode)) => {
                let outcome = match &mut brain {
                    None => Outcome::Stuck { why: "There is no model to think with yet.".into() },
                    Some(brain) => {
                        // Loading can take several seconds. Say so.
                        if !brain.loaded() && prompt::small_talk(&goal).is_none() {
                            emit(&json!({ "event": "waking" }));
                        }
                        let mut log = Log::open(&folder().join("history.jsonl")).unwrap_or_else(|_| Log::off());
                        Agent {
                            desktop: &mut MacDesktop::new(),
                            planner: brain,
                            session: &mut Window { shared: &shared },
                            log: &mut log,
                            max_steps: 30,
                            mode,
                            past: &mut past,
                        }
                        .run(&goal)
                    }
                };
                shared.busy.store(false, Ordering::SeqCst);
                emit_as("finished", outcome);
            }
        }
    }
}

/// Speaks to the person through the window.
struct Window<'a> {
    shared: &'a Shared,
}

impl Window<'_> {
    fn wait_for_answer(&self, question: Value) -> Answer {
        let (tx, rx) = channel();
        *self.shared.answers.lock().unwrap() = Some(tx);
        emit_as("question", question);
        loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(a) => return a,
                Err(RecvTimeoutError::Timeout) if !self.stopped() => {}
                _ => return Answer::No,
            }
        }
    }
}

impl Session for Window<'_> {
    fn event(&mut self, event: Event) {
        emit(&serde_json::to_value(&event).unwrap_or_default());
        // Long enough for the pointer to arrive, so you see it before it happens.
        if matches!(event, Event::Point { .. }) {
            std::thread::sleep(Duration::from_millis(self.shared.pace.load(Ordering::SeqCst)));
        }
    }
    fn ask(&mut self, question: Question) -> Answer {
        self.wait_for_answer(serde_json::to_value(question).unwrap_or_default())
    }
    fn stopped(&self) -> bool {
        self.shared.stop.load(Ordering::SeqCst)
    }
}
