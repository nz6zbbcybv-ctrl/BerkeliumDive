use crate::ax::{as_nodes, as_rect, as_text, Node};
use crate::eyes::{self, Sight};
use crate::input::{as_keyboard, point_and, press, type_text, typing_is_secret, Watch};
use core_foundation::array::CFArray;
use core_foundation::string::CFString;
use core_graphics::geometry::CGRect;
use berkelium_core::action::{parse_keys, sum, Action};
use berkelium_core::{Desktop, Element, Screen};
use objc2_app_kit::NSRunningApplication;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

const BROWSERS: &[&str] = &["com.apple.Safari", "com.google.Chrome", "org.mozilla.firefox", "com.microsoft.edgemac", "com.brave.Browser", "company.thebrowser.Browser"];
const MAX_ELEMENTS: usize = 400;
const MAX_VISITS: usize = 4000;
const MAX_DEPTH: usize = 40;
const LOOK_BUDGET: Duration = Duration::from_millis(2000);
/// Rows read in full. Later ones are read by name only, which is far quicker.
const DETAILED_ROWS: usize = 40;

pub struct MacDesktop {
    /// The app being worked in. Berkelium Dive's own window never counts.
    pid: Option<i32>,
    nodes: Vec<Node>,
    /// Words read from a picture, numbered on from the controls.
    sights: Vec<Sight>,
    watch: Watch,
    names: CFArray<CFString>,
    inner: CFArray<CFString>,
    /// The screen the last action was chosen on.
    before: Option<Screen>,
    recent: Option<(Instant, Screen)>,
    /// Whether the last look found anything inside a web page.
    page: bool,
    /// The last step may have opened something in another app.
    opening: bool,
    /// Finder shows a new copy or folder up to a second after it is made.
    slow: bool,
    /// Where the last file dialog was sent.
    folder: Option<String>,
    /// The app and window last found to describe itself well.
    fluent: Option<(String, String)>,
    /// An app known to draw much of its own window.
    draws: Option<String>,
}

impl Default for MacDesktop {
    fn default() -> Self {
        Self::new()
    }
}

struct Walk<'a> {
    names: &'a CFArray<CFString>,
    inner: &'a CFArray<CFString>,
    rows: usize,
    view: Option<CGRect>,
    out: Vec<Element>,
    nodes: Vec<Node>,
    visits: usize,
    deadline: Instant,
    partial: bool,
    focus: Option<Node>,
    /// Inside a web page, where a list can be endless.
    web: bool,
    page: bool,
    scroll: bool,
    /// Inside an ordinary app's list, which is read to its end.
    list: bool,
    /// A part just ended. What follows needs its own heading.
    ended: bool,
}

impl MacDesktop {
    pub fn new() -> Self {
        let names = ["AXRole", "AXSubrole", "AXTitle", "AXDescription", "AXEnabled", "AXPosition", "AXSize", "AXPlaceholderValue", "AXChildren", "AXSelected"];
        MacDesktop {
            pid: None,
            nodes: vec![],
            sights: vec![],
            watch: Watch::start(),
            names: CFArray::from_CFTypes(&names.map(CFString::from_static_string)),
            inner: CFArray::from_CFTypes(&["AXRole", "AXSubrole", "AXValue", "AXDescription", "AXChildren"].map(CFString::from_static_string)),
            recent: None,
            before: None,
            page: false,
            opening: false,
            slow: false,
            folder: None,
            fluent: None,
            draws: None,
        }
    }

    fn target(&mut self) -> Result<i32, String> {
        if let Some(pid) = self.pid.filter(|p| running(*p).is_some()) {
            return Ok(pid);
        }
        let pid = in_front().or_else(front_window).ok_or("No app is open to work in.")?;
        self.pid = Some(pid);
        Ok(pid)
    }

