//! Key presses sent to one app only, and noticing when the person steps in.

use core_graphics::event::{CGEvent, CGEventFlags};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use core_graphics::geometry::CGPoint;
use std::time::{Duration, Instant};

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state: i32, kind: u32) -> f64;
}
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

/// True while a password field has the keyboard, in any app, named or not.
pub fn typing_is_secret() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

const PAUSE: Duration = Duration::from_millis(8);

fn source() -> Result<CGEventSource, String> {
    // A private source, so held modifier keys on the real keyboard don't mix in.
    CGEventSource::new(CGEventSourceStateID::Private).map_err(|_| "macOS refused a keyboard event.".into())
}

thread_local! {
    /// Send keys the way a keyboard does, to whatever is in front. Needed where
    /// a window on one app's behalf belongs to another program, such as file
    /// dialogs. Off unless turned on for one action.
    static REAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Runs `what` with keys sent as a keyboard would, only while `pid` is in front.
pub fn as_keyboard<T>(what: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    REAL.with(|r| r.set(true));
    let out = what();
    REAL.with(|r| r.set(false));
    out
}
fn post(e: &CGEvent, pid: i32) -> Result<(), String> {
    if !REAL.with(|r| r.get()) {
        e.post_to_pid(pid);
        return Ok(());
    }
    if crate::desktop::in_front() != Some(pid) {
        return Err("Another app came to the front.".into());
    }
    e.post(core_graphics::event::CGEventTapLocation::HID);
    Ok(())
}

pub fn press(pid: i32, mods: &[&str], key: &str) -> Result<(), String> {
    let code = keycode(key).ok_or_else(|| format!("I can't press “{key}”."))?;
    let mut flags = CGEventFlags::CGEventFlagNull;
    for m in mods {
        flags |= match *m {
            "cmd" => CGEventFlags::CGEventFlagCommand,
            "shift" => CGEventFlags::CGEventFlagShift,
            "alt" => CGEventFlags::CGEventFlagAlternate,
            _ => CGEventFlags::CGEventFlagControl,
        };
    }
    for down in [true, false] {
        let e = CGEvent::new_keyboard_event(source()?, code, down).map_err(|_| "macOS refused a keyboard event.")?;
        e.set_flags(flags);
        post(&e, pid)?;
        std::thread::sleep(PAUSE);
    }
    Ok(())
}

/// Clicks or drags with the real pointer, then puts it back. Apps that draw
/// their own controls often ignore anything less.
pub fn point_and(pid: i32, from: (f64, f64), to: Option<(f64, f64)>, times: u8) -> Result<(), String> {
    use core_graphics::event::{CGEventTapLocation, CGEventType, CGMouseButton, EventField};
    let home = pointer();
    let send = |kind, at: (f64, f64), count: i64| -> Result<(), String> {
        let e = CGEvent::new_mouse_event(source()?, kind, CGPoint::new(at.0, at.1), CGMouseButton::Left).map_err(|_| "macOS refused a click.")?;
        e.set_integer_value_field(EventField::MOUSE_EVENT_CLICK_STATE, count);
        e.post(CGEventTapLocation::HID);
        std::thread::sleep(PAUSE * 4);
        Ok(())
    };
    // Something of another app's in the way would get the click instead.
    if crate::desktop::owner_at(from.0, from.1) != Some(pid) || to.is_some_and(|t| crate::desktop::owner_at(t.0, t.1) != Some(pid)) {
        return Err("Another window is in front of that spot.".into());
    }
    send(CGEventType::MouseMoved, from, 0)?;
    std::thread::sleep(PAUSE * 8);
    if let Some(to) = to {
        send(CGEventType::LeftMouseDown, from, 1)?;
        std::thread::sleep(PAUSE * 20);
        for n in 1..=24 {
            let f = n as f64 / 24.;
            send(CGEventType::LeftMouseDragged, (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f), 1)?;
        }
        std::thread::sleep(PAUSE * 25);
        send(CGEventType::LeftMouseUp, to, 1)?;
    } else {
        for n in 1..=i64::from(times.clamp(1, 2)) {
            send(CGEventType::LeftMouseDown, from, n)?;
            send(CGEventType::LeftMouseUp, from, n)?;
        }
    }
    std::thread::sleep(PAUSE * 6);
    send(CGEventType::MouseMoved, (home.x, home.y), 0)
}

/// Types text as characters, so it works on any keyboard layout.
pub fn type_text(pid: i32, text: &str) -> Result<(), String> {
    let chars: Vec<char> = text.chars().collect();
    for chunk in chars.chunks(16) {
        let s: String = chunk.iter().collect();
        for down in [true, false] {
            let e = CGEvent::new_keyboard_event(source()?, 0, down).map_err(|_| "macOS refused a keyboard event.")?;
            e.set_flags(CGEventFlags::CGEventFlagNull);
            e.set_string(&s);
            post(&e, pid)?;
            std::thread::sleep(PAUSE);
        }
    }
    Ok(())
}

fn keycode(key: &str) -> Option<u16> {
    const LETTERS: &[(&str, u16)] = &[
        ("a", 0), ("s", 1), ("d", 2), ("f", 3), ("h", 4), ("g", 5), ("z", 6), ("x", 7), ("c", 8), ("v", 9), ("b", 11),
        ("q", 12), ("w", 13), ("e", 14), ("r", 15), ("y", 16), ("t", 17), ("1", 18), ("2", 19), ("3", 20), ("4", 21),
        ("6", 22), ("5", 23), ("=", 24), ("9", 25), ("7", 26), ("-", 27), ("8", 28), ("0", 29), ("]", 30), ("o", 31),
        ("u", 32), ("[", 33), ("i", 34), ("p", 35), ("return", 36), ("l", 37), ("j", 38), ("'", 39), ("k", 40),
        (";", 41), ("\\", 42), (",", 43), ("/", 44), ("n", 45), ("m", 46), (".", 47), ("tab", 48), ("space", 49),
        ("`", 50), ("delete", 51), ("escape", 53), ("home", 115), ("pageup", 116), ("end", 119), ("pagedown", 121),
        ("left", 123), ("right", 124), ("down", 125), ("up", 126),
    ];
    LETTERS.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

/// Notices real input. Our own presses go straight to an app and never move
/// the pointer, so they don't count.
pub struct Watch {
    since: Instant,
    pointer: CGPoint,
}

impl Watch {
    pub fn start() -> Watch {
        Watch { since: Instant::now(), pointer: pointer() }
    }
    /// We moved the pointer ourselves. What came before doesn't count.
    pub fn moved(&mut self) {
        *self = Watch::start();
    }
    pub fn touched(&self) -> bool {
        let now = pointer();
        // A nudge of the desk shouldn't stop a task.
        if (now.x - self.pointer.x).hypot(now.y - self.pointer.y) > 40. {
            return true;
        }
        let elapsed = self.since.elapsed().as_secs_f64() - 0.4;
        // Left click, right click and key down, from physical devices.
        [1, 3, 10].iter().any(|k| unsafe { CGEventSourceSecondsSinceLastEventType(1, *k) } < elapsed)
    }
}

fn pointer() -> CGPoint {
    source()
        .and_then(|s| CGEvent::new(s).map_err(|_| String::new()))
        .map(|e| e.location())
        .unwrap_or(CGPoint::new(0., 0.))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares our idea of "touched" with the system's own idle clock.
    /// Watches only; it presses nothing.
    #[test]
    #[ignore = "watches the real mouse and keyboard for 50 seconds"]
    fn agrees_with_the_system_idle_clock() {
        let idle = || {
            let out = std::process::Command::new("ioreg").args(["-c", "IOHIDSystem"]).output().unwrap().stdout;
            let text = String::from_utf8_lossy(&out).into_owned();
            let line = text.lines().find(|l| l.contains("HIDIdleTime")).unwrap().to_string();
            line.rsplit('=').next().unwrap().trim().parse::<f64>().unwrap() / 1e9
        };
        let (mut quiet, mut touched, mut false_alarms, mut missed) = (0, 0, 0, 0);
        for _ in 0..20 {
            let watch = Watch::start();
            std::thread::sleep(Duration::from_millis(2500));
            let (ours, idle) = (watch.touched(), idle());
            match (ours, idle > 2.6, idle < 1.5) {
                (true, true, _) => false_alarms += 1,
                (false, true, _) => quiet += 1,
                (true, _, _) => touched += 1,
                (false, _, true) => missed += 1,
                _ => {}
            }
        }
        println!("quiet {quiet}, touched {touched}, false alarms {false_alarms}, input without a pause {missed}");
        assert_eq!(false_alarms, 0);
    }
}
