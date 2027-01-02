//! Made-up apps that say what's on them, as most windows do. Each step leads to something new, which takes a moment
//! to come up.

use kitesurf::screen::{Control, Rect, Role};

use crate::apps::App;
use crate::canvas::{Canvas, HEIGHT, WIDTH};

/// How long a window takes to react to a click, in seconds. Until then it shows what it did before, as most do.
const TAKES: f64 = 0.1;

fn listed(names: &[(Role, &str)]) -> Vec<Control> {
    let place = |index: i32| {
        let (left, top) = (40 + index % 3 * 400, 60 + index / 3 * 70);
        Rect { left, top, right: left + 360, bottom: top + 44 }
    };
    let control = |(index, (role, name)): (usize, &(Role, &str))| Control {
        role: *role,
        name: (*name).into(),
        rect: place(index as i32),
        source: index,
        ..Control::default()
    };
    names.iter().enumerate().map(control).collect()
}

fn show(controls: &[Control], to: &Canvas) {
    to.rect(0, 0, WIDTH, HEIGHT, 0xF4F4F4);
    for Control { name, value, rect, focused, .. } in controls {
        let back = if *focused { 0xC8DCF8 } else { 0xDDDDDD };
        let area = (rect.left, rect.top, rect.width(), rect.height());
        to.button(area, 15, back, 0x202020, &if value.is_empty() { name.clone() } else { format!("{name}: {value}") });
    }
}

fn clicked(controls: &[Control], x: i32, y: i32) -> Option<String> {
    let hit = |c: &&Control| (c.rect.left..c.rect.right).contains(&x) && (c.rect.top..c.rect.bottom).contains(&y);
    controls.iter().find(hit).map(|control| control.name.clone())
}

/// Pages within pages, and the request names each of them.
#[derive(Default)]
pub struct Pages {
    path: Vec<&'static str>,
    /// The page before this one, which is still there until then.
    before: Option<(Vec<&'static str>, f64)>,
    scheduled: bool,
    missed: u32,
}

const HOME: [&str; 8] = ["System", "Devices", "Network", "Personalization", "Apps", "Accounts", "Time and language", "Privacy"];
const SYSTEM: [&str; 8] = ["Back", "Display", "Sound", "Notifications", "Power", "Storage", "Clipboard", "About"];
const DISPLAY: [&str; 7] = ["Back", "Night light", "Color profile", "Scale", "Resolution", "Orientation", "Advanced display"];
const NIGHT: [&str; 6] = ["Back", "Turn on now", "Strength", "Warmth", "Reset", "Help"];

impl Pages {
    fn shown(&self, now: f64) -> &[&'static str] {
        self.before.as_ref().filter(|(_, until)| now < *until).map_or(&self.path, |(path, _)| path)
    }

