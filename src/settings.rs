//! Everything that can be changed, kept in `%APPDATA%\Kitesurf\kitesurf.ini`.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::action::Chord;
use crate::ink::{self, Color};
use crate::risk::{self, Risk};
use crate::trail::Style;
#[cfg(windows)]
use crate::win::guard::Pause;

/// Where on the screen the box opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Top,
    Middle,
    Bottom,
}

const PLACES: [(&str, Place); 3] = [("top", Place::Top), ("middle", Place::Middle), ("bottom", Place::Bottom)];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Opens the box. While Claude is working, it stops everything.
    pub hotkey: String,
    pub model: String,
    pub safe_mode: bool,
    pub ask_before: Vec<Risk>,
    /// More programs Claude may never see or touch.
    pub off_limits: Vec<String>,
    pub mouse_trail: bool,
    pub mouse_trail_color: String,
    pub mouse_trail_size: u32,
    pub mouse_trail_fade: u32,
    pub mouse_trail_recorded: bool,
    pub mouse_glide: u32,
    pub mouse_return: bool,
    pub pause_mouse: bool,
    pub pause_keyboard: bool,
    pub pause_time: u32,
    pub drawing_speed: u32,
    pub box_place: Place,
    pub box_width: u32,
    pub box_size: u32,
    pub box_seconds: u32,
    pub box_focus: bool,
    pub keep_ready: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "alt+w".into(),
            model: "claude-sonnet-5-6".into(),
            safe_mode: true,
            ask_before: risk::ALL.to_vec(),
            off_limits: Vec::new(),
            mouse_trail: true,
            mouse_trail_color: "white".into(),
            mouse_trail_size: 16,
            mouse_trail_fade: 600,
            mouse_trail_recorded: false,
            mouse_glide: 200,
            mouse_return: true,
            pause_mouse: true,
            pause_keyboard: true,
            pause_time: 1000,
            drawing_speed: 100,
            box_place: Place::Bottom,
            box_width: 560,
            box_size: 100,
            box_seconds: 8,
            box_focus: true,
            keep_ready: 150,
        }
    }
}

const HEADER: &str = "; Kitesurf's settings. They count from the next request on, unless it says otherwise.\n";

/// Every setting with what it does, in the order of the file.
const ALL: &[(&str, &str)] = &[
    ("hotkey", "opens the box, and stops Claude while it's working. Needs Kitesurf closed and opened again"),
    (
        "model",
        "claude-sonnet-5-6, claude-opus-5-6 (slower, draws a little nicer) or claude-haiku-5-5 (uses your plan the least, draws worse)",
    ),
    (
        "safe_mode",
        "on: asks you before anything on the ask_before list. off: never asks, so a misunderstood request is sent or deleted right away. Passwords and off_limits stay protected either way",
    ),
    (
        "ask_before",
        "what safe mode asks about. Take out what you don't want to be asked about. unsure is whatever Claude itself wants to check with you",
    ),
    ("off_limits", "programs Claude may never see or use, such as bank.exe, notes.exe"),
    ("mouse_trail", "on or off: a soft streak behind the mouse when Claude moves it"),
    ("mouse_trail_color", "a color such as white, red or cyan, or a code such as #00aaff"),
    ("mouse_trail_size", "how wide the streak is, in pixels, from 2 to 100"),
    ("mouse_trail_fade", "how long the streak takes to disappear, in thousandths of a second"),
    ("mouse_trail_recorded", "on: screenshots and recordings show the streak too, which makes Kitesurf a little slower"),
    (
        "mouse_glide",
        "how long the mouse takes to cross the screen, in thousandths of a second. 0: it jumps, which is the fastest",
    ),
    ("mouse_return", "on or off: puts the mouse back where you had it when Claude is done"),
    (
        "pause_mouse",
        "on: Claude waits while you use the mouse, and looks at the screen again if you clicked. off: it goes on, so you can get in each other's way",
    ),
    ("pause_keyboard", "the same for the keyboard. Escape stops everything either way"),
    ("pause_time", "how long after your last touch it goes on, in thousandths of a second"),
    ("drawing_speed", "how fast it draws, in percent, from 10 to 1000. 200: twice as fast. 0: at once, without the animation"),
    ("box_place", "where the box opens: top, middle or bottom"),
    ("box_width", "how wide the box is, from 320 to 2000. It counts from the next time the box opens"),
    (
        "box_size",
        "how large the whole box is with its text, in percent, from 50 to 300. It counts from the next time the box opens",
    ),
    ("box_seconds", "how long the box stays after it's done, in seconds. 0: until you close it"),
    ("box_focus", "on or off: when Claude asks you something, you can type the answer without clicking the box first"),
    (
        "keep_ready",
        "how long Claude Code stays open after a request, in seconds. Longer: the next one starts faster. Shorter: about 200 MB of memory is free sooner",
    ),
];

