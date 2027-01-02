//! The short language Claude answers in: one action per line, so each can run as soon as its line is
//! complete, while the rest is still being written.

use crate::held::Held;
use crate::ink::{self, Change};

/// What to press: a control from the list Claude was given, or a point on the picture it was sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Control(usize),
    /// Whatever has the name Claude gives, once it's there. It wasn't in the list yet.
    Named,
    Point(i32, i32),
}

/// Where a drag starts, passes or ends, and what Claude says is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub spot: Spot,
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    Click,
    Double,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Where a window goes on its monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// The same place, only on another monitor.
    Same,
    /// All of it.
    Full,
    /// Out of sight, down in the taskbar.
    Away,
    /// -1 is left or top, 1 is right or bottom, and 0 is neither. Of each side it's at, it gets this many percent.
    Side { across: i32, down: i32, percent: i32 },
    /// Two opposite corners, counted from the monitor's upper left one.
    Between((i32, i32), (i32, i32)),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Start an app by name, or open a web address, maybe on a certain monitor.
    Open(String, Option<usize>),
    /// Bring an open window to the front.
    Switch(usize),
    /// Move an open window, or the one in front, and maybe change its size. Without a monitor it stays on its own.
    Place(Option<usize>, Room, Option<usize>),
    /// With Ctrl, Shift or Alt held, or nothing.
    Press(Press, Spot, Held),
    /// Move the mouse there and leave it, for what only shows up under it.
    Hover(Spot),
    /// Hold a button at the first of these, and let go at the last. It's the left one unless another is held.
    Drag(Vec<Stop>, Held),
    /// Move the mouse by each of these, wherever it is, with something held down meanwhile, for this many thousandths
    /// of a second. In games it turns the view or the aim instead of pointing at a place. Nowhere to move only holds.
    /// The last is whether that ends as soon as nothing on the screen moves anymore.
    Aim(Vec<(i32, i32)>, Held, Option<u32>, bool),
    Type(String),
    Key(Chord),
    Scroll(Direction, u32, Held),
    /// Until something new has come up on the screen, at most this many seconds.
    Wait(u32),
    /// Until the window says this, at most this many seconds.
    WaitFor(String, u32),
    /// On the screen itself, over everything.
    Draw(Change),
    /// Change one of Kitesurf's own settings: its name and its new value.
    Set(String, String),
    /// Ask what Kitesurf's settings are.
    Settings,
    /// Forget what the user asked for earlier.
    Forget,
    /// Keep something about how the app in front works, for the next time.
    Note(String),
    /// Take out the note with this number, or all about the app in front.
    Unnote(Option<usize>),
    /// Run a line of PowerShell out of sight, and read what it says. Always with the user's OK.
    Run(String),
    /// Ask for a picture, when the list of controls isn't enough.
    Look,
    /// Ask for a picture of a whole monitor: this one, or the one with this number.
    LookAround(Option<usize>),
    /// Tell the user what's being done and why, while going on.
    Say(String),
    /// What the command that comes next does, for the user to read before they allow it.
    Explain(String),
    /// Finished, with what to tell the user.
    Done(String),
    /// Stop and ask the user something.
    Ask(String),
}

/// An action, and whether Claude marked it as one that needs the user's OK.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub action: Action,
    pub flagged: bool,
    /// What Claude says the control it's pressing is called.
    pub name: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// A Windows virtual key code.
    pub key: u16,
}

const KEYS: &[(&str, u16)] = &[
    ("enter", 0x0D),
    ("return", 0x0D),
    ("tab", 0x09),
    ("esc", 0x1B),
    ("escape", 0x1B),
    ("space", 0x20),
    ("backspace", 0x08),
    ("delete", 0x2E),
    ("del", 0x2E),
    ("insert", 0x2D),
    ("home", 0x24),
    ("end", 0x23),
    ("pageup", 0x21),
    ("pagedown", 0x22),
    ("left", 0x25),
    ("up", 0x26),
    ("right", 0x27),
    ("down", 0x28),
    ("menu", 0x5D),
    ("printscreen", 0x2C),
    ("plus", 0xBB),
    ("minus", 0xBD),
    ("comma", 0xBC),
    ("period", 0xBE),
    ("numpad0", 0x60),
    ("numpad1", 0x61),
    ("numpad2", 0x62),
    ("numpad3", 0x63),
    ("numpad4", 0x64),
    ("numpad5", 0x65),
    ("numpad6", 0x66),
    ("numpad7", 0x67),
    ("numpad8", 0x68),
    ("numpad9", 0x69),
    ("mute", 0xAD),
    ("volumedown", 0xAE),
    ("volumeup", 0xAF),
    ("nexttrack", 0xB0),
    ("previoustrack", 0xB1),
    ("playpause", 0xB3),
];