    fn read(&mut self) -> Result<Screen, String> {
        let pid = self.target()?;
        let app = Node::app(pid);
        let (name, id) = running(pid).ok_or("That app has closed.")?;
        // Electron apps only describe themselves when asked to.
        app.set_flag("AXManualAccessibility", true);

        let window = window_of(&app);
        let mut screen = Screen { app: name, app_id: id, ..Default::default() };
        if let Some(bar) = app.node("AXMenuBar") {
            screen.menus = bar.nodes("AXChildren").iter().skip(1).map(|m| m.text("AXTitle")).filter(|t| !t.is_empty()).collect();
        }
        self.nodes.clear();
        let Some(window) = window else {
            screen.window = "(no window open)".into();
            return Ok(screen);
        };
        screen.window = window.text("AXTitle");
        screen.panel = panel_of(&window);
        let mut walk = Walk {
            names: &self.names,
            inner: &self.inner,
            rows: 0,
            view: as_rect(&window.get("AXPosition"), &window.get("AXSize")),
            out: vec![],
            nodes: vec![],
            visits: 0,
            deadline: Instant::now() + LOOK_BUDGET,
            partial: false,
            focus: app.node("AXFocusedUIElement").filter(|n| matches!(n.text("AXRole").as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField")),
            web: false,
            page: false,
            scroll: false,
            list: false,
            ended: false,
        };
        walk.visit(&window, 0);
        // A name being edited in a list, or a menu's search box.
        if let Some(n) = walk.focus.take() {
            walk.heading("being edited now", &n);
            (walk.view, walk.focus) = (None, Some(n.clone()));
            walk.visit(&n, 0);
        }
        screen.elements = walk.out;
        screen.partial = walk.partial;
        self.page = walk.page;
        self.nodes = walk.nodes;
        Ok(screen)
    }

    fn sight(&self, id: u32) -> Option<&Sight> {
        // One number goes to the heading above them.
        (id as usize).checked_sub(self.nodes.len() + 2).and_then(|i| self.sights.get(i))
    }

    /// The control with this id, if it is still what the person or model saw.
    fn same(&self, id: u32, seen: &Screen) -> Result<&Node, String> {
        let gone = || "That control changed or is gone.".to_string();
        let was = seen.element(id).ok_or_else(gone)?;
        let node = (id as usize).checked_sub(1).and_then(|i| self.nodes.get(i)).ok_or_else(gone)?;
        let v = node.many(&self.names);
        let (role, _) = role_of(&text(&v[0]), &text(&v[1])).ok_or_else(gone)?;
        // A row far down a list was read by its first words only.
        if role != was.role || !name_of(node, &v, role, &self.inner, 5).starts_with(&was.name) {
            return Err(gone());
        }
        if v[4].clone().map(as_text).as_deref() == Some("off") {
            return Err("That control is turned off right now.".into());
        }
        Ok(node)
    }

    fn open(&mut self, name: &str) -> Result<(), String> {
        let out = Command::new("/usr/bin/open").args(["-a", name]).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!("There is no app called {name}."));
        }
        let before = self.pid;
        let wanted = name.to_lowercase();
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            sleep(Duration::from_millis(80));
            let Some(pid) = in_front().or_else(front_window) else { continue };
            let named = running(pid).is_some_and(|(n, _)| {
                let n = n.to_lowercase();
                n.contains(&wanted) || wanted.contains(&n)
            });
            if named || (Some(pid) != before && Instant::now() + Duration::from_secs(5) > deadline) {
                self.pid = Some(pid);
                // Stage Manager can leave an app's window at the side of the screen.
                if let Some(w) = Node::app(pid).node("AXMainWindow") {
                    w.perform("AXRaise");
                }
                return Ok(());
            }
        }
        Err(format!("{name} did not come to the front."))
    }

    fn menu(&self, app: &Node, path: &[String]) -> Result<(), String> {
        let bar = app.node("AXMenuBar").ok_or("This app has no menus.")?;
        // Where the thing wanted really is, if it is in another menu.
        let elsewhere = || {
            let want = path.last().map(|p| plain(p)).unwrap_or_default();
            let words: Vec<&str> = want.split_whitespace().collect();
            let mut found: Vec<_> = menu_items(app).into_iter().filter_map(|p| {
                let t = plain(p.last()?);
                (!words.is_empty() && words.iter().all(|w| t.split_whitespace().any(|x| x == *w))).then(|| (t != want, t.len(), serde_json::json!(p).to_string()))
            }).collect();
            found.sort();
            found.truncate(3);
            if found.is_empty() { String::new() } else { format!(" It may be one of these instead: {}", found.into_iter().map(|f| f.2).collect::<Vec<_>>().join(" or ")) }
        };
        let mut level = bar.clone();
        for (i, want) in path.iter().enumerate() {
            let items = level.nodes("AXChildren");
            // Exact names only. "Move" must never match "Move to Trash".
            let Some(item) = items.iter().find(|m| plain(&m.text("AXTitle")) == plain(want)) else {
                let names: Vec<_> = items.iter().map(|m| m.text("AXTitle")).filter(|t| !t.is_empty()).take(40).collect();
                let better = elsewhere();
                return Err(if better.is_empty() { format!("There is no \"{want}\" here. Choices: {}", names.join(", ")) } else { format!("There is no \"{want}\" here.{better}") });
            };
            if i + 1 == path.len() {
                if item.flag("AXEnabled") == Some(false) {
                    return Err(format!("\"{want}\" is turned off right now."));
                }
                return item.perform("AXPress").then_some(()).ok_or_else(|| format!("\"{want}\" did not respond."));
            }
            level = item.nodes("AXChildren").into_iter().next().ok_or_else(|| format!("\"{want}\" has no submenu."))?;
        }
        Err("Empty menu choice.".into())
    }
}

impl Desktop for MacDesktop {
    fn look(&mut self) -> Result<Screen, String> {
        // `settle` has usually just read it.
        let mut screen = match self.recent.take() {
            Some((at, screen)) if at.elapsed() < Duration::from_millis(250) => screen,
            _ => self.read()?,
        };
        // A file that has only just appeared has no name for a moment.
        let until = Instant::now() + Duration::from_millis(1200);
        while nameless(&screen) && Instant::now() < until {
            sleep(Duration::from_millis(100));
            screen = self.read()?;
        }
        // A page that has only just opened says nothing for a moment.
        let until = Instant::now() + Duration::from_millis(1500);
        while !self.page && BROWSERS.contains(&screen.app_id.as_str()) && Instant::now() < until {
            sleep(Duration::from_millis(120));
            screen = self.read()?;
        }
        (self.sights, screen.picture) = match self.pid {
            Some(pid) if eyes::may(&screen) => {
                // Looking is quick but not free, so an app that describes its
                // window well isn't looked at again until that window changes.
                let here = (screen.app_id.clone(), screen.window.clone());
                if self.fluent.as_ref() == Some(&here) || (self.page && BROWSERS.contains(&screen.app_id.as_str())) {
                    (vec![], None)
                } else {
                    bring_out(&Node::app(pid), pid);
                    let seen = eyes::read(pid);
                    // An app that left things out once draws itself, whatever is showing now.
                    if self.draws.as_ref() == Some(&here.0) || eyes::silent(&screen) || eyes::leaves_out(&screen, &seen.0) {
                        if !eyes::silent(&screen) {
                            self.draws = Some(here.0);
                        }
                        seen
                    } else {
                        if eyes::speaks_fully(&screen, &seen.0) {
                            self.fluent = Some(here);
                        }
                        (vec![], None)
                    }
                }
            }
            _ => (vec![], None),
        };
        // A button that has a name is surer than the same word in the picture.
        self.sights.retain(|s| !screen.elements.iter().any(|e| e.enabled && !e.name.is_empty() && e.name.eq_ignore_ascii_case(s.text.trim())));
        eyes::add(&mut screen, self.nodes.len() as u32 + 1, &self.sights);
        Ok(screen)
    }

