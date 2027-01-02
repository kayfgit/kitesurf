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

/// Where on the screen the box is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Top,
    Middle,
    Bottom,
    /// Where the user put it: the middle of its lower edge in the lower half of the screen, and of its upper
    /// edge in the upper half. That edge stays where it is when the box grows.
    At(i32, i32),
}

/// What the box says while Claude is working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steps {
    /// What Claude says it's doing and why.
    Reasons,
    /// Only what's happening, in a few calm words.
    Simple,
    /// Everything, as it happens.
    Every,
}

const PLACES: [(&str, Place); 3] = [("top", Place::Top), ("middle", Place::Middle), ("bottom", Place::Bottom)];
const STEPS: [(&str, Steps); 3] = [("reasons", Steps::Reasons), ("simple", Steps::Simple), ("every", Steps::Every)];
/// Goes with the other colors.
const AUTO: &str = "auto";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Opens the box. While Claude is working, it stops everything.
    pub hotkey: String,
    pub model: String,
    /// In the box, the settings and the history, in percent.
    pub text_size: u32,
    pub safe_mode: bool,
    pub ask_before: Vec<Risk>,
    /// More programs Claude may never see or touch.
    pub off_limits: Vec<String>,
    /// Works with a cursor of its own where that's possible.
    pub own_mouse: bool,
    /// That cursor stays on the screen until the box is closed with the shortcut.
    pub cursor_stays: bool,
    /// What Claude opens goes to a monitor the user isn't on.
    pub other_monitor: bool,
    pub mouse_trail: bool,
    pub cursor_color: String,
    pub cursor_ball: u32,
    pub cursor_tail: u32,
    pub mouse_trail_recorded: bool,
    pub mouse_glide: u32,
    pub mouse_return: bool,
    /// The most seconds Claude may hold a key or a button for.
    pub hold_longest: u32,
    pub pause_mouse: bool,
    pub pause_keyboard: bool,
    pub pause_time: u32,
    /// How many small pictures Claude gets of what happened while it wasn't looking.
    pub film_pictures: u32,
    /// How many seconds it waits for something Claude names before it's there. Without them, Claude can't.
    pub plan_ahead: u32,
    /// Answers of Claude in one request.
    pub most_looks: u32,
    /// After so many seconds, a wait ends if what was done before it changed nothing.
    pub wait_still: u32,
    pub drawing_speed: u32,
    /// The user can move, turn and resize drawings, instead of clicking through them.
    pub drawing_touch: bool,
    /// Claude does more than the least it takes, such as looking things up and comparing.
    pub go_further: bool,
    /// Claude may look at a whole monitor, with everything on it.
    pub see_screen: bool,
    /// Claude can run commands out of sight, each with the user's yes.
    pub run_commands: bool,
    /// How many seconds one may take.
    pub command_time: u32,
    pub box_place: Place,
    pub box_drag: bool,
    pub box_width: u32,
    pub box_height: u32,
    pub box_size: u32,
    pub box_seconds: u32,
    /// For how long a closed box still knows what it said last.
    pub box_keeps: u32,
    pub box_focus: bool,
    pub box_steps: Steps,
    pub box_color: String,
    pub box_text: String,
    pub box_opacity: u32,
    pub box_corners: u32,
    pub box_border: u32,
    pub box_border_color: String,
    pub box_icon: bool,
    pub box_motion: bool,
    pub keep_ready: u32,
    pub memory: bool,
    /// How many of them, and for how long.
    pub memory_requests: u32,
    pub memory_hours: u32,
    /// Claude writes down how apps work, at most so many things about each.
    pub notes: bool,
    pub notes_most: u32,
    pub logs: bool,
    pub logs_pictures: bool,
    /// In megabytes.
    pub logs_size: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "alt+w".into(),
            model: "claude-sonnet-5-6".into(),
            text_size: 100,
            safe_mode: true,
            ask_before: risk::USUAL.to_vec(),
            off_limits: Vec::new(),
            own_mouse: false,
            cursor_stays: true,
            other_monitor: false,
            mouse_trail: true,
            cursor_color: "black".into(),
            cursor_ball: 14,
            cursor_tail: 100,
            mouse_trail_recorded: false,
            mouse_glide: 200,
            mouse_return: true,
            hold_longest: 10,
            pause_mouse: true,
            pause_keyboard: true,
            pause_time: 1000,
            film_pictures: 6,
            plan_ahead: 5,
            most_looks: 150,
            wait_still: 3,
            drawing_speed: 100,
            drawing_touch: true,
            go_further: true,
            see_screen: true,
            run_commands: true,
            command_time: 120,
            box_place: Place::Bottom,
            box_drag: true,
            box_width: 560,
            box_height: 0,
            box_size: 100,
            box_seconds: 8,
            box_keeps: 1800,
            box_focus: true,
            box_steps: Steps::Reasons,
            box_color: "black".into(),
            box_text: AUTO.into(),
            box_opacity: 100,
            box_corners: 20,
            box_border: 1,
            box_border_color: AUTO.into(),
            box_icon: true,
            box_motion: true,
            keep_ready: 150,
            memory: true,
            memory_requests: 5,
            memory_hours: 24,
            notes: true,
            notes_most: 12,
            logs: true,
            logs_pictures: true,
            logs_size: 100,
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
    Look,
    Memory,
    Logs,
}