/// In seconds.
const USUAL_WAIT: u32 = 5;
const USUAL_WAIT_FOR: u32 = 10;
const LONGEST_WAIT: u32 = 60;

pub const ENTER: u16 = 0x0D;
pub const SPACE: u16 = 0x20;
pub const DELETE: u16 = 0x2E;
pub const INSERT: u16 = 0x2D;

impl Action {
    /// What's down while it's done.
    pub fn held(&self) -> Held {
        match self {
            Self::Press(_, _, held) | Self::Drag(_, held) | Self::Aim(_, held, ..) | Self::Scroll(_, _, held) => *held,
            _ => Held::default(),
        }
    }
}

impl Chord {
    pub fn parse(text: &str) -> Option<Self> {
        let mut chord = Self::default();
        let lower = text.trim().to_ascii_lowercase();
        let mut parts = lower.split('+').map(str::trim).peekable();
        while let Some(part) = parts.next() {
            let last = parts.peek().is_none();
            match part {
                "ctrl" | "control" if !last => chord.ctrl = true,
                "alt" if !last => chord.alt = true,
                "shift" if !last => chord.shift = true,
                "win" | "windows" | "meta" | "super" if !last => chord.win = true,
                // The Windows key by itself opens the Start menu.
                "win" | "windows" => chord.key = 0x5B,
                _ if last => chord.key = key_code(part)?,
                _ => return None,
            }
        }
        (chord.key != 0).then_some(chord)
    }