    fn act(&mut self, action: &Action, seen: &Screen) -> Result<(), String> {
        self.recent = None;
        self.before = Some(seen.clone());
        if let Action::OpenApp { app } = action {
            return self.open(app);
        }
        if matches!(action, Action::Wait) {
            sleep(Duration::from_millis(900));
            return Ok(());
        }
        let pid = self.target()?;
        self.opening = match action {
            Action::PressKeys { keys } => parse_keys(keys).is_some_and(|(m, k)| k == "o" && m == ["cmd"]),
            Action::ChooseMenu { path } => path.last().is_some_and(|p| p.starts_with("Open")),
            _ => false,
        };
        self.slow = seen.app_id == "com.apple.finder" && match action {
            Action::PressKeys { keys } => parse_keys(keys).is_some_and(|(m, k)| (m == ["cmd"] && ["d", "o", "up"].contains(&k.as_str())) || (m == ["cmd", "shift"] && k == "n")),
            Action::ChooseMenu { path } => path.last().is_some_and(|p| ["Duplicate", "New Folder", "Open", "Enclosing Folder"].contains(&p.as_str())),
            _ => false,
        };
        if running(pid).map(|r| r.1).as_deref() != Some(&seen.app_id) {
            return Err("The app changed before I could act.".into());
        }
        let app = Node::app(pid);
        match action {
            Action::Click { id } if self.sight(*id).is_some() => {
                let was = self.sight(*id).expect("just checked").clone();
                if seen.element(*id).is_none_or(|e| e.name != was.text) {
                    return Err("That control changed or is gone.".into());
                }
                app.set_flag("AXFrontmost", true);
                let now = eyes::still_there(&was, &eyes::read(pid).0).ok_or("Those words moved or are gone.")?;
                if self.watch.touched() {
                    return Err("You took over before I clicked.".into());
                }
                let done = point_and(pid, (now.x + now.w / 2., now.y + now.h / 2.), None, 1);
                self.watch.moved();
                sleep(Duration::from_millis(350));
                done
            }
            Action::ClickSeen { spot, .. } | Action::DragSeen { spot, .. } => {
                let was = seen.picture.as_ref().ok_or("There is no picture of this window.")?;
                app.set_flag("AXFrontmost", true);
                sleep(Duration::from_millis(60));
                let now = eyes::picture(pid).ok_or("I couldn't look at the window again.")?;
                if was.unlike(&now, *spot) > 0.25 {
                    return Err("That part of the window changed before I could press it. Look again.".into());
                }
                if self.watch.touched() {
                    return Err("You took over before I clicked.".into());
                }
                let middle = |s: [f64; 4]| (s[0] + s[2] / 2., s[1] + s[3] / 2.);
                let from = middle(now.on_screen(*spot));
                let done = match action {
                    Action::DragSeen { to, .. } => point_and(pid, from, Some(middle(now.on_screen(*to))), 1),
                    Action::ClickSeen { times, .. } => point_and(pid, from, None, *times),
                    _ => Ok(()),
                };
                self.watch.moved();
                sleep(Duration::from_millis(350));
                done
            }
            Action::GoTo { path } => {
                app.set_flag("AXFrontmost", true);
                sleep(Duration::from_millis(250));
                if self.watch.touched() {
                    return Err("You took over before I could go there.".into());
                }
                let went = as_keyboard(|| go_to(&app, pid, path));
                self.watch.moved();
                sleep(Duration::from_millis(700));
                self.folder = went.is_ok().then(|| path.clone());
                went
            }
            Action::TypeText { text } => {
                if typing_is_secret() {
                    return Err("I never type into password fields.".into());
                }
                app.set_flag("AXFrontmost", true);
                sleep(Duration::from_millis(60));
                type_text(pid, text)
            }
            Action::Click { id } => {
                let node = self.same(*id, seen)?;
                let role = &seen.element(*id).expect("checked by same").role;
                let actions = node.actions();
                // Apps that draw themselves often light the button up and then do
                // nothing. They need a real click.
                let place = as_rect(&node.get("AXPosition"), &node.get("AXSize")).filter(|r| seen.picture.is_some() && !matches!(role.as_str(), "field" | "text area") && r.size.width > 3. && r.size.height > 3.);
                if let Some(r) = place {
                    app.set_flag("AXFrontmost", true);
                    sleep(Duration::from_millis(60));
                    if self.watch.touched() {
                        return Err("You took over before I clicked.".into());
                    }
                    let done = point_and(pid, (r.origin.x + r.size.width / 2., r.origin.y + r.size.height / 2.), None, 1);
                    self.watch.moved();
                    sleep(Duration::from_millis(350));
                    return done;
                }
                let done = if matches!(role.as_str(), "row" | "cell") && node.set_flag("AXSelected", true) {
                    true
                } else if matches!(role.as_str(), "field" | "text area") {
                    node.set_flag("AXFocused", true)
                } else if let Some(a) = ["AXPress", "AXConfirm"].iter().find(|a| actions.iter().any(|b| b == *a)) {
                    node.perform(a)
                } else if role == "menu button" && actions.iter().any(|a| a == "AXShowMenu") {
                    node.perform("AXShowMenu")
                } else if role == "image" {
                    node.select_in_list()
                } else {
                    node.set_flag("AXSelected", true) || node.set_flag("AXFocused", true)
                };
                done.then_some(()).ok_or_else(|| "It did not respond to a click.".into())
            }
            Action::SetText { id, text } => {
                let node = self.same(*id, seen)?;
                let role = &seen.element(*id).expect("checked by same").role;
                if matches!(role.as_str(), "row" | "image") && seen.app_id == "com.apple.finder" {
                    // Finder's own rename: select, Return, type, Return.
                    let naming = |f: &Node| f.text("AXRole") == "AXTextField" && f.text("AXSubrole") != "AXSearchField";
                    // A folder just made is already waiting for its name.
                    let waiting = app.node("AXFocusedUIElement").filter(|f| naming(f));
                    let old = match &waiting {
                        Some(f) => f.text("AXValue"),
                        None => berkelium_core::risk::file_name(seen.element(*id).expect("checked by same")).to_string(),
                    };
                    let new = berkelium_core::risk::new_name(&old, text);
                    app.set_flag("AXFrontmost", true);
                    if waiting.is_none() {
                        if !node.choose() {
                            return Err(format!("I couldn't select {old}."));
                        }
                        sleep(Duration::from_millis(150));
                        press(pid, &[], "return")?;
                    }
                    let until = Instant::now() + Duration::from_millis(2000);
                    // Only type into a field that holds this file's name.
                    let field = loop {
                        let f = app.node("AXFocusedUIElement").filter(|f| naming(f) && f.text("AXValue") == old);
                        if f.is_some() || Instant::now() > until {
                            break f;
                        }
                        sleep(Duration::from_millis(60));
                    };
                    let Some(field) = field else { return Err(format!("Finder didn't let me rename {old}.")) };
                    if !(field.set_text("AXValue", &new) && field.text("AXValue") == new) {
                        press(pid, &[], "escape")?;
                        return Err(format!("Finder didn't take the new name for {old}."));
                    }
                    press(pid, &[], "return")?;
                    sleep(Duration::from_millis(400));
                    return Ok(());
                }
                if !matches!(role.as_str(), "field" | "text area" | "combo") {
                    return Err(format!("A {role} can't be typed into. Use a field, or click the app's buttons one at a time."));
                }
                if node.text("AXSubrole") == "AXSecureTextField" {
                    return Err("I never type into password fields.".into());
                }
                node.set_flag("AXFocused", true);
                // Some web pages accept the new text and quietly ignore it, so read it back.
                // A name typed in Finder counts only once Return is pressed.
                let naming = berkelium_core::agent::is_naming(action, seen);
                if node.set_text("AXValue", text) && node.text("AXValue") == *text {
                    return if naming { press(pid, &[], "return") } else { Ok(()) };
                }
                app.set_flag("AXFrontmost", true);
                sleep(Duration::from_millis(60));
                if node.flag("AXFocused") != Some(true) {
                    return Err("I couldn't put the cursor in that field.".into());
                }
                press(pid, &["cmd"], "a")?;
                type_text(pid, text)?;
                if naming { press(pid, &[], "return") } else { Ok(()) }
            }
            Action::ReplaceText { id, old, new } => {
                let node = self.same(*id, seen)?;
                if node.text("AXSubrole") == "AXSecureTextField" {
                    return Err("I never type into password fields.".into());
                }
                let before = node.text("AXValue");
                // The model is shown line breaks as spaces.
                let Some(spots) = find_words(&before, old) else { return Err(format!("\"{old}\" isn't in that text.")) };
                let spots = if new.is_empty() { whole_lines(&before, spots) } else { spots };
                let after = splice(&before, &spots, new);
                node.set_flag("AXFocused", true);
                // Last one first, so the earlier positions stay right. Changing
                // only the selection keeps fonts and links as they were.
                for (from, to) in spots.iter().rev() {
                    let units = |s: &str| s.encode_utf16().count();
                    if !(node.select(units(&before[..*from]), units(&before[*from..*to])) && node.set_text("AXSelectedText", new)) {
                        break;
                    }
                }
                let now = node.text("AXValue");
                if now == after || (now == before && node.set_text("AXValue", &after) && node.text("AXValue") == after) {
                    return Ok(());
                }
                Err("That text did not change the way I expected. Look at it before trying again.".into())
            }
            Action::MoveFile { id, into } => {
                let (file, folder) = (self.same(*id, seen)?.clone(), self.same(*into, seen)?.clone());
                let name = |id: &u32| seen.element(*id).map(|e| berkelium_core::risk::file_name(e).to_string()).unwrap_or_default();
                let (what, place) = (name(id), name(into));
                if std::path::Path::new(&place).extension().is_some_and(|e| { let e = e.to_string_lossy(); e.len() < 11 && !e.contains(' ') && e.chars().any(char::is_alphabetic) }) {
                    return Err(format!("{place} looks like a file, not a folder."));
                }
                if place.eq_ignore_ascii_case("trash") {
                    // Only ever reached with the person's yes.
                    if !file.choose() {
                        return Err(format!("I couldn't select {what}."));
                    }
                    app.set_flag("AXFrontmost", true);
                    sleep(Duration::from_millis(250));
                    return press(pid, &["cmd"], "delete");
                }
                let title = || app.node("AXFocusedWindow").map(|w| w.text("AXTitle")).unwrap_or_default();
                let start = title();
                app.set_flag("AXFrontmost", true);
                // Finder's own Copy and Move Item Here, so Undo works and it
                // asks before replacing a file of the same name.
                if !file.choose() {
                    return Err(format!("I couldn't select {what}."));
                }
                sleep(Duration::from_millis(150));
                press(pid, &["cmd"], "c")?;
                sleep(Duration::from_millis(250));
                if !folder.choose() {
                    return Err(format!("I couldn't select {place}."));
                }
                sleep(Duration::from_millis(150));
                press(pid, &["cmd"], "o")?;
                let until = Instant::now() + Duration::from_millis(3000);
                while title() != place {
                    if Instant::now() > until {
                        return Err(format!("{place} did not open as a folder, so nothing was moved."));
                    }
                    sleep(Duration::from_millis(80));
                }
                sleep(Duration::from_millis(250));
                if self.watch.touched() {
                    return Err("You took over before the file was moved.".into());
                }
                press(pid, &["cmd", "alt"], "v")?;
                // Believe it only once the file can be seen in there.
                let until = Instant::now() + Duration::from_millis(4000);
                loop {
                    sleep(Duration::from_millis(250));
                    let Some(w) = app.node("AXFocusedWindow") else { continue };
                    if w.nodes("AXChildren").iter().any(|c| c.text("AXRole") == "AXSheet") || w.text("AXTitle") != place {
                        return Err("Finder is asking something before it moves the file. Read the screen.".into());
                    }
                    // The sidebar and path bar don't list files.
                    if w.holds(&what, &mut 1500) {
                        break;
                    }
                    if Instant::now() > until {
                        return Err(format!("{what} did not arrive in {place}."));
                    }
                }
                if start != place {
                    press(pid, &["cmd"], "[")?;
                    sleep(Duration::from_millis(500));
                }
                Ok(())
            }
            Action::PressKeys { keys } if seen.app_id == "com.apple.calculator" && sum(keys).is_some() => {
                app.set_flag("AXFrontmost", true);
                sleep(Duration::from_millis(60));
                press(pid, &[], "escape")?; // Clears the last sum.
                sum(keys).unwrap_or_default().chars().try_for_each(|c| type_text(pid, &c.to_string()))
            }
            Action::PressKeys { keys } => {
                let (mods, key) = parse_keys(keys).ok_or("I don't know those keys.")?;
                app.set_flag("AXFrontmost", true);
                sleep(Duration::from_millis(60));
                if seen.panel.is_some() {
                    if self.watch.touched() {
                        return Err("You took over before I pressed it.".into());
                    }
                    sleep(Duration::from_millis(150));
                    let all = mods == ["cmd"] && key == "a" && seen.panel == Some(berkelium_core::Panel::Open);
                    let first = self.folder.as_deref().filter(|_| all).and_then(first_file);
                    let done = as_keyboard(|| {
                        // In columns the folder itself is still the one chosen,
                        // so go to a file inside it before choosing them all.
                        if let Some(f) = &first {
                            go_to(&app, pid, f)?;
                            sleep(Duration::from_millis(500));
                        }
                        press(pid, &mods, &key)
                    });
                    self.watch.moved();
                    return done;
                }
                press(pid, &mods, &key)
            }
            Action::ChooseMenu { path } => {
                app.set_flag("AXFrontmost", true);
                self.menu(&app, path)
            }
            Action::Scroll { id, down } => {
                let mut node = Some(self.same(*id, seen)?.clone());
                for _ in 0..12 {
                    let Some(n) = node else { break };
                    if let Some(bar) = n.node("AXVerticalScrollBar") {
                        let part = if *down { "AXIncrementPage" } else { "AXDecrementPage" };
                        if let Some(b) = bar.nodes("AXChildren").iter().find(|c| c.text("AXSubrole") == part) {
                            return b.perform("AXPress").then_some(()).ok_or_else(|| "It did not scroll.".into());
                        }
                        use core_foundation::number::CFNumber;
                        let now = bar.get("AXValue").and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_f64()).unwrap_or(0.);
                        let next = (now + if *down { 0.2 } else { -0.2 }).clamp(0., 1.);
                        return bar.set("AXValue", &CFNumber::from(next)).then_some(()).ok_or_else(|| "It did not scroll.".into());
                    }
                    node = n.node("AXParent");
                }
                app.set_flag("AXFrontmost", true);
                press(pid, &[], if *down { "pagedown" } else { "pageup" })
            }
            Action::OpenApp { .. } | Action::Wait | Action::AskUser { .. } | Action::Done { .. } | Action::UseTool { .. } | Action::UseSkill { .. } => Ok(()),
        }
    }

    fn place(&self, action: &Action, seen: &Screen) -> Option<[f64; 4]> {
        if let Action::ClickSeen { spot, .. } | Action::DragSeen { spot, .. } = action {
            return Some(seen.picture.as_ref()?.on_screen(*spot));
        }
        if let Action::Click { id } = action {
            if let Some(s) = self.sight(*id) {
                return Some([s.x, s.y, s.w, s.h]);
            }
        }
        let node = match action {
            Action::Click { id } | Action::SetText { id, .. } | Action::ReplaceText { id, .. } | Action::MoveFile { id, .. } | Action::Scroll { id, .. } => self.nodes.get((*id as usize).checked_sub(1)?)?.clone(),
            Action::ChooseMenu { path } => Node::app(self.pid?).node("AXMenuBar")?.nodes("AXChildren").into_iter().find(|m| plain(&m.text("AXTitle")) == plain(&path[0]))?,
            _ => return None,
        };
        let r = as_rect(&node.get("AXPosition"), &node.get("AXSize"))?;
        Some([r.origin.x, r.origin.y, r.size.width, r.size.height])
    }

    fn menu_items(&mut self) -> Vec<Vec<String>> {
        self.pid.map(|p| menu_items(&Node::app(p))).unwrap_or_default()
    }

    fn taken_over(&mut self) -> bool {
        self.watch.touched()
    }
    fn resume(&mut self) {
        self.watch = Watch::start();
    }

    fn settle(&mut self) {
        // Opening a document can bring up another app. Follow it there. A
        // switch the person makes themselves counts as taking over instead.
        if std::mem::take(&mut self.opening) {
            let title = |pid: i32| Node::app(pid).node("AXFocusedWindow").map(|w| w.text("AXTitle"));
            let was = self.pid.and_then(title);
            let until = Instant::now() + Duration::from_millis(2500);
            while Instant::now() < until {
                sleep(Duration::from_millis(100));
                match in_front() {
                    Some(p) if Some(p) != self.pid => {
                        self.pid = Some(p);
                        sleep(Duration::from_millis(300));
                        break;
                    }
                    Some(p) if title(p) != was => break, // Opened right here, like a folder.
                    _ => {}
                }
            }
        }
        let began = Instant::now();
        let deadline = began + Duration::from_millis(1800);
        sleep(Duration::from_millis(40));
        let started = Instant::now();
        let mut last = self.read().ok();
        // A crowded window takes long enough to read that it has settled by then.
        if started.elapsed() > Duration::from_millis(500) {
            self.recent = last.map(|s| (Instant::now(), s));
            return;
        }
        while Instant::now() < deadline {
            sleep(Duration::from_millis(60));
            let now = self.read().ok();
            // Most steps show at once. One that has shown nothing yet gets
            // longer, because the app may only be slow.
            let waiting = now == self.before && began.elapsed() < Duration::from_millis(if self.slow { 1500 } else { 260 });
            if now == last && !waiting {
                break;
            }
            last = now;
        }
        self.recent = last.map(|s| (Instant::now(), s));
    }
}

