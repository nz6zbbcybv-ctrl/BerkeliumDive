//! For apps that don't describe their own controls: the words in a picture of
//! their window. Off unless the person turns it on. A helper takes the picture,
//! reads it with Apple's on-device reader and ends. It inherits our network
//! lock, and only words and places come back.

use base64::Engine;
use berkelium_core::{risk, Element, Picture, Screen};
use serde::Deserialize;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);
/// The first time after starting up, macOS has to get its text reader ready.
const LIMIT: Duration = Duration::from_secs(12);
/// With this many named controls an app can be used without a picture.
const ENOUGH: usize = 6;

#[derive(Clone, Debug, Deserialize)]
pub struct Sight {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Deserialize)]
struct Answer {
    words: Vec<Sight>,
    w: u32,
    h: u32,
    rgb: String,
    at: [f64; 4],
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub fn turn(on: bool) {
    if !ON.swap(on, Ordering::SeqCst) && on {
        // macOS takes a while to get its text reader ready the first time.
        std::thread::spawn(|| helper().and_then(|h| Command::new(h).arg("warm").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().ok()));
    }
}
/// Whether macOS lets us take a picture of a window. With `prompt`, it asks.
pub fn allowed(prompt: bool) -> bool {
    unsafe { CGPreflightScreenCaptureAccess() || (prompt && CGRequestScreenCaptureAccess()) }
}

/// Never for password apps, a window with a password in it, file dialogs, or
/// Apple's everyday apps, which describe themselves.
pub fn may(screen: &Screen) -> bool {
    ON.load(Ordering::SeqCst) && screen.panel.is_none() && !risk::keeps_passwords(&screen.app_id) && !risk::is_quiet(&screen.app_id) && !screen.elements.iter().any(|e| e.secure) && allowed(false)
}
/// So little is named that a picture is plainly needed.
pub fn silent(screen: &Screen) -> bool {
    screen.elements.iter().filter(|e| e.role != "part" && !(e.name.is_empty() && e.value.is_empty())).count() < ENOUGH
}
/// Much of what can be read in the window is missing from what the app says.
pub fn leaves_out(screen: &Screen, seen: &[Sight]) -> bool {
    let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let told: Vec<String> = screen.elements.iter().flat_map(|e| [plain(&e.name), plain(&e.value)]).filter(|t| !t.is_empty()).collect();
    let told = told.join("|");
    let words: Vec<String> = seen.iter().map(|s| plain(&s.text)).filter(|t| t.len() > 2 && t.chars().any(char::is_alphabetic)).collect();
    let missing = words.iter().filter(|w| !told.contains(w.as_str())).count();
    missing >= 5 && missing * 5 > words.len()
}
/// Nearly every word in the picture is also in what the app says, and there
/// were enough of them to tell.
pub fn speaks_fully(screen: &Screen, seen: &[Sight]) -> bool {
    seen.len() >= 15 && !leaves_out(screen, seen)
}

/// The words in the window, and the picture itself.
pub fn read(pid: i32) -> (Vec<Sight>, Option<Picture>) {
    run(pid, true)
}
/// Only the picture, which is quicker than reading the words in it too.
pub fn picture(pid: i32) -> Option<Picture> {
    run(pid, false).1
}
fn helper() -> Option<std::path::PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("berkelium-eyes"))
}
fn run(pid: i32, words: bool) -> (Vec<Sight>, Option<Picture>) {
    let Some(helper) = helper() else { return (vec![], None) };
    let Ok(mut child) = Command::new(helper).arg(pid.to_string()).args((!words).then_some("picture")).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return (vec![], None) };
    let mut out = child.stdout.take().expect("piped");
    let text = std::thread::spawn(move || { let mut s = String::new(); let _ = out.read_to_string(&mut s); s });
    let until = Instant::now() + LIMIT;
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return (vec![], None);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let Ok(answer) = serde_json::from_str::<Answer>(&text.join().unwrap_or_default()) else { return (vec![], None) };
    let mut seen = answer.words;
    let rgb = base64::engine::general_purpose::STANDARD.decode(answer.rgb).unwrap_or_default();
    let picture = Picture::new(answer.w, answer.h, rgb, answer.at);
    seen.retain(|s| !s.text.trim().is_empty());
    seen.truncate(200);
    (seen, picture)
}

/// Adds them below the controls that do have names. Their role is one the
/// safety rules treat as a button nobody has vouched for.
pub fn add(screen: &mut Screen, first: u32, sights: &[Sight]) {
    if sights.is_empty() {
        return;
    }
    let e = |id, role: &str, name: &str| Element { id, role: role.into(), name: name.into(), enabled: true, ..Default::default() };
    screen.elements.push(e(first, "part", "words in a picture of the window, use click on them"));
    screen.elements.extend(sights.iter().zip(first + 1..).map(|(s, id)| e(id, "words", &s.text)));
}

/// The same words in nearly the same place, or nothing.
pub fn still_there(was: &Sight, now: &[Sight]) -> Option<Sight> {
    now.iter().find(|n| n.text == was.text && (n.x - was.x).abs() < 12. && (n.y - was.y).abs() < 12.).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use berkelium_core::{risk::Risk, Action};

    fn sight(text: &str, x: f64) -> Sight {
        Sight { text: text.into(), x, y: 10., w: 40., h: 12. }
    }

    #[test]
    fn off_until_turned_on() {
        assert!(!may(&Screen { app_id: "com.example.game".into(), ..Default::default() }));
    }

    #[test]
    fn notices_an_app_that_leaves_things_out() {
        let e = |name: &str| Element { role: "text".into(), name: name.into(), ..Default::default() };
        let words = ["Titles", "Generators", "Effects", "Cross Fade", "Filters", "Toolbox", "Index", "Mixer", "Metadata"];
        let seen: Vec<Sight> = words.iter().map(|w| sight(w, 0.)).collect();
        let mut s = Screen { elements: vec![e("Video 1")], ..Default::default() };
        assert!(leaves_out(&s, &seen));
        s.elements.extend(words.iter().map(|w| e(w)));
        assert!(!leaves_out(&s, &seen));
    }

    #[test]
    fn words_that_moved_or_changed_are_not_clicked() {
        let was = sight("Play", 100.);
        assert!(still_there(&was, &[sight("Play", 104.)]).is_some());
        assert!(still_there(&was, &[sight("Play", 200.)]).is_none());
        assert!(still_there(&was, &[sight("Buy", 100.)]).is_none());
    }

    #[test]
    fn unknown_and_risky_words_in_a_picture_need_a_yes() {
        for name in ["Buy", "Play", "Delete all", "送信"] {
            let mut s = Screen { app: "Game".into(), app_id: "com.example.game".into(), ..Default::default() };
            add(&mut s, 1, &[sight(name, 0.)]);
            assert_eq!(s.elements[1].id, 2);
            assert!(matches!(risk::assess(&Action::Click { id: 2 }, &s, name), Risk::Ask { .. }), "{name}");
        }
    }
}
