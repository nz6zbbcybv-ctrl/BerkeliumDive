//! A model that runs at a company the person chose, with their own key. This
//! process stays locked offline: requests go out through the window to
//! `berkelium-cloud`, the one helper that may reach those companies, and the
//! answers come back the same way. No key ever comes here. What tools are asked
//! goes out through `berkelium-tools` in the same manner.

use base64::Engine;
use berkelium_core::{action, mode, sight, Action, Kit, Picture, Planner};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The helper gives up sooner than this, and says why.
const LIMIT: Duration = Duration::from_secs(150);

/// Carries questions out and answers back.
pub struct Line {
    /// What a question is called, and giving up on it.
    names: (&'static str, &'static str),
    say: Box<dyn Fn(Value) + Send + Sync>,
    waiting: Mutex<Option<(u64, Sender<Result<String, String>>)>>,
    count: AtomicU64,
    stopped: AtomicBool,
}

impl Line {
    pub fn new(say: impl Fn(Value) + Send + Sync + 'static) -> Self {
        Self::named(("think", "think_stop"), say)
    }
    pub fn named(names: (&'static str, &'static str), say: impl Fn(Value) + Send + Sync + 'static) -> Self {
        Line { names, say: Box::new(say), waiting: Mutex::new(None), count: AtomicU64::new(0), stopped: AtomicBool::new(false) }
    }
    pub fn clear(&self) {
        self.stopped.store(false, Ordering::SeqCst);
    }
    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if self.waiting.lock().unwrap().take().is_some() {
            (self.say)(json!({ "event": self.names.1 }));
        }
    }
    /// An answer. One that comes too late, for an earlier question, is dropped.
    pub fn heard(&self, id: u64, answer: Result<String, String>) {
        let mut waiting = self.waiting.lock().unwrap();
        if waiting.as_ref().is_some_and(|w| w.0 == id) {
            let _ = waiting.take().expect("just seen").1.send(answer);
        }
    }
    pub fn ask(&self, mut question: Value) -> Result<String, String> {
        let id = self.count.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = channel();
        *self.waiting.lock().unwrap() = Some((id, tx));
        if self.stopped.load(Ordering::SeqCst) {
            self.waiting.lock().unwrap().take();
            return Err("Stopped.".into());
        }
        (question["event"], question["id"]) = (self.names.0.into(), id.into());
        (self.say)(question);
        match rx.recv_timeout(LIMIT) {
            Ok(answer) => answer,
            Err(RecvTimeoutError::Disconnected) => Err("Stopped.".into()),
            Err(RecvTimeoutError::Timeout) => {
                self.cancel();
                Err(if self.names.0 == "think" { "The online model took too long to answer." } else { "It took too long." }.into())
            }
        }
    }
}

pub struct Online {
    provider: String,
    model: String,
    sees: bool,
    line: Arc<Line>,
    picture: Option<(Value, u32, u32)>,
    listed: bool,
    kit: Kit,
    pub steps: Vec<u64>,
}

impl Online {
    pub fn new(provider: String, model: String, sees: bool, line: Arc<Line>) -> Self {
        Online { provider, model, sees, line, picture: None, listed: true, kit: Kit::default(), steps: vec![] }
    }
    pub fn same(&self, provider: &str, model: &str) -> bool {
        self.provider == provider && self.model == model
    }
    fn ask(&mut self, system: &str, user: &str, most: u32) -> Result<String, String> {
        let began = Instant::now();
        let mut q = json!({ "provider": self.provider, "model": self.model, "system": system, "user": user, "most": most });
        if let Some((p, ..)) = &self.picture {
            q["picture"] = p.clone();
        }
        let answer = self.line.ask(q);
        self.steps.push(began.elapsed().as_millis() as u64);
        answer
    }
    /// Google's models give places from 0 to 1000. The others are surer in pixels.
    fn thousandths(&self) -> bool {
        self.provider == "google" || self.model.starts_with("google/")
    }
}