impl Walk<'_> {
    fn visit(&mut self, node: &Node, depth: usize) {
        self.visits += 1;
        if self.out.len() >= MAX_ELEMENTS || self.visits > MAX_VISITS || depth > MAX_DEPTH || Instant::now() > self.deadline {
            self.partial = true;
            return;
        }
        let v = node.many(self.names);
        if let (Some(view), Some(r)) = (self.view, as_rect(&v[5], &v[6])) {
            let outside = r.origin.x + r.size.width < view.origin.x
                || r.origin.y + r.size.height < view.origin.y
                || r.origin.x > view.origin.x + view.size.width
                || r.origin.y > view.origin.y + view.size.height;
            // Zero-sized containers can still hold visible controls.
            if outside && !self.list && r.size.width > 0. && r.size.height > 0. {
                // Out of sight, but only worth mentioning if it can be scrolled to.
                self.partial |= self.web || self.scroll;
                return;
            }
        }
        let kind = text(&v[0]);
        let was = (self.web, self.scroll, self.list);
        self.web |= kind == "AXWebArea";
        self.scroll |= kind == "AXScrollArea";
        // Some lists, such as Finder's icons, only mention what is in view.
        if kind == "AXList" && self.scroll && !self.web && node.node("AXParent").and_then(|p| p.node("AXVerticalScrollBar")).is_some() {
            self.partial = true;
        }
        let part = !self.web && matches!(kind.as_str(), "AXOutline" | "AXTable" | "AXList" | "AXToolbar" | "AXBrowser");
        if part {
            self.list = kind == "AXOutline" || kind == "AXTable";
            let named = text(&v[3]);
            // A nameless list inside a named, still empty one adds nothing.
            if !(named.is_empty() && self.out.last().is_some_and(|e| e.role == "part")) {
                self.heading(if named.is_empty() { &kind[2..] } else { &named }, node);
            }
        }
        let mut inside = true;
        if let Some((role, whole)) = role_of(&text(&v[0]), &text(&v[1])) {
            let secure = text(&v[1]) == "AXSecureTextField";
            self.rows += usize::from(role == "row");
            let name = name_of(node, &v, role, self.inner, if role == "row" && self.rows > DETAILED_ROWS { 1 } else { 5 });
            let value = match role {
                "field" | "text area" | "checkbox" | "switch" | "radio" | "popup" | "slider" | "combo" if !secure => node.text("AXValue"),
                // A label can have both a name and contents, like a calculator's display.
                "text" => Some(node.text("AXValue")).filter(|v| *v != name).unwrap_or_default(),
                "row" | "cell" | "tab" | "image" if matches!(text(&v[9]).as_str(), "on" | "1") => "selected".into(),
                _ => String::new(),
            };
            let enabled = v[4].clone().map(as_text).as_deref() != Some("off");
            let empty = name.is_empty() && value.is_empty() && matches!(role, "text" | "image" | "row" | "cell");
            if !empty {
                if std::mem::take(&mut self.ended) {
                    self.heading("elsewhere in the window", node);
                }
                let focused = self.focus.as_ref() == Some(node);
                if focused {
                    self.focus = None;
                }
                self.nodes.push(node.clone());
                self.out.push(Element { id: self.nodes.len() as u32, role: role.into(), name, value, enabled, secure, focused });
                inside = !whole;
                self.page |= self.web;
            }
        }
        if inside {
            for child in v[8].clone().map(as_nodes).unwrap_or_default() {
                self.visit(&child, depth + 1);
            }
        }
        (self.web, self.scroll, self.list) = was;
        self.ended |= part;
    }

    fn heading(&mut self, name: &str, node: &Node) {
        self.ended = false;
        // An empty part leaves no heading behind.
        if self.out.last().is_some_and(|e| e.role == "part") {
            self.out.pop();
            self.nodes.pop();
        }
        self.nodes.push(node.clone());
        self.out.push(Element { id: self.nodes.len() as u32, role: "part".into(), name: name.to_lowercase(), enabled: true, ..Default::default() });
    }
}

