//! For apps that don't describe their own controls: the words in a picture of
//! their window. Off unless the person turns it on. A helper takes the picture,
//! reads it with Apple's on-device reader and ends. It inherits our network
//! lock, and only words and places come back.

use berkelium_core::{risk, Element, Screen};
use serde::Deserialize;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(false);
const LIMIT: Duration = Duration::from_secs(5);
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

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub fn turn(on: bool) {
    ON.store(on, Ordering::SeqCst);
}
/// Whether macOS lets us take a picture of a window. With `prompt`, it asks.
pub fn allowed(prompt: bool) -> bool {
    unsafe { CGPreflightScreenCaptureAccess() || (prompt && CGRequestScreenCaptureAccess()) }
}

/// Never for password apps, a window with a password in it, or an app that
/// already says enough about itself.
pub fn wanted(screen: &Screen) -> bool {
    let named = screen.elements.iter().filter(|e| e.role != "part" && !(e.name.is_empty() && e.value.is_empty())).count();
    ON.load(Ordering::SeqCst) && named < ENOUGH && !risk::keeps_passwords(&screen.app_id) && !risk::is_quiet(&screen.app_id) && !screen.elements.iter().any(|e| e.secure) && allowed(false)
}

pub fn read(pid: i32) -> Vec<Sight> {
    let Some(helper) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("berkelium-eyes"))) else { return vec![] };
    let Ok(mut child) = Command::new(helper).arg(pid.to_string()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else { return vec![] };
    let mut out = child.stdout.take().expect("piped");
    let text = std::thread::spawn(move || { let mut s = String::new(); let _ = out.read_to_string(&mut s); s });
    let until = Instant::now() + LIMIT;
    while matches!(child.try_wait(), Ok(None)) {
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return vec![];
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut seen: Vec<Sight> = serde_json::from_str(&text.join().unwrap_or_default()).unwrap_or_default();
    seen.retain(|s| !s.text.trim().is_empty());
    seen.truncate(200);
    seen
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
        assert!(!wanted(&Screen { app_id: "com.example.game".into(), ..Default::default() }));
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