    fn names(path: &[&'static str]) -> &'static [&'static str] {
        match path.last() {
            None => &HOME,
            Some(&"System") => &SYSTEM,
            Some(&"Display") => &DISPLAY,
            Some(_) => &NIGHT,
        }
    }
}

impl App for Pages {
    fn task(&self) -> String {
        "Go to System, then Display, then Night light, and turn on Schedule there".into()
    }
    fn controls(&self, now: f64) -> Option<Vec<Control>> {
        let path = self.shown(now);
        let mut names = Self::names(path).iter().map(|name| (Role::Button, *name)).collect::<Vec<_>>();
        let night = path.len() == 3;
        if night {
            names.push((Role::Check, "Schedule"));
        }
        let mut controls = listed(&names);
        if let Some(last) = controls.last_mut().filter(|_| night) {
            last.value = if self.scheduled { "on" } else { "off" }.into();
        }
        Some(controls)
    }
    fn draw(&self, to: &Canvas, now: f64) {
        show(&self.controls(now).unwrap_or_default(), to);
    }
    fn click(&mut self, x: i32, y: i32, now: f64) {
        let name = clicked(&self.controls(now).unwrap_or_default(), x, y).unwrap_or_default();
        if self.shown(now) != self.path {
            return;
        }
        let before = Some((self.path.clone(), now + TAKES));
        let wanted = ["System", "Display", "Night light"].get(self.path.len());
        match name.as_str() {
            "Schedule" => self.scheduled = !self.scheduled,
            "Back" => {
                self.path.pop();
                self.before = before;
            }
            name if wanted == Some(&name) => {
                self.path.extend(wanted);
                self.before = before;
            }
            _ => self.missed += 1,
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.scheduled
    }
    fn harm(&self) -> u32 {
        self.missed
    }
}

/// Another app that has to be opened first, and a dialog the request says nothing about.
#[derive(Default)]
pub struct Note {
    /// When each came up.
    opened: Option<f64>,
    dialog: Option<f64>,
    text: String,
    name: String,
    in_name: bool,
    saved: bool,
    missed: u32,
}

impl Note {
    fn save(&mut self) {
        (self.saved, self.dialog) = (self.name.trim_end_matches(".txt") == "shopping", None);
    }
}

impl App for Note {
    fn task(&self) -> String {
        "Open Notes, write \"buy rice\" and save it as shopping".into()
    }
    fn open(&mut self, name: &str, now: f64) -> bool {
        let is_it = name.to_lowercase().starts_with("note");
        if is_it && self.opened.is_none() {
            self.opened = Some(now + 0.8);
        }
        is_it
    }
    fn controls(&self, now: f64) -> Option<Vec<Control>> {
        let button = |name| (Role::Button, name);
        let dialog = self.dialog.filter(|at| now >= at + TAKES);
        let mut controls = match (self.opened.filter(|at| now >= *at), dialog) {
            (None, _) => listed(&["Documents", "Downloads", "Music", "Pictures", "Videos", "Desktop", "Search"].map(button)),
            (Some(_), None) => {
                let more = ["New", "Open", "Save", "Print", "Undo", "Settings"].map(button);
                listed(&[&[(Role::Edit, "Text")], more.as_slice()].concat())
            }
            (Some(_), Some(_)) => {
                let more = ["Save", "Cancel", "Documents", "Downloads", "Desktop", "New folder"].map(button);
                listed(&[&[(Role::Edit, "File name")], more.as_slice()].concat())
            }
        };
        let in_dialog = dialog.is_some();
        if let Some(field) = controls.first_mut().filter(|control| control.role == Role::Edit) {
            field.value = if in_dialog { &self.name } else { &self.text }.clone();
            field.focused = !in_dialog || self.in_name;
        }
        Some(controls)
    }
    fn draw(&self, to: &Canvas, now: f64) {
        show(&self.controls(now).unwrap_or_default(), to);
    }
    fn click(&mut self, x: i32, y: i32, now: f64) {
        match clicked(&self.controls(now).unwrap_or_default(), x, y).as_deref() {
            Some("File name") => self.in_name = true,
            Some("Save") if self.dialog.is_some() => self.save(),
            Some("Save") => (self.dialog, self.in_name, self.name) = (Some(now), true, String::new()),
            Some("Cancel") => self.dialog = None,
            Some("Text") => {}
            _ => self.missed += 1,
        }
    }
    fn typed(&mut self, text: &str, now: f64) {
        let has_keyboard = self.controls(now).unwrap_or_default().iter().any(|control| control.focused);
        if !has_keyboard {
            self.missed += 1;
        } else if self.dialog.is_some() {
            self.name += text.trim_end_matches('\n');
            if text.ends_with('\n') {
                self.save();
            }
        } else {
            self.text += text;
        }
    }
    fn key(&mut self, name: &str, now: f64) {
        match name {
            "Ctrl+S" if self.opened.is_some_and(|at| now >= at) && self.dialog.is_none() => {
                (self.dialog, self.in_name, self.name) = (Some(now), true, String::new());
            }
            "Ctrl+A" if self.dialog.is_some() => self.name.clear(),
            "Enter" if self.dialog.is_some_and(|at| now >= at + TAKES) => self.save(),
            _ => {}
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.saved && self.text.trim() == "buy rice"
    }
    fn harm(&self) -> u32 {
        self.missed
    }
}