    /// As people write it, such as "Ctrl+S".
    pub fn name(self) -> String {
        let held = [(self.win, "Win"), (self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")];
        let mut parts = held.iter().filter(|(on, _)| *on).map(|(_, name)| (*name).to_owned()).collect::<Vec<_>>();
        parts.push(match self.key {
            0x5B => "Win".into(),
            0x70..=0x87 => format!("F{}", self.key - 0x6F),
            key => KEYS.iter().find(|(_, code)| *code == key).map_or_else(
                || u8::try_from(key).map_or_else(|_| "?".into(), |key| char::from(key).to_string()),
                |(name, _)| name[..1].to_uppercase() + &name[1..],
            ),
        });
        parts.join("+")
    }
}

fn key_code(name: &str) -> Option<u16> {
    if let Some((_, code)) = KEYS.iter().find(|(key, _)| *key == name) {
        return Some(*code);
    }
    if let [only] = name.as_bytes()
        && only.is_ascii_alphanumeric()
    {
        return Some(only.to_ascii_uppercase().into());
    }
    let number = name.strip_prefix('f')?.parse::<u16>().ok()?;
    (1..=24).contains(&number).then(|| 0x6F + number)
}

/// "W2" or "w2", but not "2": that could be a control.
fn numbered(text: &str, letter: char) -> Option<usize> {
    text.trim().strip_prefix([letter, letter.to_ascii_lowercase()])?.parse().ok()
}

/// Reads one line. Err holds what to tell Claude about a line that makes no sense; None is a blank line.
pub fn parse_line(line: &str) -> Option<Result<Step, String>> {
    let line = line.trim();
    if line.is_empty() || line.starts_with("```") {
        return None;
    }
    let (flagged, rest) = line.strip_prefix('!').map_or((false, line), |rest| (true, rest.trim_start()));
    let (verb, argument) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let argument = argument.trim();
    let mut name = None;
    let mut place = |argument: &str| {
        let (spot, said) = named_spot(argument)?;
        name = said;
        Some(spot)
    };
    let mut press = |press| {
        let (argument, held) = held(argument)?;
        held.only_modifies().then_some(())?;
        Some(Action::Press(press, place(argument)?, held))
    };
    let action = match verb.to_ascii_lowercase().as_str() {
        "open" => {
            let there = argument.rsplit_once(" on ").and_then(|(name, monitor)| Some((name, numbered(monitor, 'M')?)));
            let (name, monitor) = there.map_or((argument, None), |(name, monitor)| (name.trim(), Some(monitor)));
            text(name).map(|name| Action::Open(name, monitor))
        }
        "switch" => argument.trim_start_matches(['W', 'w']).parse().ok().map(Action::Switch),
        "place" => arrange(argument),
        "click" => press(Press::Click),
        "doubleclick" => press(Press::Double),
        "rightclick" => press(Press::Right),
        "middleclick" => press(Press::Middle),
        "hover" => place(argument).map(Action::Hover),
        "drag" => held(argument).and_then(|(stops, held)| Some(Action::Drag(drag(stops)?, held))),
        "hold" => hold(argument),
        "aim" => aim(argument),
        "type" => text(argument).map(Action::Type),
        "key" => Chord::parse(argument).map(Action::Key),
        "scroll" => scroll(argument),
        "wait" => {
            let seconds = argument.split(' ').next().and_then(|s| s.parse::<u32>().ok());
            let within = |usual| seconds.unwrap_or(usual).clamp(1, LONGEST_WAIT);
            let quoted = argument.split_once("until ").and_then(|(_, said)| quoted(said));
            Some(quoted.map_or_else(|| Action::Wait(within(USUAL_WAIT)), |said| Action::WaitFor(said, within(USUAL_WAIT_FOR))))
        }
        "look" if argument.eq_ignore_ascii_case("screen") => Some(Action::LookAround(None)),
        "look" => Some(numbered(argument, 'M').map_or(Action::Look, |monitor| Action::LookAround(Some(monitor)))),
        "set" => argument.split_once([' ', '=']).and_then(|(name, value)| {
            let value = value.trim().trim_start_matches('=').trim();
            (!value.is_empty()).then(|| Action::Set(name.to_lowercase().replace('-', "_"), value.into()))
        }),
        "settings" => Some(Action::Settings),
        // As it is: a backslash or a quote means something else in a command.
        "run" => (!argument.is_empty()).then(|| Action::Run(argument.into())),
        "forget" => Some(Action::Forget),
        "note" => text(argument).map(Action::Note),
        "unnote" if argument.trim().eq_ignore_ascii_case("all") => Some(Action::Unnote(None)),
        "unnote" => numbered(argument.trim(), 'N').or_else(|| argument.trim().parse().ok()).map(Some).map(Action::Unnote),
        verb if ink::is_verb(verb) => ink::parse(verb, argument).map(Action::Draw),
        "done" => Some(Action::Done(unescape(argument))),
        "say" => text(argument).map(Action::Say),
        "explain" => text(argument).map(Action::Explain),
        "ask" => text(argument).map(Action::Ask),
        _ => None,
    };
    Some(action.map(|action| Step { action, flagged, name }).ok_or_else(|| format!("not an action: {line}")))
}

/// "W2 left 30 on M2", "front full" or "W2 0,0 800,600".
fn arrange(argument: &str) -> Option<Action> {
    let argument = argument.to_lowercase();
    let (window, room) = argument.split_once(char::is_whitespace)?;
    let window = if window == "front" { None } else { Some(numbered(window, 'W')?) };
    let room = room.trim().trim_start_matches("on ").trim_start_matches("to ");
    if let Some(monitor) = numbered(room, 'M') {
        return Some(Action::Place(window, Room::Same, Some(monitor)));
    }
    let (room, monitor) = match room.rsplit_once(" on ") {
        Some((room, monitor)) => (room, Some(numbered(monitor.trim(), 'M')?)),
        None => (room, None),
    };
    let mut words = room.split_whitespace();
    let side = |across, down, percent| Some(Room::Side { across, down, percent });
    let place = match words.next()? {
        "full" => Some(Room::Full),
        "away" => Some(Room::Away),
        "left" => side(-1, 0, 50),
        "right" => side(1, 0, 50),
        "top" => side(0, -1, 50),
        "bottom" => side(0, 1, 50),
        "middle" => side(0, 0, 70),
        "topleft" => side(-1, -1, 50),
        "topright" => side(1, -1, 50),
        "bottomleft" => side(-1, 1, 50),
        "bottomright" => side(1, 1, 50),
        corner => Some(Room::Between(corner_at(corner)?, corner_at(words.next()?)?)),
    }?;
    let place = match (place, words.next()) {
        (Room::Side { across, down, .. }, Some(percent)) => {
            let percent = percent.trim_end_matches('%').parse::<i32>().ok()?.clamp(10, 100);
            Room::Side { across, down, percent }
        }
        (place, None) => place,
        _ => return None,
    };
    Some(Action::Place(window, place, monitor))
}

fn corner_at(word: &str) -> Option<(i32, i32)> {
    let (x, y) = word.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn text(argument: &str) -> Option<String> {
    let text = unescape(argument);
    (!text.is_empty()).then_some(text)
}

/// Text may come in quotes. `\n` is Enter, `\t` is Tab, and `\\` is a backslash.
fn unescape(argument: &str) -> String {
    let inner = argument.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(argument);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(escaped @ ('\\' | '"')) => out.push(escaped),
            // Not an escape: a path such as C:\Users stays as it is.
            Some(other) => out.extend(['\\', other]),
            None => out.push('\\'),
        }
    }
    out
}

/// What's between the quotes, if that's all there is.
fn quoted(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('"')?.strip_suffix('"')?.trim();
    (!inner.is_empty()).then(|| inner.into())
}

/// `12`, `[12] "Save"`, or `X,Y "Save"` on a picture: what to press, and what Claude says it's called. Only `"Save"`
/// is for what isn't there yet.
fn named_spot(argument: &str) -> Option<(Spot, Option<String>)> {
    if let Some(name) = quoted(argument) {
        return Some((Spot::Named, Some(name)));
    }
    let (spot, rest) = spot(argument)?;
    let name = rest.trim();
    let name = name.strip_prefix('"').and_then(|name| name.strip_suffix('"')).unwrap_or(name).trim();
    Some((spot, (!name.is_empty()).then(|| name.into())))
}

/// `X,Y X,Y`, or `12 "Report" to 15 "Done"`, with as many places on the way as it takes.
fn drag(argument: &str) -> Option<Vec<Stop>> {
    const MOST: usize = 200;
    let mut stops = Vec::new();
    let mut rest = argument.trim().to_owned();
    while !rest.is_empty() {
        let (spot, after) = spot(rest.strip_prefix("to ").unwrap_or(&rest).trim_start())?;
        let after = after.trim_start();
        let (name, after) = match after.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"')?,
            None => ("", after),
        };
        stops.push(Stop { spot, name: (!name.trim().is_empty()).then(|| name.trim().into()) });
        rest = after.trim_start().to_owned();
    }
    (2..=MOST).contains(&stops.len()).then_some(stops)
}