/// Our word for a control, and whether it is complete in itself (so there is
/// no need to list what is inside it).
fn role_of(role: &str, subrole: &str) -> Option<(&'static str, bool)> {
    Some(match (role, subrole) {
        (_, "AXCloseButton" | "AXMinimizeButton" | "AXFullScreenButton" | "AXZoomButton") => return None,
        // Parts of a scroll bar. Scrolling has its own action.
        (_, "AXIncrementPage" | "AXDecrementPage" | "AXIncrementArrow" | "AXDecrementArrow") => return None,
        ("AXButton", "AXTabButton") => ("tab", true),
        ("AXRadioButton", "AXTabButton") => ("tab", true),
        ("AXCheckBox", "AXSwitch") => ("switch", true),
        ("AXButton", _) => ("button", true),
        // An open menu appears inside the button that opened it.
        ("AXMenuItem", _) => ("menu item", true),
        ("AXMenuButton", _) => ("menu button", false),
        ("AXPopUpButton", _) => ("popup", false),
        ("AXCheckBox", _) => ("checkbox", true),
        ("AXRadioButton", _) => ("radio", true),
        ("AXTextField" | "AXSearchField", _) => ("field", true),
        ("AXTextArea", _) => ("text area", true),
        ("AXComboBox", _) => ("combo", true),
        ("AXSlider", _) => ("slider", true),
        ("AXLink", _) => ("link", true),
        ("AXRow", _) => ("row", true),
        ("AXCell", _) => ("cell", true),
        ("AXDisclosureTriangle", _) => ("disclosure", true),
        ("AXStaticText" | "AXHeading", _) => ("text", true),
        ("AXImage", _) => ("image", true),
        _ => return None,
    })
}