impl Planner for Online {
    fn away(&self) -> bool {
        true
    }
    fn plan(&mut self, system: &str, user: &str, not: Option<&Action>) -> Result<String, String> {
        let mut kinds = action::kinds(not, self.picture.is_some(), self.listed);
        kinds.extend(self.kit.kinds(not));
        let system = format!("{system}\n\nReply with only the JSON object and nothing around it. For this turn \"do\" must be one of: {}.", kinds.join(", "));
        let mut user = user.to_string();
        for last in [false, true] {
            let reply = self.ask(&system, &user, 6000)?;
            match action::tidy(&reply, &kinds) {
                Ok(step) => return Ok(step),
                Err(why) if last => return Err(format!("{} gave an answer I can’t use: {why}.", self.model)),
                Err(why) => user += &format!("\n\nYour last reply could not be used: {why}. Reply again with one JSON object in the form described."),
            }
        }
        unreachable!("the second try always returns")
    }
    fn offer(&mut self, kit: &Kit) {
        self.kit = kit.clone();
    }
    fn show(&mut self, picture: Option<&Picture>, listed: bool) {
        self.listed = listed;
        self.picture = picture.filter(|_| self.sees).and_then(|p| {
            let (w, h, jpeg) = jpeg(p)?;
            Some((json!({ "type": "image/jpeg", "data": base64::engine::general_purpose::STANDARD.encode(jpeg) }), w, h))
        });
    }
    fn point(&mut self, system: &str, user: &str) -> Result<String, String> {
        let Some(&(_, w, h)) = self.picture.as_ref() else { return Err("There is no picture to look at.".into()) };
        let (from, side) = (format!("This is a picture of an app's window, {w} pixels wide and {h} high."), self.thousandths());
        let user = if side { user.to_string() } else {
            user.replacen("This is a picture of an app's window.", &from, 1).replacen("each from 0 to 1000 across the picture", "each in pixels of the picture, from its top left corner", 1)
        };
        let reply = self.ask(system, &user, 3000)?;
        let spot = numbers(&reply).ok_or("The online model didn’t say where it is.")?;
        let share = |v: f64, full: u32| if side { v } else { v * 1000. / full as f64 }.round().clamp(0., 1000.) as u16;
        let out = [share(spot[0], h), share(spot[1], w), share(spot[2], h), share(spot[3], w)];
        Ok(format!("{},{},{},{}]", out[0], out[1], out[2], out[3]))
    }
    fn write(&mut self, system: &str, user: &str, _grammar: &str) -> Result<String, String> {
        // Said of the models on this Mac. Here it would be untrue.
        let system = if system == mode::CHAT { system.replacen("a friendly helper that runs entirely on the person's Mac", "a friendly helper on the person's Mac. You are an online model that the person chose, so what they say and what is on the screen is sent to the company that runs you", 1) } else { system.to_string() };
        self.ask(&system, user, 3000)
    }
}

/// The four numbers after "box_2d", whatever is written around them.
fn numbers(reply: &str) -> Option<[f64; 4]> {
    let list = reply.get(reply.find("box_2d")?..)?;
    let list = list.get(list.find('[')? + 1..)?.trim_start_matches(['[', ' ', '\n']);
    let all: Vec<f64> = list.get(..list.find(']')?)?.split(',').map(|n| n.trim().parse().ok().filter(|v: &f64| v.is_finite())).collect::<Option<_>>()?;
    all.try_into().ok()
}

