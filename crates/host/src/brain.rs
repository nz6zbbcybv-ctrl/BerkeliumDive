use base64::Engine;
use berkelium_core::action::grammar;
use berkelium_core::{sight, Action, Kit, Picture, Planner};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The model process. It starts when first needed and is closed when it has
/// been idle, so a resting Berkelium Dive holds no model in memory.
pub struct Brain {
    model: PathBuf,
    running: Option<Running>,
    wire: Wire,
    /// The last answer worked out before it was asked for, and its question.
    early: Option<(String, String)>,
    picture: Option<serde_json::Value>,
    /// The window as it was when that answer was worked out.
    ahead: Option<Picture>,
    /// A picture, and the early one that stands in for it.
    stands: Option<(Arc<Vec<u8>>, Picture)>,
    listed: bool,
    kit: Kit,
    pub steps: Vec<u64>,
}

/// The way in to the model, shared so that Stop works while it is loading or
/// thinking.
#[derive(Clone, Default)]
pub struct Wire(Arc<Mutex<Option<ChildStdin>>>, Arc<AtomicBool>);

impl Wire {
    pub fn cancel(&self) {
        self.1.store(true, Ordering::SeqCst);
        let _ = self.send("cancel");
    }
    /// Called when new work begins.
    pub fn clear(&self) {
        self.1.store(false, Ordering::SeqCst);
    }
    fn cancelled(&self) -> bool {
        self.1.load(Ordering::SeqCst)
    }
    fn send(&self, line: &str) -> std::io::Result<()> {
        match self.0.lock().unwrap().as_mut() {
            Some(input) => writeln!(input, "{line}").and_then(|_| input.flush()),
            None => Err(std::io::ErrorKind::BrokenPipe.into()),
        }
    }
}

struct Running {
    child: Child,
    output: Receiver<String>,
    ready: bool,
    used: Instant,
}

#[derive(Deserialize)]
struct Reply {
    text: Option<String>,
    error: Option<String>,
    millis: u64,
}

impl Brain {
    pub fn new(model: PathBuf) -> Self {
        Brain { model, running: None, wire: Wire::default(), early: None, picture: None, ahead: None, stands: None, listed: true, kit: Kit::default(), steps: vec![] }
    }
    pub fn wire(&self) -> Wire {
        self.wire.clone()
    }
    /// Reads the start of the next request now, so the answer comes sooner.
    pub fn read_ahead(&mut self, system: &str, user: &str) {
        let _ = self.ask(system, user, &grammar(None, false, true), 0);
    }
    /// Works out the first step while the person is still asking. It is only
    /// kept: nothing happens until the same question is really asked, about a
    /// screen that has not changed since.
    pub fn think_ahead(&mut self, system: &str, user: &str, picture: Option<&Picture>, listed: bool) {
        if self.early.as_ref().is_some_and(|e| e.0 == user) && self.ahead.as_ref() == picture {
            return;
        }
        (self.early, self.ahead) = (None, None);
        self.show(picture, listed);
        if let Ok(Reply { text: Some(text), .. }) = self.ask(system, user, &self.kit.grammar(grammar(None, self.picture.is_some(), listed), None), 700) {
            self.early = Some((user.into(), text));
            self.ahead = picture.cloned();
        }
        self.show(None, true);
    }
    pub fn loaded(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.ready)
    }
    pub fn load(&mut self) -> Result<(), String> {
        if self.running.is_none() {
            self.start()?;
        }
        // Stopped while loading: it carries on loading, ready for the next task.
        let r = self.running.as_mut().expect("just started");
        while !r.ready {
            match r.output.recv_timeout(Duration::from_millis(50)) {
                Ok(_) => r.ready = true,
                Err(RecvTimeoutError::Timeout) if self.wire.cancelled() => return Err("Stopped.".into()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.unload();
                    return Err("The model could not be opened. It may be damaged or too new for this version.".into());
                }
            }
        }
        Ok(())
    }
    fn start(&mut self) -> Result<(), String> {
        let mut child = Command::new(crate::helper("berkelium-brain"))
            .arg(&self.model)
            .args(crate::models::vision_for(&self.model))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("The model could not start: {e}"))?;
        let input = child.stdin.take().expect("piped");
        let lines = BufReader::new(child.stdout.take().expect("piped")).lines();
        let (tx, output) = channel();
        std::thread::spawn(move || lines.map_while(Result::ok).try_for_each(|l| tx.send(l)));
        *self.wire.0.lock().unwrap() = Some(input);
        self.running = Some(Running { child, output, ready: false, used: Instant::now() });
        Ok(())
    }
    pub fn unload(&mut self) {
        self.wire.0.lock().unwrap().take();
        if let Some(mut r) = self.running.take() {
            let _ = r.child.kill();
            let _ = r.child.wait();
        }
    }
    pub fn unload_if_idle(&mut self, limit: Duration) {
        if self.running.as_ref().is_some_and(|r| r.used.elapsed() > limit) {
            self.unload();
        }
    }
}