fn text(v: &Option<core_foundation::base::CFType>) -> String {
    v.clone().map(as_text).unwrap_or_default()
}

fn name_of(node: &Node, v: &[Option<core_foundation::base::CFType>], role: &str, inner: &CFArray<CFString>, most: usize) -> String {
    for i in [2, 3, 7] {
        let t = text(&v[i]);
        if !t.trim().is_empty() {
            return t;
        }
    }
    match role {
        "text" => node.text("AXValue"),
        "row" | "cell" | "link" | "button" | "tab" => {
            let mut parts = vec![];
            let children = v[8].clone().map(as_nodes).unwrap_or_default();
            inner_text(children, 0, inner, most, &mut parts);
            parts.join(" · ")
        }
        "image" => String::new(),
        _ => node.node("AXTitleUIElement").map(|n| n.text("AXValue")).filter(|t| !t.is_empty()).unwrap_or_else(|| node.text("AXHelp")),
    }
}

/// Words shown inside a control that has no name of its own, such as a file in
/// a list. One question per part: asking an app is slow, and lists are long.
fn inner_text(children: Vec<Node>, depth: usize, names: &CFArray<CFString>, most: usize, parts: &mut Vec<String>) {
    for child in children {
        if parts.len() >= most || depth > 4 {
            return;
        }
        let v = child.many(names);
        let t = match text(&v[0]).as_str() {
            "AXStaticText" | "AXTextField" if text(&v[1]) != "AXSecureTextField" => text(&v[2]),
            "AXImage" => text(&v[3]),
            _ => String::new(),
        };
        if t.trim().is_empty() {
            inner_text(v[4].clone().map(as_nodes).unwrap_or_default(), depth + 1, names, most, parts);
        } else if !parts.contains(&t) {
            parts.push(t);
        }
    }
}

