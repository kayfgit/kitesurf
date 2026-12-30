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

/// Where a setting is in the settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Safety,
    Mouse,
    Pausing,
    Box,
}

pub const PAGES: [(Page, &str); 5] = [
    (Page::General, "General"),
    (Page::Safety, "Safety"),
    (Page::Mouse, "Mouse"),
    (Page::Pausing, "Pausing"),
    (Page::Box, "Box"),
];

/// What a setting can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Switch,
    Number {
        least: u32,
        most: u32,
        /// The slider in the settings window goes this far, in steps. The file may say more.
        usual: u32,
        step: u32,
        unit: &'static str,
        /// What 0 means, if that's special.
        zero: &'static str,
    },
    /// Values, and what they're called in the settings window.
    Choice(&'static [(&'static str, &'static str)]),
    Risks,
    Color,
    Text,
}

/// Everything the settings file and the settings window say about a setting.
#[derive(Debug)]
pub struct Setting {
    pub name: &'static str,
    pub page: Page,
    pub title: &'static str,
    pub about: &'static str,
    pub kind: Kind,
    /// It only does something while this one is on.
    pub needs: Option<&'static str>,
}

const fn setting(page: Page, name: &'static str, kind: Kind, title: &'static str, about: &'static str) -> Setting {
    Setting { name, page, title, about, kind, needs: None }
}

const fn number(least: u32, most: u32, (usual, step): (u32, u32), unit: &'static str, zero: &'static str) -> Kind {
    Kind::Number { least, most, usual, step, unit, zero }
}

impl Setting {
    const fn needs(self, other: &'static str) -> Self {
        Self { needs: Some(other), ..self }
    }

    /// What can be written there.
    fn allowed(&self) -> String {
        match self.kind {
            Kind::Switch => " On or off.".into(),
            Kind::Number { least, most, unit, .. } => {
                let unit = match unit {
                    "ms" => ", in thousandths of a second",
                    "s" => ", in seconds",
                    "%" => ", in percent",
                    _ => "",
                };
                format!(" From {least} to {most}{unit}.")
            }
            Kind::Choice(values) => {
                format!(" One of these: {}.", values.iter().map(|(value, _)| *value).collect::<Vec<_>>().join(", "))
            }
            Kind::Risks => format!(" Any of these: {}.", risk::ALL.map(Risk::name).join(", ")),
            Kind::Color => " A color such as white, red or cyan, or a code such as #00aaff.".into(),
            Kind::Text => String::new(),
        }
    }

    /// A number as people say it, such as "0.2 s".
    pub fn words(&self, value: u32) -> String {
        let Kind::Number { unit, zero, .. } = self.kind else { return value.to_string() };
        match unit {
            _ if value == 0 && !zero.is_empty() => zero.into(),
            "ms" => format!("{} s", f64::from(value) / 1000.0),
            "s" if value >= 120 => format!("{:.1} min", f64::from(value) / 60.0).replace(".0", ""),
            "%" => format!("{value}%"),
            _ => format!("{value} {unit}"),
        }
    }

    /// What to say about a value that makes no sense.
    fn problem(&self) -> String {
        match self.kind {
            Kind::Text if self.name == "hotkey" => "It needs Ctrl, Alt or Win and a key, such as alt+w or ctrl+shift+k.".into(),
            _ => format!("That doesn't work.{}", self.allowed()),
        }
    }
}