fn on_off(value: bool) -> String {
    if value { "on" } else { "off" }.into()
}

/// None for anything unclear, which leaves the setting as it was.
fn is_on(value: &str) -> Option<bool> {
    match value.to_lowercase().as_str() {
        "on" | "yes" | "true" | "1" => Some(true),
        "off" | "no" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn list(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|item| !item.is_empty())
}

impl Settings {
    /// Lines that make no sense are skipped, so a typo never stops Kitesurf from starting.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for (name, value) in lines(text) {
            _ = settings.set(name, value);
        }
        settings
    }

    fn set(&mut self, name: &str, value: &str) -> Option<()> {
        let number = |most: u32| value.parse::<u32>().ok().filter(|number| *number <= most);
        match name {
            "hotkey" => {
                Chord::parse(value).filter(|chord| chord.ctrl || chord.alt || chord.win)?;
                self.hotkey = value.into();
            }
            // It ends up on a command line, so only what a model's name can have.
            "model" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._[]".contains(&b)) => {
                self.model = value.into();
            }
            "safe_mode" => self.safe_mode = is_on(value)?,
            // With a typo in it, it asks about everything.
            "ask_before" => {
                let known = list(value).map(|word| risk::ALL.into_iter().find(|risk| risk.name() == word.to_lowercase()));
                let known = known.collect::<Option<Vec<_>>>().filter(|known| !known.is_empty());
                self.ask_before = known.unwrap_or_else(|| risk::ALL.to_vec());
            }
            "off_limits" => self.off_limits = list(value).map(str::to_owned).collect(),
            "mouse_trail" => self.mouse_trail = is_on(value)?,
            "mouse_trail_color" => {
                ink::color(value)?;
                self.mouse_trail_color = value.into();
            }
            "mouse_trail_size" => self.mouse_trail_size = number(100)?.max(2),
            "mouse_trail_fade" => self.mouse_trail_fade = number(10_000)?,
            "mouse_trail_recorded" => self.mouse_trail_recorded = is_on(value)?,
            "mouse_glide" => self.mouse_glide = number(5_000)?,
            "mouse_return" => self.mouse_return = is_on(value)?,
            "box_place" => self.box_place = PLACES.iter().find(|(name, _)| *name == value.to_lowercase())?.1,
            "pause_mouse" => self.pause_mouse = is_on(value)?,
            "pause_keyboard" => self.pause_keyboard = is_on(value)?,
            "pause_time" => self.pause_time = number(60_000)?,
            "drawing_speed" => {
                let speed = number(1000)?;
                self.drawing_speed = if speed == 0 { 0 } else { speed.max(10) };
            }
            "box_width" => self.box_width = number(2000)?.max(320),
            "box_size" => self.box_size = number(300)?.max(50),
            "box_seconds" => self.box_seconds = number(86_400)?,
            "box_focus" => self.box_focus = is_on(value)?,
            "keep_ready" => self.keep_ready = number(86_400)?,
            _ => {}
        }
        Some(())
    }

    fn get(&self, name: &str) -> String {
        match name {
            "hotkey" => self.hotkey.clone(),
            "model" => self.model.clone(),
            "safe_mode" => on_off(self.safe_mode),
            "ask_before" => self.ask_before.iter().map(|risk| risk.name()).collect::<Vec<_>>().join(", "),
            "off_limits" => self.off_limits.join(", "),
            "mouse_trail" => on_off(self.mouse_trail),
            "mouse_trail_color" => self.mouse_trail_color.clone(),
            "mouse_trail_size" => self.mouse_trail_size.to_string(),
            "mouse_trail_fade" => self.mouse_trail_fade.to_string(),
            "mouse_trail_recorded" => on_off(self.mouse_trail_recorded),
            "mouse_glide" => self.mouse_glide.to_string(),
            "mouse_return" => on_off(self.mouse_return),
            "box_place" => PLACES.iter().find(|(_, place)| *place == self.box_place).map_or("", |(name, _)| name).into(),
            "pause_mouse" => on_off(self.pause_mouse),
            "pause_keyboard" => on_off(self.pause_keyboard),
            "pause_time" => self.pause_time.to_string(),
            "drawing_speed" => self.drawing_speed.to_string(),
            "box_width" => self.box_width.to_string(),
            "box_size" => self.box_size.to_string(),
            "box_seconds" => self.box_seconds.to_string(),
            "box_focus" => on_off(self.box_focus),
            "keep_ready" => self.keep_ready.to_string(),
            _ => String::new(),
        }
    }

    pub fn to_text(&self) -> String {
        HEADER.to_owned() + &self.missing_from("")
    }

    /// The settings a file doesn't have yet, ready to go at its end.
    fn missing_from(&self, text: &str) -> String {
        let has = |name: &str| lines(text).any(|(known, _)| known == name);
        let missing = ALL.iter().filter(|(name, _)| !has(name));
        missing.map(|(name, about)| format!("\n; {about}\n{name} = {}\n", self.get(name))).collect()
    }

    pub fn load() -> Self {
        let text = path().and_then(|path| std::fs::read_to_string(path).ok());
        text.map_or_else(Self::default, |text| Self::parse(&text))
    }

    /// What needs the user's yes.
    pub fn asks(&self) -> &[Risk] {
        if self.safe_mode { &self.ask_before } else { &[] }
    }

    /// The streak behind the mouse, unless it's turned off.
    pub fn trail(&self) -> Option<Style> {
        self.mouse_trail.then(|| Style {
            color: ink::color(&self.mouse_trail_color).unwrap_or(WHITE),
            size: self.mouse_trail_size as f32,
            fade: Duration::from_millis(self.mouse_trail_fade.into()),
            recorded: self.mouse_trail_recorded,
        })
    }

    /// What Claude waits for when the user is using the PC too.
    #[cfg(windows)]
    pub fn pause(&self) -> Pause {
        let quiet = Duration::from_millis(self.pause_time.into());
        Pause { mouse: self.pause_mouse, keyboard: self.pause_keyboard, quiet }
    }
}