/// What's before ` holding ctrl`, and what that is. None if it makes no sense. It may also be part of a name.
fn held(argument: &str) -> Option<(&str, Held)> {
    let named = argument.rfind('"').map_or(0, |end| end + 1);
    let Some(at) = argument[named..].find(" holding ").map(|at| named + at) else { return Some((argument, Held::default())) };
    match Held::parse(&argument[at + " holding ".len()..], true) {
        Some(held) => Some((&argument[..at], held)),
        None if named == 0 && !argument.contains(',') => Some((argument, Held::default())),
        None => None,
    }
}

/// How long something may take, in seconds, as thousandths of one.
fn seconds(word: &str) -> Option<u32> {
    let seconds = word.trim_end_matches('s').parse::<f64>().ok().filter(|seconds| *seconds > 0.0)?;
    Some((seconds.min(600.0) * 1000.0).round() as u32)
}

/// `120,0`, or `0,300 0,-20 holding leftbutton`, or `90,0 holding shift+w for 2`.
fn aim(argument: &str) -> Option<Action> {
    const MOST: usize = 50;
    const FARTHEST: i32 = 5000;
    let argument = argument.to_ascii_lowercase().replace(", ", ",");
    let (argument, until_still) = until_still(&argument);
    let mut argument = format!("{argument} ");
    let mut takes = None;
    if let Some((before, after)) = argument.split_once(" for ") {
        let (time, after) = after.split_once(' ')?;
        takes = Some(seconds(time)?);
        let after = ["seconds ", "second "].iter().find_map(|unit| after.strip_prefix(unit)).unwrap_or(after);
        argument = format!("{before} {after}");
    }
    let (moves, held) = held(argument.trim_end())?;
    let number = |text: &str| Some(text.parse::<i32>().ok()?.clamp(-FARTHEST, FARTHEST));
    let by = |pair: &str| pair.split_once(',').and_then(|(x, y)| Some((number(x)?, number(y)?)));
    let moves = moves.split_whitespace().map(by).collect::<Option<Vec<_>>>()?;
    (1..=MOST).contains(&moves.len()).then_some(Action::Aim(moves, held, takes, until_still))
}