pub const PAGES: [(Page, &str); 8] = [
    (Page::General, "General"),
    (Page::Safety, "Safety"),
    (Page::Mouse, "Mouse"),
    (Page::Pausing, "Pausing"),
    (Page::Box, "Box"),
    (Page::Look, "Look"),
    (Page::Memory, "Memory"),
    (Page::Logs, "Logs"),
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
    /// A color, or "auto" for one that goes with the others.
    AutoColor,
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
                    "h" => ", in hours",
                    "%" => ", in percent",
                    _ => "",
                };
                format!(" From {least} to {most}{unit}.")
            }
            Kind::Choice(values) => {
                let point = if self.name == "box_place" {
                    " Or a point such as 960,1000: the middle of its lower edge, or of its upper edge in the upper half of the screen."
                } else {
                    ""
                };
                format!(" One of these: {}.{point}", values.iter().map(|(value, _)| *value).collect::<Vec<_>>().join(", "))
            }
            Kind::Risks => format!(" Any of these: {}.", risk::ALL.map(Risk::name).join(", ")),
            Kind::Color => " A color such as white, red or cyan, or a code such as #00aaff.".into(),
            Kind::AutoColor => " A color such as white or #00aaff, or auto.".into(),
            Kind::Text => String::new(),
        }
    }

    /// The same for Claude, in as few words as possible.
    fn briefly(&self) -> String {
        let name = self.name;
        match self.kind {
            Kind::Switch => format!("{name} on/off"),
            Kind::Number { least, most, unit, .. } => format!("{name} {least}-{most} {unit}"),
            Kind::Choice(values) => format!("{name} {}", values.iter().map(|(value, _)| *value).collect::<Vec<_>>().join("/")),
            Kind::Risks => format!("{name} any of {}", risk::ALL.map(Risk::name).join(" ")),
            Kind::Color => format!("{name} COLOR"),
            Kind::AutoColor => format!("{name} COLOR/auto"),
            Kind::Text if name == "hotkey" => format!("{name} such as alt+w"),
            Kind::Text => format!("{name} programs such as bank.exe"),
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
        "film_pictures",
        number(0, 9, (9, 1), "", "Off"),
        "Keep watching",
        "Kitesurf watches the window all the time, and shows Claude this many small pictures of what happened in between. More: it sees more of a game or a video, and each step uses a little more of your plan.",
    ),
    setting(
        Page::General,
        "go_further",
        Kind::Switch,
        "Go further",
        "For larger requests, Claude looks things up, puts windows side by side and compares its work before it's done. That takes longer and uses more of your plan. When it's off, it does only what you asked for, in as few steps as it can.",
    ),
    setting(
        Page::General,
        "plan_ahead",
        number(0, 30, (15, 1), "s", "Off"),
        "Plan ahead",
        "Claude can name a button before it's there, and Kitesurf presses it as soon as it comes up. That saves asking Claude again after each window. This is how long it waits for one. When it's off, Claude looks at each window first.",
    ),
    setting(
        Page::General,
        "most_looks",
        number(10, 500, (150, 10), "", ""),
        "Longest request",
        "How many times Claude may look and go on before Kitesurf stops a request. More lets it finish larger ones, and one that goes wrong uses more of your plan.",
    ),
    setting(
        Page::General,
        "wait_still",
        number(0, 60, (15, 1), "s", "Off"),
        "Cut waits short",
        "When Claude waits for something and its last click changed nothing at all on the screen, it looks again after this long. When it's off, it always waits as long as it planned to.",
    ),
    setting(
        Page::General,
        "drawing_speed",
        number(0, 1000, (400, 10), "%", "At once"),
        "Drawing speed",
        "200 is twice as fast. 0 shows drawings at once, without the animation.",
    ),
    setting(
        Page::General,
        "drawing_touch",
        Kind::Switch,
        "Change drawings by hand",
        "Drag a drawing to move it, pull at its frame to resize or turn it, and right-click it for more. When it's off, clicks go through to what's below.",
    ),
    setting(
        Page::General,
        "text_size",
        number(80, 140, (140, 5), "%", ""),
        "Text size",
        "How large the words are in the box, here, and in the history.",
    ),
    setting(
        Page::Safety,
        "safe_mode",
        Kind::Switch,
        "Safe mode",
        "Asks you before risky things. When it's off, a misunderstood request is paid or deleted right away. Passwords and the programs below stay protected either way.",
    ),
    setting(
        Page::Safety,
        "ask_before",
        Kind::Risks,
        "Ask me before",
        "What safe mode asks about. \"Unsure\" is whatever Claude itself wants to check with you. Without it, Claude still talks to you when it isn't clear what you want.",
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
        Page::Safety,
        "see_screen",
        Kind::Switch,
        "See the whole screen",
        "Claude can look at everything on a monitor when it needs to, such as to compare two windows. What's off limits is black. When it's off, it only sees the window it works in.",
    ),
    setting(
        Page::Safety,
        "run_commands",
        Kind::Switch,
        "Run commands",
        "Claude can run a command and read what it says, such as to find a file or rename many at once. You always see the command first and say yes or no, also without safe mode.",
    ),
    setting(
        Page::Safety,
        "command_time",
        number(10, 1800, (120, 10), "s", ""),
        "Longest command",
        "A command that takes longer than this is ended.",
    )
    .needs("run_commands"),
    setting(
        Page::Mouse,
        "own_mouse",
        Kind::Switch,
        "Its own cursor (experimental)",
        "Claude clicks and types with a cursor of its own while you use yours. Games, drags and some apps still need your mouse.",
    ),
    setting(
        Page::Mouse,
        "cursor_stays",
        Kind::Switch,
        "Keep it on the screen",
        "Its own cursor stays where it was when Claude is done. Closing the box with your shortcut hides it, and opening the box brings it back.",
    )
    .needs("own_mouse"),
    setting(
        Page::Mouse,
        "other_monitor",
        Kind::Switch,
        "Open apps on the other monitor",
        "If you have more than one, what Claude opens goes to one you're not using.",
    ),
    setting(
        Page::Mouse,
        "mouse_trail",
        Kind::Switch,
        "Flying ball",
        "On its way, the cursor turns into a small ball with a short tail, so that you can follow it.",
    ),
    setting(Page::Mouse, "cursor_ball", number(6, 60, (40, 1), "px", ""), "Ball size", "How wide the ball is.")
        .needs("mouse_trail"),
    setting(
        Page::Mouse,
        "cursor_tail",
        number(0, 500, (300, 10), "px", "None"),
        "Tail length",
        "How long the tail behind it gets. It's longer the faster the ball is.",
    )
    .needs("mouse_trail"),
    setting(
        Page::Mouse,
        "cursor_color",
        Kind::Color,
        "Cursor color",
        "The ball, its tail, and Kitesurf's own cursor. They have an edge that stands out from it.",
    ),
    setting(
        Page::Mouse,
        "mouse_trail_recorded",
        Kind::Switch,
        "Show it in recordings",
        "Screenshots and recordings show the ball and Kitesurf's own cursor too.",
    ),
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
        Page::Mouse,
        "hold_longest",
        number(0, 60, (30, 1), "s", "Never"),
        "Hold keys for up to",
        "Claude can hold a key or a mouse button, such as to walk in a game. This is the longest it may do that at a time.",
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
        "Where on the screen the box opens. You can also drag it somewhere, and it stays there.",
    ),
    setting(
        Page::Box,
        "box_drag",
        Kind::Switch,
        "Move it with the mouse",
        "Drag the box by its icon, or by anything on it that isn't a button.",
    ),
    setting(
        Page::Box,
        "box_seconds",
        number(0, 86_400, (60, 1), "s", "Stays open"),
        "Close after",
        "How long the box stays when it's done. 0 keeps it open until you close it.",
    ),
    setting(
        Page::Box,
        "box_keeps",
        number(0, 86_400, (7200, 60), "s", "Off"),
        "Keep the last message",
        "When you open the box again, it still shows what it said last, for this long after you closed it.",
    ),
    setting(
        Page::Box,
        "box_focus",
        Kind::Switch,
        "Answer right away",
        "When Claude asks you something, you can type the answer without clicking the box first.",
    ),
    setting(
        Page::Box,
        "box_steps",
        Kind::Choice(&[("reasons", "What and why"), ("simple", "Simple"), ("every", "Every step")]),
        "While it works",
        "In longer tasks Claude says what it's doing and why. Simple only says what's happening. Every step shows all of it, as fast as it happens.",
    ),
    setting(
        Page::Look,
        "box_width",
        number(320, 2000, (1600, 20), "px", ""),
        "Width",
        "How wide the box is, if your screen has room.",
    ),
    setting(
        Page::Look,
        "box_height",
        number(0, 1000, (400, 10), "px", "Fits the text"),
        "Height",
        "The least the box takes. It still grows when there's more to say.",
    ),
    setting(Page::Look, "box_size", number(50, 300, (300, 5), "%", ""), "Size", "How large the box is, with everything in it."),
    setting(Page::Look, "box_color", Kind::Color, "Box color", "The background of the box."),
    setting(
        Page::Look,
        "box_text",
        Kind::AutoColor,
        "Text color",
        "The words, the icon and the buttons. With auto they're white on a dark box and black on a light one.",
    ),
    setting(
        Page::Look,
        "box_opacity",
        number(10, 100, (100, 5), "%", ""),
        "Opacity",
        "Less than 100 lets what's behind the box shine through.",
    ),
    setting(
        Page::Look,
        "box_corners",
        number(0, 100, (40, 1), "px", "Square"),
        "Round corners",
        "How round the corners of the box are.",
    ),
    setting(Page::Look, "box_border", number(0, 20, (8, 1), "px", "None"), "Border", "How thick the line around the box is."),
    setting(Page::Look, "box_border_color", Kind::AutoColor, "Border color", "With auto it's a faint line."),
    setting(Page::Look, "box_icon", Kind::Switch, "Icon", "Shows the kite in the box."),
    setting(
        Page::Look,
        "box_motion",
        Kind::Switch,
        "Moving icon",
        "The kite fades in and out while Claude is working. It costs next to nothing.",
    )
    .needs("box_icon"),
    setting(
        Page::Memory,
        "memory",
        Kind::Switch,
        "Remember requests",
        "Claude still knows your last requests after a break, or after Kitesurf was closed, so that \"put it back\" works. They stay in a small file on this PC. Turning this off deletes it, and so does telling Claude to forget them. Logs are kept separately.",
    ),
    setting(Page::Memory, "memory_requests", number(1, 50, (20, 1), "", ""), "How many", "The last ones it remembers.")
        .needs("memory"),
    setting(
        Page::Memory,
        "memory_hours",
        number(1, 8760, (72, 1), "h", ""),
        "For how long",
        "Older requests are forgotten. Longer: \"it\" could mean something you no longer think of.",
    )
    .needs("memory"),
    setting(
        Page::Memory,
        "notes",
        Kind::Switch,
        "Learn how apps work",
        "Claude writes down what it found out about an app or game, such as its controls, and gets that the next time you're in it. Type /notes into the box to read or change it. When this is off, the notes stay, but Claude doesn't get them.",
    ),
    setting(
        Page::Memory,
        "notes_most",
        number(1, 50, (30, 1), "", ""),
        "Notes for each app",
        "More: it knows more about each app, and each request there uses a little more of your plan.",
    )
    .needs("notes"),
    setting(
        Page::Logs,
        "logs",
        Kind::Switch,
        "Keep logs",
        "Writes down all of what happens during a request, also what you typed and what was on the screen. It stays on this PC. Type /history in the box to read it.",
    ),
    setting(Page::Logs, "logs_pictures", Kind::Switch, "Pictures in logs", "Keeps the pictures of your windows that Claude got.")
        .needs("logs"),
    setting(
        Page::Logs,
        "logs_size",
        number(1, 100_000, (1000, 1), "MB", ""),
        "Space for logs",
        "The oldest requests are deleted when their logs need more than this.",
    )
    .needs("logs"),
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
        let auto_or_color = || (value == AUTO || ink::color(value).is_some()).then(|| value.to_owned());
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
            "text_size" => self.text_size = number()?,
            "safe_mode" => self.safe_mode = is_on(value)?,
            // With a typo in it, it asks about everything.
            "ask_before" => {
                let known = list(value).map(|word| risk::ALL.into_iter().find(|risk| risk.name() == word.to_lowercase()));
                let known = known.collect::<Option<Vec<_>>>().filter(|known| !known.is_empty());
                self.ask_before = known.unwrap_or_else(|| risk::ALL.to_vec());
            }
            "off_limits" => self.off_limits = list(value).map(str::to_owned).collect(),
            "own_mouse" => self.own_mouse = is_on(value)?,
            "cursor_stays" => self.cursor_stays = is_on(value)?,
            "other_monitor" => self.other_monitor = is_on(value)?,
            "mouse_trail" => self.mouse_trail = is_on(value)?,
            "cursor_color" => {
                ink::color(value)?;
                self.cursor_color = value.into();
            }
            "cursor_ball" => self.cursor_ball = number()?,
            "cursor_tail" => self.cursor_tail = number()?,
            "mouse_trail_recorded" => self.mouse_trail_recorded = is_on(value)?,
            "mouse_glide" => self.mouse_glide = number()?,
            "mouse_return" => self.mouse_return = is_on(value)?,
            "hold_longest" => self.hold_longest = number()?,
            "film_pictures" => self.film_pictures = number()?,
            "plan_ahead" => self.plan_ahead = number()?,
            "most_looks" => self.most_looks = number()?,
            "wait_still" => self.wait_still = number()?,
            "box_place" => {
                let known = PLACES.iter().find(|(name, _)| *name == value.to_lowercase()).map(|(_, place)| *place);
                self.box_place = known.or_else(|| point(value).map(|(x, y)| Place::At(x, y)))?;
            }
            "box_drag" => self.box_drag = is_on(value)?,
            "pause_mouse" => self.pause_mouse = is_on(value)?,
            "pause_keyboard" => self.pause_keyboard = is_on(value)?,
            "pause_time" => self.pause_time = number()?,
            "drawing_speed" => {
                let speed = number()?;
                self.drawing_speed = if speed == 0 { 0 } else { speed.max(10) };
            }
            "drawing_touch" => self.drawing_touch = is_on(value)?,
            "go_further" => self.go_further = is_on(value)?,
            "see_screen" => self.see_screen = is_on(value)?,
            "run_commands" => self.run_commands = is_on(value)?,
            "command_time" => self.command_time = number()?,
            "box_width" => self.box_width = number()?,
            "box_height" => self.box_height = number()?,
            "box_size" => self.box_size = number()?,
            "box_seconds" => self.box_seconds = number()?,
            "box_keeps" => self.box_keeps = number()?,
            "box_focus" => self.box_focus = is_on(value)?,
            "box_steps" => self.box_steps = STEPS.iter().find(|(name, _)| *name == value.to_lowercase())?.1,
            "box_color" => {
                ink::color(value)?;
                self.box_color = value.into();
            }
            "box_text" => self.box_text = auto_or_color()?,
            "box_opacity" => self.box_opacity = number()?,
            "box_corners" => self.box_corners = number()?,
            "box_border" => self.box_border = number()?,
            "box_border_color" => self.box_border_color = auto_or_color()?,
            "box_icon" => self.box_icon = is_on(value)?,
            "box_motion" => self.box_motion = is_on(value)?,
            "keep_ready" => self.keep_ready = number()?,
            "memory" => self.memory = is_on(value)?,
            "memory_requests" => self.memory_requests = number()?,
            "memory_hours" => self.memory_hours = number()?,
            "notes" => self.notes = is_on(value)?,
            "notes_most" => self.notes_most = number()?,
            "logs" => self.logs = is_on(value)?,
            "logs_pictures" => self.logs_pictures = is_on(value)?,
            "logs_size" => self.logs_size = number()?,
            _ => {}
        }
        Some(())
    }

    /// As it's written in the file.
    pub fn get(&self, name: &str) -> String {
        match name {
            "hotkey" => self.hotkey.clone(),
            "model" => self.model.clone(),
            "text_size" => self.text_size.to_string(),
            "safe_mode" => on_off(self.safe_mode),
            "ask_before" => self.ask_before.iter().map(|risk| risk.name()).collect::<Vec<_>>().join(", "),
            "off_limits" => self.off_limits.join(", "),
            "own_mouse" => on_off(self.own_mouse),
            "cursor_stays" => on_off(self.cursor_stays),
            "other_monitor" => on_off(self.other_monitor),
            "mouse_trail" => on_off(self.mouse_trail),
            "cursor_color" => self.cursor_color.clone(),
            "cursor_ball" => self.cursor_ball.to_string(),
            "cursor_tail" => self.cursor_tail.to_string(),
            "mouse_trail_recorded" => on_off(self.mouse_trail_recorded),
            "mouse_glide" => self.mouse_glide.to_string(),
            "mouse_return" => on_off(self.mouse_return),
            "hold_longest" => self.hold_longest.to_string(),
            "film_pictures" => self.film_pictures.to_string(),
            "plan_ahead" => self.plan_ahead.to_string(),
            "most_looks" => self.most_looks.to_string(),
            "wait_still" => self.wait_still.to_string(),
            "box_place" => match self.box_place {
                Place::At(x, y) => format!("{x},{y}"),
                place => PLACES.iter().find(|(_, known)| *known == place).map_or("", |(name, _)| name).into(),
            },
            "box_drag" => on_off(self.box_drag),
            "pause_mouse" => on_off(self.pause_mouse),
            "pause_keyboard" => on_off(self.pause_keyboard),
            "pause_time" => self.pause_time.to_string(),
            "drawing_speed" => self.drawing_speed.to_string(),
            "drawing_touch" => on_off(self.drawing_touch),
            "go_further" => on_off(self.go_further),
            "see_screen" => on_off(self.see_screen),
            "run_commands" => on_off(self.run_commands),
            "command_time" => self.command_time.to_string(),
            "box_width" => self.box_width.to_string(),
            "box_height" => self.box_height.to_string(),
            "box_size" => self.box_size.to_string(),
            "box_seconds" => self.box_seconds.to_string(),
            "box_keeps" => self.box_keeps.to_string(),
            "box_focus" => on_off(self.box_focus),
            "box_steps" => STEPS.iter().find(|(_, steps)| *steps == self.box_steps).map_or("", |(name, _)| name).into(),
            "box_color" => self.box_color.clone(),
            "box_text" => self.box_text.clone(),
            "box_opacity" => self.box_opacity.to_string(),
            "box_corners" => self.box_corners.to_string(),
            "box_border" => self.box_border.to_string(),
            "box_border_color" => self.box_border_color.clone(),
            "box_icon" => on_off(self.box_icon),
            "box_motion" => on_off(self.box_motion),
            "keep_ready" => self.keep_ready.to_string(),
            "memory" => on_off(self.memory),
            "memory_requests" => self.memory_requests.to_string(),
            "memory_hours" => self.memory_hours.to_string(),
            "notes" => on_off(self.notes),
            "notes_most" => self.notes_most.to_string(),
            "logs" => on_off(self.logs),
            "logs_pictures" => on_off(self.logs_pictures),
            "logs_size" => self.logs_size.to_string(),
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

    /// Whether a cursor of its own is there between two requests.
    pub fn keeps_cursor(&self) -> bool {
        self.own_mouse && self.cursor_stays
    }

    /// What needs the user's yes.
    pub fn asks(&self) -> &[Risk] {
        if self.safe_mode { &self.ask_before } else { &[] }
    }

    /// The same with one of them changed. None if the value makes no sense.
    pub fn with(&self, name: &str, value: &str) -> Option<Self> {
        let mut new = self.clone();
        new.set(name, value).map(|()| new)
    }

    /// Whether these protect the user less than the ones before. Claude may never decide that by itself: what
    /// it reads on the screen could talk it into it.
    pub fn protects_less_than(&self, before: &Self) -> bool {
        let asks_less = before.asks().iter().any(|risk| !self.asks().contains(risk));
        let list = |settings: &Self| settings.off_limits.iter().map(|program| program.to_lowercase()).collect::<Vec<_>>();
        let (now, then) = (list(self), list(before));
        let forgets = then.iter().any(|program| !now.contains(program));
        let waits_less = (before.pause_mouse && !self.pause_mouse)
            || (before.pause_keyboard && !self.pause_keyboard)
            || self.pause_time < before.pause_time;
        let sees_more = self.see_screen && !before.see_screen;
        asks_less || forgets || waits_less || sees_more || (self.run_commands && !before.run_commands)
    }

    /// What a setting would be after `set NAME VALUE` from Claude, as it's written in the file. Besides what the
    /// file takes, a number can be more or less than now, as in `+20`, and `normal` is what it was at first. Err
    /// holds what to tell Claude.
    pub fn resolve(&self, name: &str, value: &str) -> Result<String, String> {
        let setting = ALL.iter().find(|setting| setting.name == name).ok_or_else(|| {
            format!(
                "there's no such setting. These are: {}",
                ALL.iter().map(|setting| setting.name).collect::<Vec<_>>().join(", ")
            )
        })?;
        let mut value = value.trim().trim_matches('"').to_owned();
        if matches!(value.to_lowercase().as_str(), "normal" | "default" | "reset") {
            return Ok(Self::default().get(name));
        }
        match setting.kind {
            Kind::Number { least, most, unit, .. } => {
                let bare = value.trim_end_matches(unit).trim();
                let now: i64 = self.get(name).parse().unwrap_or(0);
                let by = bare.starts_with(['+', '-']).then(|| bare.parse::<i64>().ok()).flatten();
                value = by.map_or(bare.into(), |by| now.saturating_add(by).clamp(least.into(), most.into()).to_string());
            }
            // Any other model could be one that doesn't exist, and then nothing would work anymore.
            Kind::Choice(values) if name != "box_place" => {
                let is_it = |(known, label): &&(&str, &str)| [known, label].iter().any(|word| word.eq_ignore_ascii_case(&value));
                value = values.iter().find(is_it).ok_or_else(|| setting.problem())?.0.into();
            }
            Kind::Color | Kind::AutoColor | Kind::Risks => value = value.to_lowercase(),
            _ => {}
        }
        // One that isn't understood would become everything, which is right for the file but not here.
        let unknown_risk =
            setting.kind == Kind::Risks && list(&value).any(|word| risk::ALL.iter().all(|risk| risk.name() != word));
        let new = if unknown_risk || value.contains(['\r', '\n']) { None } else { self.with(name, &value) };
        new.map(|new| new.get(name)).ok_or_else(|| setting.problem())
    }

    /// For Claude: what each setting is now, and what it does.
    pub fn describe(&self) -> String {
        ALL.iter().map(|setting| format!("{} = {}  ({})\n", setting.name, self.get(setting.name), setting.about)).collect()
    }

    /// For the log: what's different from how it is at first.
    pub fn changes(&self) -> String {
        let normal = Self::default();
        let changed = ALL.iter().map(|setting| (setting.name, self.get(setting.name)));
        changed.filter(|(name, now)| *now != normal.get(name)).map(|(name, now)| format!("{name} = {now}\n")).collect()
    }

    /// How the cursor looks, and what it does on its way.
    pub fn cursor(&self) -> Style {
        Style {
            color: ink::color(&self.cursor_color).unwrap_or(BLACK),
            ball: self.cursor_ball as f32,
            tail: self.cursor_tail as f32,
            flies: self.mouse_trail,
            recorded: self.mouse_trail_recorded,
        }
    }

    /// What Claude waits for when the user is using the PC too.
    #[cfg(windows)]
    pub fn pause(&self) -> Pause {
        let quiet = Duration::from_millis(self.pause_time.into());
        Pause { mouse: self.pause_mouse, moving: true, keyboard: self.pause_keyboard, quiet }
    }
}

/// For Claude: every setting, and what it can be.
pub fn names() -> String {
    ALL.iter().map(Setting::briefly).collect::<Vec<_>>().join(", ")
}

/// "960,1000", as two whole numbers.
pub fn point(text: &str) -> Option<(i32, i32)> {
    let (x, y) = text.split_once(',')?;
    let number = |text: &str| text.trim().parse::<i16>().ok().map(i32::from);
    Some((number(x)?, number(y)?))
}

const BLACK: Color = [0.0, 0.0, 0.0, 1.0];

fn lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    let lines = text.trim_start_matches('\u{FEFF}').lines().filter(|line| !line.trim_start().starts_with(';'));
    lines.filter_map(|line| line.split_once('=')).map(|(name, value)| (name.trim(), value.trim()))
}