impl Drop for Brain {
    fn drop(&mut self) {
        self.unload();
    }
}

impl Planner for Brain {
    fn plan(&mut self, system: &str, user: &str, not: Option<&Action>) -> Result<String, String> {
        if let Some((_, text)) = self.early.take().filter(|e| not.is_none() && e.0 == user) {
            self.steps.push(0);
            return Ok(text);
        }
        let reply = self.ask(system, user, &self.kit.grammar(grammar(not, self.picture.is_some(), self.listed), not), 700)?;
        self.steps.push(reply.millis);
        reply.text.ok_or_else(|| reply.error.unwrap_or_default())
    }
    fn offer(&mut self, kit: &Kit) {
        self.kit = kit.clone();
    }
    fn show(&mut self, picture: Option<&Picture>, listed: bool) {
        self.listed = listed;
        // Nothing has changed since it was looked at early, so that look still
        // holds for this step. Otherwise what came of it is thrown away.
        match (self.ahead.take(), picture) {
            (Some(was), Some(now)) if was == *now => self.stands = Some((now.rgb.clone(), was)),
            (None, None) => {}
            _ => self.early = None,
        }
        let stands = self.stands.take().filter(|s| picture.is_some_and(|p| Arc::ptr_eq(&s.0, &p.rgb)));
        let picture = stands.as_ref().map(|s| &s.1).or(picture);
        // A model that can't see is only ever given the words.
        self.picture = picture.filter(|_| crate::models::vision_for(&self.model).is_some()).map(|p| {
            serde_json::json!({ "w": p.w, "h": p.h, "detail": p.detail, "rgb": base64::engine::general_purpose::STANDARD.encode(p.rgb.as_slice()) })
        });
        self.stands = stands;
    }
    fn point(&mut self, system: &str, user: &str) -> Result<String, String> {
        let reply = self.ask_from(system, user, sight::BOX, 60, sight::OPEN)?;
        reply.text.ok_or_else(|| reply.error.unwrap_or_default())
    }
    fn write(&mut self, system: &str, user: &str, grammar: &str) -> Result<String, String> {
        let reply = self.ask(system, user, grammar, 400)?;
        reply.text.ok_or_else(|| reply.error.unwrap_or_default())
    }
}

impl Brain {
    fn ask(&mut self, system: &str, user: &str, grammar: &str, max_tokens: usize) -> Result<Reply, String> {
        self.ask_from(system, user, grammar, max_tokens, "")
    }
    fn ask_from(&mut self, system: &str, user: &str, grammar: &str, max_tokens: usize, start: &str) -> Result<Reply, String> {
        self.load()?;
        if self.wire.cancelled() {
            return Err("Stopped.".into());
        }
        let r = self.running.as_mut().expect("just loaded");
        let request = serde_json::json!({ "system": system, "user": user, "grammar": grammar, "max_tokens": max_tokens, "picture": self.picture, "start": start });
        let reply = self.wire.send(&request.to_string()).ok().and_then(|_| r.output.recv().ok());
        let Some(line) = reply else {
            self.unload();
            return Err("The model stopped unexpectedly.".into());
        };
        r.used = Instant::now();
        serde_json::from_str(&line).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_early_look_counts_only_while_nothing_changes() {
        let picture = |v: u8| Picture::new(50, 50, vec![v; 7500], [0., 0., 50., 50.]).unwrap();
        let thought = |was: Option<Picture>| {
            let mut b = Brain::new("none".into());
            (b.early, b.ahead) = (Some(("q".into(), "a".into())), was);
            b
        };
        let mut b = thought(Some(picture(9)));
        let now = picture(9);
        b.show(Some(&now), true);
        assert!(b.early.is_some() && b.stands.is_some());
        b.show(Some(&now), true); // The next question about the same window.
        assert!(b.stands.is_some());
        b.show(Some(&picture(9)), true); // Another step.
        assert!(b.stands.is_none());
        for (was, now) in [(Some(picture(9)), Some(picture(200))), (Some(picture(9)), None), (None, Some(picture(9)))] {
            let mut b = thought(was);
            b.show(now.as_ref(), true);
            assert!(b.early.is_none() && b.stands.is_none());
        }
        let mut b = thought(None);
        b.show(None, true);
        assert!(b.early.is_some());
    }
}