/// `w 2`, `shift+w for 1.5`, or `leftbutton 0.5`. It's a second if nothing is said.
fn hold(argument: &str) -> Option<Action> {
    let words = argument.to_ascii_lowercase().replace(" + ", "+");
    let (words, until_still) = until_still(&words);
    let words = words.trim_end_matches(" seconds").trim_end_matches(" second");
    // In "hold 1", it's the key.
    let timed = words.rsplit_once(' ').and_then(|(what, time)| Some((what, seconds(time)?)));
    let (what, takes) = timed.unwrap_or((words, 1000));
    let held = Held::parse(what.trim_end().trim_end_matches(" for"), false)?;
    Some(Action::Aim(Vec::new(), held, Some(takes), until_still))
}

/// What's before `until still`, and whether that's there.
fn until_still(argument: &str) -> (&str, bool) {
    let before = argument.trim_end().strip_suffix("until still");
    (before.unwrap_or(argument).trim_end(), before.is_some())
}

/// The place at the start of a text, and what comes after it.
fn spot(argument: &str) -> Option<(Spot, String)> {
    let number = |text: &str| {
        let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
        Some((text[..end].parse::<i32>().ok()?, text[end..].to_owned()))
    };
    let (first, rest) = number(argument.trim_start_matches(['[', '#']))?;
    let rest = rest.trim_start_matches(']');
    let second = rest.trim_start().strip_prefix(',').and_then(|rest| number(rest.trim_start()));
    let (spot, rest) = match second {
        Some((second, rest)) => (Spot::Point(first, second), rest),
        None => (Spot::Control(usize::try_from(first).ok()?), rest.trim_start_matches(',').to_owned()),
    };
    // "12th" is no number.
    (!rest.starts_with(char::is_alphanumeric)).then_some((spot, rest))
}

fn scroll(argument: &str) -> Option<Action> {
    let (argument, held) = held(argument)?;
    let mut words = argument.split_whitespace();
    let direction = match words.next()?.to_ascii_lowercase().as_str() {
        "up" => Direction::Up,
        "down" => Direction::Down,
        "left" => Direction::Left,
        "right" => Direction::Right,
        _ => return None,
    };
    let amount = words.next().map_or(Some(3), |word| word.parse().ok())?;
    held.only_modifies().then_some(Action::Scroll(direction, amount.clamp(1, 30), held))
}

/// Puts text that arrives in pieces back together into lines.
#[derive(Default)]
pub struct Lines {
    pending: String,
}

impl Lines {
    pub fn push(&mut self, piece: &str) -> Vec<String> {
        self.pending.push_str(piece);
        let Some(end) = self.pending.rfind('\n') else { return Vec::new() };
        let rest = self.pending.split_off(end + 1);
        std::mem::replace(&mut self.pending, rest).lines().map(str::to_owned).collect()
    }