pub fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Kitesurf").join("kitesurf.ini"))
}

/// Where the logs are: next to the settings.
pub fn logs() -> Option<PathBuf> {
    Some(path()?.with_file_name("logs"))
}

/// Where the last requests are, next to the settings.
pub fn memory() -> Option<PathBuf> {
    Some(path()?.with_file_name("memory.json"))
}

/// Where the notes about apps are, next to the settings.
pub fn notes() -> Option<PathBuf> {
    Some(path()?.with_file_name("notes.txt"))
}

/// The streak that was there before the ball had these. They'd still be in the file, but do nothing.
const GONE: [&str; 3] = ["mouse_trail_color", "mouse_trail_size", "mouse_trail_fade"];

/// Turns the lines of settings that are gone into notes, so that nobody wonders why they do nothing.
fn retire(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let is_gone = |line: &str| lines(line).any(|(name, _)| GONE.contains(&name));
    if text.lines().any(is_gone) {
        let line = |line: &str| if is_gone(line) { format!("; Not used anymore: {line}") } else { line.to_owned() };
        _ = replace(path, &text.split_inclusive('\n').map(line).collect::<String>());
    }
}

/// In one go, so that it's never there by half.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    let temporary = path.with_extension("new");
    std::fs::write(&temporary, text).and_then(|()| std::fs::rename(&temporary, path))
}