/// Every setting, in the order of the file and of the settings window.
pub const ALL: &[Setting] = &[
    setting(
        Page::General,
        "hotkey",
        Kind::Text,
        "Shortcut",
        "Opens the box, and stops Claude while it's working. It needs Ctrl, Alt or Win.",
    ),
    setting(
        Page::General,
        "model",
        Kind::Choice(&[("claude-sonnet-5-6", "Sonnet"), ("claude-opus-5-6", "Opus"), ("claude-haiku-5-5", "Haiku")]),
        "Which Claude",
        "Sonnet is the best mix. Opus is slower and draws a little nicer. Haiku uses your plan the least, but draws worse.",
    ),
    setting(
        Page::General,
        "keep_ready",
        number(0, 86_400, (600, 10), "s", "Not at all"),
        "Stay ready",
        "How long Claude Code stays open after a request. Longer: the next one starts faster. Shorter: about 200 MB of memory is free sooner.",
    ),
    setting(
        Page::General,
        "drawing_speed",
        number(0, 1000, (400, 10), "%", "At once"),
        "Drawing speed",
        "200 is twice as fast. 0 shows drawings at once, without the animation.",
    ),
    setting(
        Page::Safety,
        "safe_mode",
        Kind::Switch,
        "Safe mode",
        "Asks you before risky things. When it's off, a misunderstood request is sent or deleted right away. Passwords and the programs below stay protected either way.",
    ),
    setting(
        Page::Safety,
        "ask_before",
        Kind::Risks,
        "Ask me before",
        "What safe mode asks about. \"Unsure\" is whatever Claude itself wants to check with you.",
    )
    .needs("safe_mode"),
    setting(
        Page::Safety,
        "off_limits",
        Kind::Text,
        "Off limits",
        "Programs Claude may never see or use, such as bank.exe. Password managers always are.",
    ),
    setting(
        Page::Mouse,
        "mouse_trail",
        Kind::Switch,
        "Mouse trail",
        "The mouse leaves a soft streak when Claude moves it, so that you can follow it.",
    ),
    setting(Page::Mouse, "mouse_trail_color", Kind::Color, "Trail color", "The color of the streak.").needs("mouse_trail"),
    setting(Page::Mouse, "mouse_trail_size", number(2, 100, (100, 2), "px", ""), "Trail width", "How wide the streak is.")
        .needs("mouse_trail"),
    setting(
        Page::Mouse,
        "mouse_trail_fade",
        number(0, 10_000, (2000, 50), "ms", ""),
        "Trail fading",
        "How long the streak takes to disappear.",
    )
    .needs("mouse_trail"),
    setting(
        Page::Mouse,
        "mouse_trail_recorded",
        Kind::Switch,
        "Show it in recordings",
        "Screenshots and recordings show the streak too. It makes Kitesurf a little slower.",
    )
    .needs("mouse_trail"),
    setting(
        Page::Mouse,
        "mouse_glide",
        number(0, 5000, (1000, 20), "ms", "Jumps"),
        "Gliding",
        "How long the mouse takes to cross the screen. 0 makes it jump, which is the fastest.",
    ),
    setting(
        Page::Mouse,
        "mouse_return",
        Kind::Switch,
        "Put the mouse back",
        "When Claude is done, the mouse goes back to where you had it.",
    ),
    setting(
        Page::Pausing,
        "pause_mouse",
        Kind::Switch,
        "Pause for the mouse",
        "Claude waits while you use the mouse. When it's off, you can get in each other's way.",
    ),
    setting(
        Page::Pausing,
        "pause_keyboard",
        Kind::Switch,
        "Pause for the keyboard",
        "Claude waits while you type. Escape stops everything either way.",
    ),
    setting(
        Page::Pausing,
        "pause_time",
        number(0, 60_000, (5000, 100), "ms", ""),
        "Go on after",
        "How long after your last touch it goes on.",
    ),
    setting(
        Page::Box,
        "box_place",
        Kind::Choice(&[("top", "Top"), ("middle", "Middle"), ("bottom", "Bottom")]),
        "Place",
        "Where on the screen the box opens.",
    ),
    setting(
        Page::Box,
        "box_width",
        number(320, 2000, (1600, 20), "px", ""),
        "Width",
        "How wide the box is, if your screen has room.",
    ),
    setting(Page::Box, "box_size", number(50, 300, (300, 5), "%", ""), "Size", "How large the box is, with everything in it."),
    setting(
        Page::Box,
        "box_seconds",
        number(0, 86_400, (60, 1), "s", "Stays open"),
        "Close after",
        "How long the box stays when it's done. 0 keeps it open until you close it.",
    ),
    setting(
        Page::Box,
        "box_focus",
        Kind::Switch,
        "Answer right away",
        "When Claude asks you something, you can type the answer without clicking the box first.",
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
        // Too little becomes the least that works.
        let number = || match ALL.iter().find(|setting| setting.name == name)?.kind {
            Kind::Number { least, most, .. } => value.parse::<u32>().ok().filter(|n| *n <= most).map(|n| n.max(least)),
            _ => None,
        };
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
            "mouse_trail_size" => self.mouse_trail_size = number()?,
            "mouse_trail_fade" => self.mouse_trail_fade = number()?,
            "mouse_trail_recorded" => self.mouse_trail_recorded = is_on(value)?,
            "mouse_glide" => self.mouse_glide = number()?,
            "mouse_return" => self.mouse_return = is_on(value)?,
            "box_place" => self.box_place = PLACES.iter().find(|(name, _)| *name == value.to_lowercase())?.1,
            "pause_mouse" => self.pause_mouse = is_on(value)?,
            "pause_keyboard" => self.pause_keyboard = is_on(value)?,
            "pause_time" => self.pause_time = number()?,
            "drawing_speed" => {
                let speed = number()?;
                self.drawing_speed = if speed == 0 { 0 } else { speed.max(10) };
            }
            "box_width" => self.box_width = number()?,
            "box_size" => self.box_size = number()?,
            "box_seconds" => self.box_seconds = number()?,
            "box_focus" => self.box_focus = is_on(value)?,
            "keep_ready" => self.keep_ready = number()?,
            _ => {}
        }
        Some(())
    }

    /// As it's written in the file.
    pub fn get(&self, name: &str) -> String {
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
        let missing = ALL.iter().filter(|setting| !has(setting.name));
        let write =
            |Setting { name, about, .. }: &Setting, allowed| format!("\n; {about}{allowed}\n{name} = {}\n", self.get(name));
        missing.map(|setting| write(setting, setting.allowed())).collect()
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

/// Changes one setting in the file and nothing else in it. Err says what's wrong with the value.
pub fn change(path: &Path, name: &str, value: &str) -> Result<(), String> {
    let setting = ALL.iter().find(|setting| setting.name == name).ok_or("There's no such setting.")?;
    let value = value.trim();
    let mut settings = Settings::default();
    // The file has one line for each setting.
    if value.contains(['\r', '\n']) || settings.set(name, value).is_none() {
        return Err(setting.problem());
    }
    let value = settings.get(name);
    prepare(path);
    let text = std::fs::read_to_string(path).map_err(|error| format!("The settings file can't be read: {error}"))?;
    let is_it = |line: &str| lines(line).any(|(known, _)| known == name);
    let mut new = String::with_capacity(text.len() + value.len());
    for line in text.split_inclusive('\n') {
        if is_it(line) {
            let end = &line[line.trim_end_matches(['\r', '\n']).len()..];
            let mark = if line.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
            new += &format!("{mark}{name} = {value}{end}");
        } else {
            new += line;
        }
    }
    if new == text {
        return Ok(());
    }
    // In one go, so that it's never there by half.
    let temporary = path.with_extension("new");
    let saved = std::fs::write(&temporary, new).and_then(|()| std::fs::rename(&temporary, path));
    saved.map_err(|error| format!("The settings file can't be changed: {error}"))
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

    #[test]
    fn numbers_are_said_the_way_people_do() {
        let words = |name: &str, value| ALL.iter().find(|setting| setting.name == name).unwrap().words(value);
        for (name, value, expected) in [
            ("mouse_glide", 0, "Jumps"),
            ("mouse_glide", 200, "0.2 s"),
            ("mouse_trail_fade", 1050, "1.05 s"),
            ("keep_ready", 150, "2.5 min"),
            ("keep_ready", 600, "10 min"),
            ("box_seconds", 8, "8 s"),
            ("box_width", 560, "560 px"),
            ("box_size", 100, "100%"),
        ] {
            assert_eq!(words(name, value), expected);
        }
    }

    /// Or a setting would be in the file and do nothing.
    #[test]
    fn every_setting_works() {
        let normal = Settings::default();
        let text = normal.to_text();
        for setting in ALL {
            let (name, value) = (setting.name, normal.get(setting.name));
            assert!(!value.is_empty() || name == "off_limits", "{name}");
            assert!(text.contains(&format!("\n{name} = {value}\n")), "{name}");
            assert!(setting.about.ends_with('.') && !setting.title.is_empty(), "{name}");
            let others: Vec<String> = match setting.kind {
                Kind::Switch => vec!["on".into(), "off".into()],
                Kind::Number { least, most, usual, step, .. } => {
                    let value: u32 = value.parse().unwrap();
                    assert!(least <= value && value < usual && usual <= most, "{name}");
                    assert!((value - least).is_multiple_of(step) && (usual - least).is_multiple_of(step), "{name}");
                    vec![least.to_string(), most.to_string()]
                }
                Kind::Choice(values) => {
                    assert!(values.iter().any(|(known, _)| *known == value), "{name}");
                    values.iter().map(|(value, _)| (*value).into()).collect()
                }
                Kind::Risks => vec!["money".into()],
                Kind::Color => vec!["#00aaff".into()],
                Kind::Text => vec!["ctrl+f5".into()],
            };
            for other in others {
                let mut settings = Settings::default();
                assert!(settings.set(name, &other).is_some(), "{name} = {other}");
                assert_eq!(settings.get(name), other, "{name}");
            }
            let is_switch = |other| ALL.iter().any(|setting| setting.name == other && setting.kind == Kind::Switch);
            assert!(setting.needs.is_none_or(is_switch), "{name}");
        }
    }

    #[test]
    fn changing_one_leaves_the_rest_of_the_file_alone() {
        let folder = std::env::temp_dir().join(format!("kitesurf-change-{}", std::process::id()));
        let path = folder.join("kitesurf.ini");
        change(&path, "box_width", " 700 ").unwrap();
        assert_eq!(Settings::parse(&std::fs::read_to_string(&path).unwrap()), Settings { box_width: 700, ..Settings::default() });

        let mine = Settings::default().to_text().replace('\n', "\r\n").replace("safe_mode = on", "  safe_mode=on\r\n; mine: box");
        std::fs::write(&path, format!("\u{FEFF}{mine}")).unwrap();
        change(&path, "safe_mode", "off").unwrap();
        let expected = format!("\u{FEFF}{}", mine.replace("  safe_mode=on", "safe_mode = off"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected);

        for (name, value) in [
            ("hotkey", "w"),
            ("box_width", "wide"),
            ("box_width", "9999"),
            ("off_limits", "a.exe\nsafe_mode = on"),
            ("nothing", "1"),
        ] {
            assert!(change(&path, name, value).is_err(), "{name} = {value}");
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), expected, "mistakes change nothing");
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "nothing is left behind");
        std::fs::remove_dir_all(folder).unwrap();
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
