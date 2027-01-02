#![cfg(target_os = "macos")]
//! Whether the real model finds controls that have no names, through the same
//! prompt and rules the app uses. Draw the pictures first:
//!   swiftc -O bench/sight/draw.swift -o /tmp/draw && mkdir -p /tmp/sight && /tmp/draw /tmp/sight
//!   SIGHT=/tmp/sight BERKELIUM_MODEL=… cargo test --release -p berkelium-host --test sight -- --ignored --nocapture

use berkelium_core::{action::Step, prompt, sight, Action, Picture, Planner, Screen};
use berkelium_host::brain::Brain;

#[test]
#[ignore = "needs a model that can see"]
fn finds_unnamed_controls() {
    let dir = std::path::Path::new(env!("CARGO_BIN_EXE_berkelium")).parent().unwrap();
    // macOS won't run a program that was written over while in use.
    let to = std::env::current_exe().unwrap().parent().unwrap().join("berkelium-brain");
    let _ = (std::fs::remove_file(&to), std::fs::copy(dir.join("berkelium-brain"), &to));
    let pictures = std::path::PathBuf::from(std::env::var_os("SIGHT").expect("SIGHT"));
    let mut brain = Brain::new(std::env::var_os("BERKELIUM_MODEL").expect("BERKELIUM_MODEL").into());
    let targets: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(pictures.join("targets.json")).unwrap()).unwrap();
    let (mut found, mut times) = (0, vec![]);
    let step = std::env::var("STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let targets: Vec<_> = targets.into_iter().step_by(step).collect();
    for t in &targets {
        let (scene, ask) = (t["scene"].as_str().unwrap(), t["ask"].as_str().unwrap());
        let n = |k: &str| t[k].as_f64().unwrap();
        let size = |k: &str, usual: u32| t[k].as_u64().map_or(usual, |v| v as u32);
        let rgb = std::fs::read(pictures.join(format!("{scene}.rgb"))).unwrap();
        let screen = Screen { app: "Studio".into(), app_id: "com.example.studio".into(), window: scene.into(), picture: Picture::new(size("W", 1280), size("H", 800), rgb, [0., 0., size("W", 1280) as f64, size("H", 800) as f64]), ..Default::default() };
        let picture = screen.picture.as_ref().unwrap();
        brain.show(Some(picture), false);
        // A place to drop something, not a control to press.
        if t["place"] == true {
            let began = std::time::Instant::now();
            let (_, to) = sight::locate(&mut brain, &prompt::system(&screen), picture, &format!("Put it at {ask}"), "the play button", Some(ask)).unwrap();
            times.push(began.elapsed().as_millis() as u64);
            let p = picture.on_screen(to);
            let (x, y) = (p[0] + p[2] / 2., p[1] + p[3] / 2.);
            let hit = x >= n("x") && x <= n("x") + n("w") && y >= n("y") && y <= n("y") + n("h");
            found += usize::from(hit);
            println!("{} {scene:<7} {ask:<42} off by {:.0}, {:.0}", if hit { "FOUND" } else { "MISS " }, x - n("x") - n("w") / 2., y - n("y") - n("h") / 2.);
            continue;
        }
        let reply = brain.plan(&prompt::system(&screen), &prompt::user(&format!("Click {ask}"), &[], &screen), None).unwrap();
        times.push(*brain.steps.last().unwrap());
        let mut action = Step::parse(&reply).unwrap().action;
        if let Action::ClickSeen { what, spot, .. } = &mut action {
            let began = std::time::Instant::now();
            *spot = sight::locate(&mut brain, &prompt::system(&screen), picture, &format!("Click {ask}"), what, None).unwrap().0;
            *times.last_mut().unwrap() += began.elapsed().as_millis() as u64;
        }
        let mut named = String::new();
        let hit = if let Action::ClickSeen { spot, .. } = &action {
            brain.show(Some(&picture.framed(*spot)), true);
            named = brain.write(sight::NAME, "What is inside the pink frame?", sight::LINE).unwrap();
            let p = picture.on_screen(*spot);
            let (x, y) = (p[0] + p[2] / 2., p[1] + p[3] / 2.);
            if std::env::var_os("SHOW").is_some() { println!("  off by {:.0}, {:.0}   size {:.0} by {:.0}, should be {:.0} by {:.0}", x - n("x") - n("w") / 2., y - n("y") - n("h") / 2., p[2], p[3], n("w"), n("h")); }
            x >= n("x") && x <= n("x") + n("w") && y >= n("y") && y <= n("y") + n("h")
        } else { false };
        found += usize::from(hit);
        println!("{} {scene:<7} {ask:<42} {}", if hit { "FOUND" } else { "MISS " }, if named.is_empty() { format!("{action:?}") } else { named });
    }
    times.sort();
    println!("{found} of {}, {} ms each", targets.len(), times[times.len() / 2]);
}