/// Everywhere `old` appears, treating any run of white space as one space.
fn find_words(text: &str, old: &str) -> Option<Vec<(usize, usize)>> {
    let want: Vec<char> = old.replace("\\n", "\n").trim().chars().collect();
    let (mut spots, mut from) = (vec![], 0);
    while !want.is_empty() && from < text.len() {
        let (mut i, mut at) = (0, from);
        let mut rest = text[from..].chars().peekable();
        while i < want.len() {
            if want[i].is_whitespace() {
                let mut any = false;
                while let Some(c) = rest.next_if(|c| c.is_whitespace()) { at += c.len_utf8(); any = true }
                if !any { break }
                while i < want.len() && want[i].is_whitespace() { i += 1 }
            } else {
                let Some(c) = rest.next_if(|c| same_char(*c, want[i])) else { break };
                at += c.len_utf8();
                i += 1;
            }
        }
        if i == want.len() {
            spots.push((from, at));
            from = at;
        } else {
            from += text[from..].chars().next().map_or(1, char::len_utf8);
        }
    }
    (!spots.is_empty()).then_some(spots)
}

/// Taking away all of a line takes its line break too, so no gap is left.
fn whole_lines(text: &str, spots: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    spots.into_iter().map(|(a, b)| {
        let (starts, rest) = (a == 0 || text[..a].ends_with('\n'), &text[b..]);
        match (starts, rest.starts_with('\n'), rest.is_empty()) {
            (true, true, _) => (a, b + 1),
            (true, _, true) if a > 0 => (a - 1, b),
            _ => (a, b),
        }
    }).collect()
}

/// The prompt swaps a few characters that could confuse the model.
fn same_char(real: char, shown: char) -> bool {
    real == shown || matches!((real, shown), ('"', '\'') | ('<', '‹') | ('>', '›') | ('[', '(') | (']', ')') | ('’', '\'') | ('“' | '”', '\''))
}

fn splice(text: &str, spots: &[(usize, usize)], new: &str) -> String {
    let (mut out, mut from) = (String::new(), 0);
    for (a, b) in spots {
        out += &text[from..*a];
        out += new;
        from = *b;
    }
    out + &text[from..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removed_line_leaves_no_gap() {
        let cut = |old: &str| { let t = "Lena\nOmar\nPriya Omar"; splice(t, &whole_lines(t, find_words(t, old).unwrap()), "") };
        assert_eq!(cut("Omar"), "Lena\nPriya ");
        assert_eq!(cut("Priya Omar"), "Lena\nOmar");
        assert_eq!(cut("Lena"), "Omar\nPriya Omar");
    }

    #[test]
    fn changes_only_the_words_asked_for() {
        let text = "Café on Monday.\nBring “tea”.\nMonday again 🙂";
        let swap = |old: &str, new: &str| find_words(text, old).map(|s| splice(text, &s, new));
        assert_eq!(swap("Monday", "Friday").unwrap(), "Café on Friday.\nBring “tea”.\nFriday again 🙂");
        assert_eq!(swap("Monday. Bring 'tea'", "x").unwrap(), "Café on x.\nMonday again 🙂");
        assert_eq!(swap("Tuesday", "x"), None);
        assert_eq!(swap("  ", "x"), None);
    }
}

fn nameless(s: &Screen) -> bool {
    s.app_id == "com.apple.finder" && s.elements.iter().any(|e| matches!(e.role.as_str(), "row" | "image") && e.name.is_empty() && e.value == "selected") && !s.elements.iter().any(|e| e.focused)
}

fn plain(s: &str) -> String {
    s.trim().trim_end_matches('…').trim_end_matches("...").trim().to_lowercase()
}

fn running(pid: i32) -> Option<(String, String)> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    let id = app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default();
    let name = app.localizedName().map(|s| s.to_string()).unwrap_or_else(|| id.clone());
    Some((name, id))
}

/// Berkelium Dive's own window belongs to the process that started this one.
fn ours(pid: i32) -> bool {
    pid == std::process::id() as i32 || pid == std::os::unix::process::parent_id() as i32
}

/// Everything in an app's menus that can be chosen now, one level of submenu deep.
fn menu_items(app: &Node) -> Vec<Vec<String>> {
    let Some(bar) = app.node("AXMenuBar") else { return vec![] };
    let inside = |n: &Node| -> Vec<(Node, String)> {
        n.nodes("AXChildren").into_iter().flat_map(|m| m.nodes("AXChildren")).map(|i| { let t = i.text("AXTitle"); (i, t) }).filter(|(_, t)| !t.is_empty()).collect()
    };
    let until = Instant::now() + Duration::from_millis(1500);
    let mut out = vec![];
    for menu in bar.nodes("AXChildren").iter().skip(1) {
        let name = menu.text("AXTitle");
        for (item, title) in inside(menu) {
            if Instant::now() > until {
                return out;
            }
            let more = inside(&item);
            if more.is_empty() {
                if item.flag("AXEnabled") != Some(false) {
                    out.push(vec![name.clone(), title]);
                }
            } else {
                out.extend(more.into_iter().filter(|(n, _)| n.flag("AXEnabled") != Some(false)).map(|(_, t)| vec![name.clone(), title.clone(), t]));
            }
        }
    }
    out
}

/// Uses the "Go to the folder" box that every macOS file dialog has.
fn go_to(app: &Node, pid: i32, path: &str) -> Result<(), String> {
    press(pid, &["cmd", "shift"], "g")?;
    sleep(Duration::from_millis(700));
    if typing_is_secret() {
        return Err("I never type into password fields.".into());
    }
    press(pid, &["cmd"], "a")?;
    type_text(pid, path)?;
    sleep(Duration::from_millis(600));
    // It looks the path up as it is typed, and ignores Return until then.
    let waiting = || app.node("AXFocusedUIElement").is_some_and(|f| f.text("AXValue").trim_end_matches('/') == path.trim_end_matches('/'));
    for _ in 0..8 {
        press(pid, &[], "return")?;
        sleep(Duration::from_millis(500));
        if !waiting() {
            return Ok(());
        }
    }
    press(pid, &[], "escape")?;
    Err(format!("There is nothing at {path}."))
}