const WHITE: Color = [1.0; 4];

fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = text.trim_start_matches('\u{FEFF}').lines().filter(|line| !line.trim_start().starts_with(';'));
    lines.filter_map(|line| line.split_once('=')).map(|(name, value)| (name.trim(), value.trim()))
}

pub fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Kitesurf").join("kitesurf.ini"))
}

/// Writes the file the first time, and after an update adds the settings that are new. What's in it already
/// stays the way it is.
pub fn prepare(path: &Path) {
    let text = std::fs::read_to_string(path);
    // There, but unreadable: not ours to change.
    if text.as_ref().is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound) {
        return;
    }
    let new = match &text {
        Ok(text) => Settings::default().missing_from(text),
        Err(_) => Settings::default().to_text(),
    };
    if new.is_empty() {
        return;
    }
    if let Some(folder) = path.parent() {
        _ = std::fs::create_dir_all(folder);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let gap = if text.is_ok_and(|text| !text.is_empty() && !text.ends_with('\n')) { "\n" } else { "" };
        _ = file.write_all(format!("{gap}{new}").as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let settings = Settings {
            hotkey: "win+shift+k".into(),
            model: "claude-haiku-5-5".into(),
            safe_mode: false,
            ask_before: vec![Risk::Deleting, Risk::Money],
            off_limits: vec!["bank.exe".into(), "notes.exe".into()],
            mouse_trail: false,
            mouse_trail_color: "#00aaff".into(),
            mouse_trail_size: 30,
            mouse_trail_fade: 250,
            mouse_trail_recorded: true,
            mouse_glide: 0,
            mouse_return: false,
            pause_mouse: false,
            pause_keyboard: false,
            pause_time: 0,
            drawing_speed: 250,
            box_place: Place::Top,
            box_width: 800,
            box_size: 150,
            box_seconds: 0,
            box_focus: false,
            keep_ready: 20,
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
        assert_eq!(Settings::parse(&Settings::default().to_text()), Settings::default());
    }

    /// Or a setting would be in the file and do nothing.
    #[test]
    fn every_setting_has_a_value_and_an_explanation() {
        let text = Settings::default().to_text();
        for (name, about) in ALL {
            assert!(!about.is_empty(), "{name}");
            let value = Settings::default().get(name);
            assert!(!value.is_empty() || *name == "off_limits", "{name}");
            assert!(text.contains(&format!("\n{name} = {value}\n")), "{name}");
        }
    }

    #[test]
    fn bad_values_fall_back() {
        let text = "\u{FEFF}hotkey = w\nmodel = x --dangerously\nnonsense\noff_limits = , ,\nother = 1\nsafe_mode = maybe
            ask_before = sending, deletin\nmouse_trail_color = blurple-ish\nmouse_trail_size = big\nmouse_glide = -5
            box_place = left\nbox_width = wide\nbox_size = 301\nbox_seconds = 99999999999\npause_mouse = sometimes
            pause_time = 60001\ndrawing_speed = fast\n; mouse_trail = off";
        assert_eq!(Settings::parse(text), Settings::default());
        assert_eq!(Settings::parse("ask_before =").ask_before, risk::ALL, "that's what safe_mode is for");
    }

    #[test]
    fn too_little_becomes_the_least_that_works() {
        let settings = Settings::parse("drawing_speed = 1\nbox_width = 5\nbox_size = 0");
        assert_eq!((settings.drawing_speed, settings.box_width, settings.box_size), (10, 320, 50));
        assert_eq!(Settings::parse("drawing_speed = 0").drawing_speed, 0, "without the animation");
    }

    #[test]
    fn without_safe_mode_nothing_asks() {
        assert_eq!(Settings::parse("ask_before = Money, deleting").asks(), [Risk::Money, Risk::Deleting]);
        assert!(Settings::parse("safe_mode = off").asks().is_empty());
        assert_eq!(Settings::default().asks(), risk::ALL);
    }

    #[test]
    fn an_update_adds_new_settings_and_changes_nothing_else() {
        let folder = std::env::temp_dir().join(format!("kitesurf-settings-{}", std::process::id()));
        let path = folder.join("kitesurf.ini");
        prepare(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), Settings::default().to_text());

        let old = "; my own notes\nhotkey = ctrl+alt+k\nmodel = claude-haiku-5-5\noff_limits = bank.exe";
        std::fs::write(&path, old).unwrap();
        prepare(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(&format!("{old}\n")), "{text}");
        assert_eq!(text.matches("\nmodel =").count(), 1);
        let settings = Settings::parse(&text);
        assert_eq!((settings.hotkey.as_str(), settings.off_limits.len()), ("ctrl+alt+k", 1));
        assert!(text.contains("\nmouse_trail = on\n"));
        prepare(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text, "once is enough");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