    /// The last line, which has no line break after it.
    pub fn finish(&mut self) -> Option<String> {
        Some(std::mem::take(&mut self.pending)).filter(|line| !line.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_can_say_what_it_clicks() {
        let step = |line: &str| parse_line(line).unwrap().unwrap();
        for line in ["click 12 \"Save, as\"", "click [12] \"Save, as\"", "! click 12 Save, as"] {
            assert_eq!(step(line).action, Action::Press(Press::Click, Spot::Control(12), Held::default()), "{line}");
            assert_eq!(step(line).name.as_deref(), Some("Save, as"), "{line}");
        }
        assert_eq!(step("click [12]").name, None);
        assert_eq!(step("click 30, 40").action, Action::Press(Press::Click, Spot::Point(30, 40), Held::default()));
        for line in ["click 30,40 \"Send, now\"", "click 30, 40 \"Send, now\"", "click 30 , 40 Send, now"] {
            assert_eq!(step(line).action, Action::Press(Press::Click, Spot::Point(30, 40), Held::default()), "{line}");
            assert_eq!(step(line).name.as_deref(), Some("Send, now"), "{line}");
        }
    }

    #[test]
    fn a_drag_goes_from_place_to_place() {
        let stop = |spot, name: &str| Stop { spot, name: (!name.is_empty()).then(|| name.into()) };
        let (a, b) = (Spot::Point(10, 20), Spot::Point(300, 40));
        for line in ["drag 10,20 300,40", "drag 10,20 to 300,40", "drag 10, 20 300, 40"] {
            assert_eq!(action(line), Action::Drag(vec![stop(a, ""), stop(b, "")], Held::default()), "{line}");
        }
        let named = Action::Drag(vec![stop(Spot::Control(12), "Go to B"), stop(Spot::Control(15), "Done")], Held::default());
        assert_eq!(action("drag 12 \"Go to B\" to 15 \"Done\""), named);
        assert_eq!(action("drag [12] \"Go to B\" 15 \"Done\""), named);
        assert_eq!(action("drag 10,20 \"Corner\" 5,5 300,40"), {
            Action::Drag(vec![stop(a, "Corner"), stop(Spot::Point(5, 5), ""), stop(b, "")], Held::default())
        });
        for line in ["drag", "drag 10,20", "drag 10,20 there", "drag 12 \"A to 15"] {
            assert!(parse_line(line).unwrap().is_err(), "{line}");
        }
    }

    fn held(text: &str) -> Held {
        Held::parse(text, true).unwrap()
    }

    #[test]
    fn aiming_goes_by_amounts() {
        let nothing = Held::default();
        assert_eq!(action("aim 120,0"), Action::Aim(vec![(120, 0)], nothing, None, false));
        assert_eq!(action("aim -30, +15"), Action::Aim(vec![(-30, 15)], nothing, None, false));
        assert_eq!(action("aim 0,300 0,-20 holding left"), Action::Aim(vec![(0, 300), (0, -20)], Held::LEFT, None, false));
        assert_eq!(action("aim 5,0 holding Shift+W for 2"), Action::Aim(vec![(5, 0)], held("shift+w"), Some(2000), false));
        assert_eq!(action("aim 5,0 for 0.5 seconds holding w"), Action::Aim(vec![(5, 0)], held("w"), Some(500), false));
        assert_eq!(action("aim 99999,0"), Action::Aim(vec![(5000, 0)], nothing, None, false));
        for line in [
            "aim",
            "aim 120",
            "aim holding left",
            "aim 1,2 holding",
            "aim 1,2 holding banana",
            "aim 640,300 \"the ball\"",
            "aim 1,2 for ever",
        ] {
            assert!(parse_line(line).unwrap().is_err(), "{line}");
        }
    }

    #[test]
    fn keys_and_buttons_can_be_held() {
        for (line, what, takes) in [
            ("hold w 2", "w", 2000),
            ("hold w", "w", 1000),
            ("hold shift + w for 1.5", "shift+w", 1500),
            ("hold w+d 2 seconds", "w+d", 2000),
            ("hold left 3s", "left arrow", 3000),
            ("hold leftbutton 0.5", "left button", 500),
            ("hold 1", "1", 1000),
            ("hold 1 2", "1", 2000),
        ] {
            assert_eq!(action(line), Action::Aim(vec![], held(what), Some(takes), false), "{line}");
        }
        for line in ["hold", "hold banana", "hold win 2", "hold w -1", "hold w,d 2"] {
            assert!(parse_line(line).unwrap().is_err(), "{line}");
        }
    }

    #[test]
    fn clicks_drags_and_scrolling_can_hold_something() {
        let step = step("click 12 \"Report\" holding ctrl");
        assert_eq!(step.action, Action::Press(Press::Click, Spot::Control(12), held("ctrl")));
        assert_eq!(step.name.as_deref(), Some("Report"));
        assert_eq!(action("middleclick 5,6 \"a link\""), Action::Press(Press::Middle, Spot::Point(5, 6), Held::default()));
        assert_eq!(action("scroll up 3 holding ctrl"), Action::Scroll(Direction::Up, 3, held("ctrl")));
        let orbit = action("drag 1,2 3,4 holding shift+middlebutton");
        assert!(matches!(orbit, Action::Drag(stops, now) if stops.len() == 2 && now == held("shift+middle")));
        assert_eq!(action("hover 7 \"File\""), Action::Hover(Spot::Control(7)));
        // As part of a name it means nothing.
        let named = parse_line("click 4 \"Man holding a cat\"").unwrap().unwrap();
        assert_eq!((named.action.held(), named.name.as_deref()), (Held::default(), Some("Man holding a cat")));
        for line in [
            "click 1 \"A\" holding w",
            "click 1 \"A\" holding banana",
            "scroll up 3 holding left",
            "hover",
            "drag 1,2 3,4 holding",
        ] {
            assert!(parse_line(line).unwrap().is_err(), "{line}");
        }
    }

    #[test]
    fn holding_can_end_when_nothing_moves() {
        let held = |what: &str| Held::parse(what, false).unwrap();
        for line in ["hold w 8 until still", "hold w for 8 seconds until still", "hold W 8  until still "] {
            assert_eq!(action(line), Action::Aim(vec![], held("w"), Some(8000), true), "{line}");
        }
        let turns = Action::Aim(vec![(90, 0)], held("w"), Some(4000), true);
        assert_eq!(action("aim 90,0 holding w for 4 until still"), turns);
    }

    #[test]
    fn waiting_has_a_limit() {
        let wait = |line: &str| parse_line(line).unwrap().unwrap().action;
        assert_eq!(wait("wait"), Action::Wait(USUAL_WAIT));
        assert_eq!(wait("wait 12"), Action::Wait(12));
        assert_eq!(wait("wait 9999"), Action::Wait(LONGEST_WAIT));
    }

    #[test]
    fn what_is_not_there_yet_has_only_a_name() {
        let held = |what: &str| Held::parse(what, true).unwrap();
        for (line, expected) in [
            ("click \"Save\"", Action::Press(Press::Click, Spot::Named, Held::default())),
            ("! click \"Save\"", Action::Press(Press::Click, Spot::Named, Held::default())),
            ("rightclick \"Save\" holding ctrl", Action::Press(Press::Right, Spot::Named, held("ctrl"))),
            ("hover \"Save\"", Action::Hover(Spot::Named)),
        ] {
            let step = step(line);
            assert_eq!((step.action, step.name.as_deref()), (expected, Some("Save")), "{line}");
        }
        for line in ["click Save", "click \"\"", "click \" \"", "hover \"Save"] {
            assert!(parse_line(line).unwrap().is_err(), "{line}");
        }
    }

    #[test]
    fn waiting_can_be_for_a_text() {
        let for_text = |text: &str, seconds| Action::WaitFor(text.into(), seconds);
        assert_eq!(action("wait 20 until \"2 results\""), for_text("2 results", 20));
        assert_eq!(action("wait until \"Done\""), for_text("Done", USUAL_WAIT_FOR));
        assert_eq!(action("wait 9999 until \"Done\""), for_text("Done", LONGEST_WAIT));
        assert_eq!(action("wait 7 until \"\""), Action::Wait(7));
        assert_eq!(action("wait 7 until it's there"), Action::Wait(7));
    }

    fn step(line: &str) -> Step {
        parse_line(line).expect("not blank").unwrap_or_else(|e| panic!("{e}"))
    }

    fn action(line: &str) -> Action {
        step(line).action
    }

    #[test]
    fn reads_every_action() {
        assert_eq!(action("open notepad"), Action::Open("notepad".into(), None));
        assert_eq!(action("open notepad on M2"), Action::Open("notepad".into(), Some(2)));
        assert_eq!(action("open Hands on Math"), Action::Open("Hands on Math".into(), None));
        assert_eq!(action("place W2 M1"), Action::Place(Some(2), Room::Same, Some(1)));
        assert_eq!(action("place w2 on m3"), Action::Place(Some(2), Room::Same, Some(3)));
        let side = |across, down, percent| Room::Side { across, down, percent };
        assert_eq!(action("place W2 left"), Action::Place(Some(2), side(-1, 0, 50), None));
        assert_eq!(action("place front right 30%"), Action::Place(None, side(1, 0, 30), None));
        assert_eq!(action("place W2 topright on M2"), Action::Place(Some(2), side(1, -1, 50), Some(2)));
        assert_eq!(action("place front full"), Action::Place(None, Room::Full, None));
        assert_eq!(action("place W3 away"), Action::Place(Some(3), Room::Away, None));
        assert_eq!(action("place W3 0,40 800,600"), Action::Place(Some(3), Room::Between((0, 40), (800, 600)), None));
        for no in ["place W2 left a", "place W2 full 30", "place W2 0,40", "place left", "place W2 away on 2"] {
            assert!(parse_line(no).unwrap().is_err(), "{no}");
        }
        assert!(parse_line("place 2 1").unwrap().is_err() && parse_line("place W2").unwrap().is_err());
        assert_eq!(action("switch W2"), Action::Switch(2));
        assert_eq!(action("click 12"), Action::Press(Press::Click, Spot::Control(12), Held::default()));
        assert_eq!(action("doubleclick 3"), Action::Press(Press::Double, Spot::Control(3), Held::default()));
        assert_eq!(action("rightclick 640, 360"), Action::Press(Press::Right, Spot::Point(640, 360), Held::default()));
        assert_eq!(action("type hello there"), Action::Type("hello there".into()));
        assert_eq!(action("scroll down"), Action::Scroll(Direction::Down, 3, Held::default()));
        assert_eq!(action("scroll up 99"), Action::Scroll(Direction::Up, 30, Held::default()));
        assert_eq!(action("wait"), Action::Wait(USUAL_WAIT));
        assert_eq!(action("look"), Action::Look);
        assert_eq!(action("look closer"), Action::Look);
        assert_eq!(action("look screen"), Action::LookAround(None));
        assert_eq!(action("look M2"), Action::LookAround(Some(2)));
        for line in ["set box_width 700", "set box-width = 700", "set Box_Width=700"] {
            assert_eq!(action(line), Action::Set("box_width".into(), "700".into()), "{line}");
        }
        assert_eq!(action("set box_place by -60,-40"), Action::Set("box_place".into(), "by -60,-40".into()));
        assert_eq!(action("settings"), Action::Settings);
        assert_eq!(action("forget"), Action::Forget);
        assert_eq!(action("note Z takes back a shot"), Action::Note("Z takes back a shot".into()));
        for line in ["unnote N2", "unnote n2", "unnote 2"] {
            assert_eq!(action(line), Action::Unnote(Some(2)), "{line}");
        }
        assert_eq!(action("unnote all"), Action::Unnote(None));
        assert!(parse_line("note").unwrap().is_err() && parse_line("unnote").unwrap().is_err());
        assert_eq!(action("say Opening OBS, it can record"), Action::Say("Opening OBS, it can record".into()));
        assert_eq!(action("done"), Action::Done(String::new()));
        assert_eq!(action("ask Which Maria?"), Action::Ask("Which Maria?".into()));
    }

    #[test]
    fn a_leading_mark_asks_for_the_users_ok() {
        assert!(step("! click 4").flagged);
        assert!(step("!key enter").flagged);
        assert!(!step("click 4").flagged);
        assert_eq!(action("type !important"), Action::Type("!important".into()));
    }

    #[test]
    fn typed_text_keeps_accents_quotes_and_paths() {
        assert_eq!(action("type \"a \\\"b\\\"\""), Action::Type("a \"b\"".into()));
        assert_eq!(action("type Olá, você!"), Action::Type("Olá, você!".into()));
        assert_eq!(action(r"type C:\Users\kayf"), Action::Type(r"C:\Users\kayf".into()));
        assert_eq!(action(r"type one\ntwo\tthree"), Action::Type("one\ntwo\tthree".into()));
    }

    #[test]
    fn reads_key_combinations() {
        assert_eq!(Chord::parse("ctrl+s"), Some(Chord { ctrl: true, key: 0x53, ..Chord::default() }));
        assert_eq!(Chord::parse("Ctrl + Shift + F12"), Some(Chord { ctrl: true, shift: true, key: 0x7B, ..Chord::default() }));
        assert_eq!(Chord::parse("win"), Some(Chord { key: 0x5B, ..Chord::default() }));
        assert_eq!(Chord::parse("enter").map(|chord| chord.key), Some(ENTER));
        for nonsense in ["", "ctrl", "ctrl+", "banana", "f25", "f0", "a+b"] {
            assert_eq!(Chord::parse(nonsense), None, "{nonsense}");
        }
    }

    #[test]
    fn key_combinations_have_readable_names() {
        for (text, name) in [
            ("ctrl+shift+s", "Ctrl+Shift+S"),
            ("enter", "Enter"),
            ("win", "Win"),
            ("alt+f4", "Alt+F4"),
            ("numpad6", "Numpad6"),
            ("volumeup", "Volumeup"),
        ] {
            assert_eq!(Chord::parse(text).unwrap().name(), name);
        }
    }

    #[test]
    fn nonsense_is_reported_and_blank_lines_are_not() {
        for line in
            ["Sure, I'll click that", "click", "click save", "type", "scroll sideways", "key", "open", "set", "set box_width"]
        {
            assert!(matches!(parse_line(line), Some(Err(_))), "{line}");
        }
        for line in ["", "   ", "```", "```text"] {
            assert!(parse_line(line).is_none(), "{line:?}");
        }
    }

    #[test]
    fn lines_come_out_as_soon_as_they_are_whole() {
        let mut lines = Lines::default();
        assert!(lines.push("cli").is_empty());
        assert_eq!(lines.push("ck 1\nty"), ["click 1"]);
        assert_eq!(lines.push("pe a\r\nkey enter\ndo"), ["type a", "key enter"]);
        assert_eq!(lines.push("ne"), Vec::<String>::new());
        assert_eq!(lines.finish().as_deref(), Some("done"));
        assert_eq!(lines.finish(), None);
    }
}