/// The first file in a folder, by name, leaving out hidden ones.
fn first_file(folder: &str) -> Option<String> {
    let folder = match folder.strip_prefix('~') {
        Some(rest) => format!("{}{rest}", std::env::var("HOME").ok()?),
        None => folder.to_string(),
    };
    let mut all: Vec<String> = std::fs::read_dir(folder).ok()?.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.') && e.path().is_file()).map(|e| e.path().to_string_lossy().into_owned()).collect();
    all.sort();
    all.into_iter().next()
}

/// The window to work in.
fn window_of(app: &Node) -> Option<Node> {
        // Some apps keep a tiny helper window that can take the focus.
        let real = |w: &Node| as_rect(&w.get("AXPosition"), &w.get("AXSize")).is_none_or(|r| r.size.width > 90. && r.size.height > 50.);
        // A message that blocks the rest of the app comes first, whatever has the focus.
        let focused = app.node("AXFocusedWindow").filter(real);
        let blocks = |w: &Node| w.flag("AXModal") == Some(true);
        focused.clone().filter(blocks)
            .or_else(|| app.nodes("AXWindows").into_iter().find(|w| real(w) && blocks(w)))
            .or(focused)
            .or_else(|| app.node("AXMainWindow").filter(real))
            .or_else(|| app.nodes("AXWindows").into_iter().find(real))
            .or_else(|| app.node("AXFocusedWindow"))
}

/// Stage Manager, or another app, can keep a window out of reach. Brings it
/// forward before looking at it.
fn bring_out(app: &Node, pid: i32) {
    let Some(w) = window_of(app) else { return };
    let Some(r) = as_rect(&w.get("AXPosition"), &w.get("AXSize")) else { return };
    let hidden = || [(0.5, 0.5), (0.3, 0.7), (0.7, 0.3)].iter().filter(|(x, y)| blocker(r.origin.x + r.size.width * x, r.origin.y + r.size.height * y, pid).is_some()).count() >= 2;
    if hidden() {
        app.set_flag("AXFrontmost", true);
        w.perform("AXRaise");
        let until = Instant::now() + Duration::from_millis(1500);
        while hidden() && Instant::now() < until {
            sleep(Duration::from_millis(100));
        }
        sleep(Duration::from_millis(300));
    }
}

/// Whether this window, or a sheet on it, is macOS's own file dialog.
fn panel_of(window: &Node) -> Option<berkelium_core::Panel> {
    let kind = |n: &Node| match n.text("AXIdentifier").as_str() {
        "open-panel" => Some(berkelium_core::Panel::Open),
        "save-panel" => Some(berkelium_core::Panel::Save),
        _ => None,
    };
    kind(window).or_else(|| window.nodes("AXChildren").iter().filter(|c| c.text("AXRole") == "AXSheet").find_map(kind))
}

/// The app in front, unless it is this one. The system's note of which app has
/// the keyboard can lag behind for apps that draw their own windows, so it
/// counts only if that app is also the active one.
pub(crate) fn in_front() -> Option<i32> {
    let active = |pid: i32| NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|a| a.isActive());
    let said = Node::focused_app();
    if let Some(pid) = said.filter(|p| active(*p)) {
        return (!ours(pid)).then_some(pid);
    }
    owners().into_iter().find(|p| active(*p)).or(said).filter(|p| !ours(*p))
}

/// Every app with a window on screen, front first.
fn owners() -> Vec<i32> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_graphics::window::*;
    let Some(list) = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID) else { return vec![] };
    let mut out: Vec<i32> = list.iter().filter_map(|w| {
        let d: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as _) };
        d.find(unsafe { CFString::wrap_under_get_rule(kCGWindowOwnerPID) }).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i32())
    }).collect();
    let mut had = std::collections::HashSet::new();
    out.retain(|p| had.insert(*p));
    out
}

/// What would get a click here instead of this app, if anything.
pub(crate) fn blocker(x: f64, y: f64, pid: i32) -> Option<String> {
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_graphics::window::*;
    let list = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID)?;
    for w in list.iter() {
        let d: CFDictionary<CFString, CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as _) };
        let get = |k| d.find(unsafe { CFString::wrap_under_get_rule(k) });
        let number = |k| get(k).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_f64());
        let Some(bounds) = get(unsafe { kCGWindowBounds }) else { continue };
        let bounds: CFDictionary = unsafe { CFDictionary::wrap_under_get_rule(bounds.as_CFTypeRef() as _) };
        let Some(r) = CGRect::from_dict_representation(&bounds) else { continue };
        let inside = x >= r.origin.x && y >= r.origin.y && x < r.origin.x + r.size.width && y < r.origin.y + r.size.height;
        let owner = get(unsafe { kCGWindowOwnerName }).and_then(|v| v.downcast::<CFString>()).map(|n| n.to_string()).unwrap_or_default();
        // The system keeps see-through windows over the whole screen.
        if !inside || ["Window Server", "Dock"].contains(&owner.as_str()) || number(unsafe { kCGWindowAlpha }).unwrap_or(1.) <= 0.05 {
            continue;
        }
        // So does Notification Center while it shows something. macOS knows
        // whether it is really in the way at this point.
        if r.size.width > 1000. && r.size.height > 600. && number(unsafe { kCGWindowLayer }).unwrap_or(0.) > 0. && Node::owner_at(x, y) == Some(pid) {
            return None;
        }
        return (number(unsafe { kCGWindowOwnerPID }) != Some(pid as f64)).then(|| if owner.is_empty() { "Another window".into() } else { owner });
    }
    Some("Nothing of this app".into())
}

fn front_window() -> Option<i32> {
    use core_foundation::base::TCFType;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    use core_graphics::window::*;
    let list = copy_window_info(kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID)?;
    let number = |d: &CFDictionary<CFString, core_foundation::base::CFType>, k| {
        d.find(unsafe { CFString::wrap_under_get_rule(k) }).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_i32())
    };
    list.iter().find_map(|w| {
        let d: CFDictionary<CFString, core_foundation::base::CFType> = unsafe { CFDictionary::wrap_under_get_rule(*w as _) };
        let pid = number(&d, unsafe { kCGWindowOwnerPID })?;
        (number(&d, unsafe { kCGWindowLayer }) == Some(0) && !ours(pid)).then_some(pid)
    })
}