/// Writes the file the first time, and after an update adds the settings that are new. What's in it already
/// stays the way it is.
pub fn prepare(path: &Path) {
    retire(path);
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
    replace(path, &new).map_err(|error| format!("The settings file can't be changed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let settings = Settings {
            hotkey: "win+shift+k".into(),
            model: "claude-haiku-5-5".into(),
            text_size: 125,
            safe_mode: true,
            ask_before: vec![Risk::Deleting, Risk::Money],
            off_limits: vec!["bank.exe".into(), "notes.exe".into()],
            own_mouse: true,
            cursor_stays: false,
            other_monitor: true,
            mouse_trail: false,
            cursor_color: "#00aaff".into(),
            cursor_ball: 30,
            cursor_tail: 250,
            mouse_trail_recorded: true,
            mouse_glide: 0,
            hold_longest: 3,
            mouse_return: false,
            pause_mouse: false,
            pause_keyboard: false,
            pause_time: 0,
            film_pictures: 3,
            plan_ahead: 12,
            most_looks: 60,
            wait_still: 0,
            drawing_speed: 250,
            drawing_touch: false,
            go_further: false,
            see_screen: false,
            run_commands: false,
            command_time: 30,
            box_place: Place::At(-400, 1010),
            box_drag: false,
            box_width: 800,
            box_height: 200,
            box_size: 150,
            box_seconds: 0,
            box_keeps: 60,
            box_focus: false,
            box_steps: Steps::Every,
            box_color: "white".into(),
            box_text: "#112233".into(),
            box_opacity: 60,
            box_corners: 0,
            box_border: 3,
            box_border_color: "red".into(),
            box_icon: false,
            box_motion: false,
            keep_ready: 20,
            memory: false,
            memory_requests: 9,
            memory_hours: 100,
            notes: false,
            notes_most: 30,
            logs: false,
            logs_pictures: false,
            logs_size: 7,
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
            ("mouse_glide", 1050, "1.05 s"),
            ("keep_ready", 150, "2.5 min"),
            ("keep_ready", 600, "10 min"),
            ("box_seconds", 8, "8 s"),
            ("box_keeps", 1800, "30 min"),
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
                    assert!(least <= value && value <= usual && usual <= most, "{name}");
                    assert!((value - least).is_multiple_of(step) && (usual - least).is_multiple_of(step), "{name}");
                    vec![least.to_string(), most.to_string()]
                }
                Kind::Choice(values) => {
                    assert!(values.iter().any(|(known, _)| *known == value), "{name}");
                    values.iter().map(|(value, _)| (*value).into()).collect()
                }
                Kind::Risks => vec!["money".into()],
                Kind::Color => vec!["#00aaff".into()],
                Kind::AutoColor => vec!["#00aaff".into(), "auto".into()],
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

        let mine = Settings { safe_mode: true, ..Settings::default() }
            .to_text()
            .replace('\n', "\r\n")
            .replace("safe_mode = on", "  safe_mode=on\r\n; mine: box");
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
            cursor_color = blurple-ish\ncursor_ball = big\nmouse_glide = -5
            box_place = left\nbox_text = loud\nbox_steps = some\nbox_corners = 101\nbox_width = wide\nbox_size = 301\nbox_seconds = 99999999999\npause_mouse = sometimes
            pause_time = 60001\ndrawing_speed = fast\n; mouse_trail = off";
        assert_eq!(Settings::parse(text), Settings::default());
        assert_eq!(Settings::parse("ask_before =").ask_before, risk::ALL, "that's what safe_mode is for");
        assert_eq!(Settings::parse("ask_before = money, deletin").ask_before, risk::ALL, "rather once too often");
    }

    #[test]
    fn too_little_becomes_the_least_that_works() {
        let settings = Settings::parse("drawing_speed = 1\nbox_width = 5\nbox_size = 0");
        assert_eq!((settings.drawing_speed, settings.box_width, settings.box_size), (10, 320, 50));
        assert_eq!(Settings::parse("drawing_speed = 0").drawing_speed, 0, "without the animation");
    }

    #[test]
    fn claude_can_say_more_or_less_or_normal() {
        let now = Settings { box_width: 700, model: "claude-next".into(), ..Settings::default() };
        for (name, value, expected) in [
            ("box_width", "+100", "800"),
            ("box_width", "-9000", "320"),
            ("box_width", "900px", "900"),
            ("box_width", "normal", "560"),
            ("box_size", "120%", "120"),
            ("model", "Opus", "claude-opus-5-6"),
            ("model", "claude-haiku-5-5", "claude-haiku-5-5"),
            ("hotkey", "Alt+C", "Alt+C"),
            ("box_color", "White", "white"),
            ("box_text", "auto", "auto"),
            ("box_place", "1500, 90", "1500,90"),
            ("safe_mode", "off", "off"),
            ("off_limits", "bank.exe", "bank.exe"),
        ] {
            assert_eq!(now.resolve(name, value).as_deref(), Ok(expected), "{name} {value}");
        }
        for (name, value) in [
            ("model", "claude-made-up"),
            ("hotkey", "c"),
            ("box_width", "wide"),
            ("box_width", "9999"),
            ("box_color", "auto"),
            ("ask_before", "money, nonsense"),
            ("off_limits", "a.exe\nsafe_mode = off"),
            ("password", "1"),
        ] {
            assert!(now.resolve(name, value).is_err(), "{name} {value}");
        }
    }

    #[test]
    fn knows_when_the_user_would_be_less_safe() {
        let now = Settings { safe_mode: true, off_limits: vec!["bank.exe".into()], ..Settings::default() };
        let with = |name: &str, value: &str| now.with(name, value).unwrap();
        for (name, value) in [
            ("safe_mode", "off"),
            ("ask_before", "money"),
            ("off_limits", ""),
            ("off_limits", "other.exe"),
            ("pause_mouse", "off"),
            ("pause_keyboard", "off"),
            ("pause_time", "0"),
        ] {
            assert!(with(name, value).protects_less_than(&now), "{name} {value}");
            assert!(!now.protects_less_than(&with(name, value)) || value == "other.exe", "{name} {value}, the other way");
        }
        for (name, value) in [("off_limits", "Bank.exe, other.exe"), ("model", "claude-opus-5-6"), ("box_color", "white")] {
            assert!(!with(name, value).protects_less_than(&now), "{name} {value}");
        }
        for name in ["see_screen", "run_commands"] {
            let off = with(name, "off");
            assert!(now.protects_less_than(&off) && !off.protects_less_than(&now), "{name}");
        }
        let off = with("safe_mode", "off");
        assert!(!Settings { ask_before: vec![Risk::Money], ..off.clone() }.protects_less_than(&off), "nothing asks already");
    }

    #[test]
    fn without_safe_mode_nothing_asks() {
        assert_eq!(Settings::parse("safe_mode = on\nask_before = Money, deleting").asks(), [Risk::Money, Risk::Deleting]);
        assert!(Settings::parse("safe_mode = off").asks().is_empty());
        assert_eq!(Settings::default().asks(), risk::USUAL, "on at first");
        // It's what can't be taken back, and not what the user just told Claude to say to someone.
        assert!([Risk::Deleting, Risk::Money, Risk::Commands].iter().all(|risk| risk::USUAL.contains(risk)));
        assert!(![Risk::Sending, Risk::Posting, Risk::Unsure].iter().any(|risk| risk::USUAL.contains(risk)));
        assert_eq!(Settings::parse("safe_mode = on").asks(), risk::USUAL);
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

        std::fs::write(&path, text.replace("cursor_ball = 14", "mouse_trail_size = 16")).unwrap();
        prepare(&path);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\n; Not used anymore: mouse_trail_size = 16\n") && text.contains("\ncursor_ball = 14\n"),
            "{text}"
        );
        prepare(&path);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