/// A picture at about the size a model here would look at, which every company
/// takes without shrinking it again.
fn jpeg(p: &Picture) -> Option<(u32, u32, Vec<u8>)> {
    const MOST: f64 = 1_100_000.;
    let (w, h) = (p.w as f64, p.h as f64);
    let by = ((p.detail as f64 * 48. * 48.).min(MOST) / (w * h)).sqrt().min(1500. / w.max(h)).min(4.);
    let (nw, nh) = (((w * by).round() as u32).max(16), ((h * by).round() as u32).max(16));
    let rgb = if (nw, nh) == (p.w, p.h) { p.rgb.to_vec() } else { sight::scaled(&p.rgb, p.w, p.h, nw, nh) };
    let mut out = vec![];
    jpeg_encoder::Encoder::new(&mut out, 88).encode(&rgb, nw as u16, nh as u16, jpeg_encoder::ColorType::Rgb).ok()?;
    Some((nw, nh, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An online model that gives these answers, one after the other.
    fn online(provider: &str, answers: &[&str]) -> (Online, Arc<Mutex<Vec<Value>>>) {
        let asked = Arc::new(Mutex::new(vec![]));
        let (tx, rx) = channel::<Value>();
        let tx = Mutex::new(tx);
        let line = Arc::new(Line::new(move |q| { let _ = tx.lock().unwrap().send(q); }));
        let (theirs, seen, answers) = (line.clone(), asked.clone(), answers.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        std::thread::spawn(move || {
            for (q, a) in rx.iter().zip(answers) {
                let id = q["id"].as_u64().unwrap();
                seen.lock().unwrap().push(q);
                theirs.heard(id + 7, Ok("not this one".into()));
                theirs.heard(id, if a.is_empty() { Err("No credit.".into()) } else { Ok(a) });
            }
        });
        (Online::new(provider.into(), "m".into(), true, line), asked)
    }

    #[test]
    fn asks_once_more_after_a_bad_answer_and_then_gives_up() {
        let (mut o, asked) = online("openai", &["I can't", r#"{"do":"click","id":4}"#, "x", "y", ""]);
        assert!(o.plan("S", "U", None).unwrap().contains("\"id\":4"));
        assert!(asked.lock().unwrap()[1]["user"].as_str().unwrap().contains("could not be used"));
        assert!(o.plan("S", "U", None).unwrap_err().contains("can’t use"));
        assert_eq!(o.plan("S", "U", None).unwrap_err(), "No credit.");
    }

    #[test]
    fn places_are_turned_into_thousandths() {
        let p = Picture::new(100, 50, vec![9; 15000], [0., 0., 100., 50.]).unwrap();
        let (mut o, asked) = online("openai", &["```{\"box_2d\": [10, 20, 30, 99999]}```"]);
        o.show(Some(&p), false);
        let (_, w, h) = o.picture.clone().unwrap();
        assert_eq!((w, h), (400, 200));
        assert_eq!(sight::spot(&o.point("S", &sight::find("play")).unwrap()), Some([50, 50, 150, 1000]));
        let q = asked.lock().unwrap()[0].clone();
        assert!(q["user"].as_str().unwrap().contains("400 pixels wide and 200 high") && !q["user"].as_str().unwrap().contains("1000"));
        assert!(q["picture"]["data"].as_str().unwrap().starts_with("/9j/"));
        let (mut g, _) = online("google", &["{\"box_2d\":[10,20,30,40]}", "nowhere"]);
        g.show(Some(&p), false);
        assert_eq!(sight::spot(&g.point("S", &sight::find("play")).unwrap()), Some([10, 20, 30, 40]));
        assert!(g.point("S", "U").is_err());
        g.sees = false;
        g.show(Some(&p), false);
        assert!(g.picture.is_none());
    }

    #[test]
    fn stopping_ends_the_wait_and_holds_until_cleared() {
        let said = Arc::new(Mutex::new(vec![]));
        let (log, line) = (said.clone(), Arc::new(Mutex::new(None::<Arc<Line>>)));
        let l = Arc::new(Line::new(move |q: Value| log.lock().unwrap().push(q["event"].as_str().unwrap().to_string())));
        *line.lock().unwrap() = Some(l.clone());
        let theirs = l.clone();
        let wait = std::thread::spawn(move || theirs.ask(json!({})));
        while said.lock().unwrap().is_empty() { std::thread::sleep(Duration::from_millis(2)) }
        l.cancel();
        assert_eq!(wait.join().unwrap(), Err("Stopped.".into()));
        assert_eq!(l.ask(json!({})), Err("Stopped.".into()));
        assert_eq!(*said.lock().unwrap(), ["think", "think_stop"]);
    }

    #[test]
    fn the_chat_instructions_tell_the_truth_online() {
        let (mut o, asked) = online("openai", &["Hi"]);
        o.write(mode::CHAT, "U", mode::TEXT).unwrap();
        let system = asked.lock().unwrap()[0]["system"].as_str().unwrap().to_string();
        assert!(!system.contains("entirely") && system.contains("sent to the company"));
    }
}
