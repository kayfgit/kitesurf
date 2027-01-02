//! What's on the screen, as Claude is told about it.

use std::fmt::Write;

use crate::action::Room;
use crate::film::Missed;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub fn is_empty(self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }

    pub fn center(self) -> (i32, i32) {
        (i32::midpoint(self.left, self.right), i32::midpoint(self.top, self.bottom))
    }

    pub fn overlap(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Button,
    Check,
    Choice,
    Combo,
    Edit,
    Item,
    Link,
    Menu,
    Slider,
    Tab,
    #[default]
    Text,
}

impl Role {
    fn word(self) -> &'static str {
        match self {
            Self::Button => "button",
            Self::Check => "checkbox",
            Self::Choice => "option",
            Self::Combo => "dropdown",
            Self::Edit => "field",
            Self::Item => "item",
            Self::Link => "link",
            Self::Menu => "menu",
            Self::Slider => "slider",
            Self::Tab => "tab",
            Self::Text => "text",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Control {
    pub role: Role,
    pub name: String,
    /// What's typed in a field, or whether something is ticked.
    pub value: String,
    pub rect: Rect,
    pub focused: bool,
    /// Which one it was before `tidy` left some out, so that it can be found again.
    pub source: usize,
}

/// A JPEG of the window in front. `area` is what it shows, in real pixels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub jpeg: Vec<u8>,
    /// How bright each pixel is, to see later whether anything changed.
    pub light: Vec<u8>,
    pub width: i32,
    pub height: i32,
    pub area: Rect,
}

impl Picture {
    /// From a point on the picture to one on the screen.
    pub fn to_screen(&self, x: i32, y: i32) -> Option<(i32, i32)> {
        let inside = (0..self.width).contains(&x) && (0..self.height).contains(&y);
        inside
            .then(|| (self.area.left + x * self.area.width() / self.width, self.area.top + y * self.area.height() / self.height))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    pub area: Rect,
    /// Without the taskbar.
    pub room: Rect,
    pub is_main: bool,
    /// How large things are shown there.
    pub percent: i32,
}

impl Monitor {
    /// Where a window goes here. None if that depends on where it was.
    pub fn part(&self, room: Room) -> Option<Rect> {
        let all = self.room;
        match room {
            Room::Same | Room::Away => None,
            Room::Full => Some(all),
            Room::Side { across, down, percent } => {
                let of = |size: i32, side: i32, other: i32| {
                    if side == 0 && other != 0 { size } else { (i64::from(size) * i64::from(percent) / 100) as i32 }
                };
                let (width, height) = (of(all.width(), across, down), of(all.height(), down, across));
                let left = all.left + (all.width() - width) * (across + 1) / 2;
                let top = all.top + (all.height() - height) * (down + 1) / 2;
                Some(Rect { left, top, right: left + width, bottom: top + height })
            }
            Room::Between((x1, y1), (x2, y2)) => {
                let (left, top) = (self.area.left + x1.min(x2), self.area.top + y1.min(y2));
                let (right, bottom) = (self.area.left + x1.max(x2), self.area.top + y1.max(y2));
                Some(Rect { left, top, right, bottom }.overlap(all))
            }
        }
    }

    /// The same place here as a window has on another monitor, with all of it in sight.
    pub fn moved(&self, window: Rect, from: &Self) -> Rect {
        let sized = |size: i32| (i64::from(size) * i64::from(self.percent) / i64::from(from.percent.max(1))) as i32;
        let (width, height) = (sized(window.width()).min(self.room.width()), sized(window.height()).min(self.room.height()));
        // What's in the middle stays there, and what's at an edge stays at it.
        let along = |at: i32, size: i32, start: i32, room: i32, new_size: i32, new_start: i32, new_room: i32| {
            let (free, new_free) = (i64::from(room - size), i64::from(new_room - new_size));
            let part = i64::from(at - start).clamp(0, free.max(0));
            new_start + if free > 0 { (new_free * part / free) as i32 } else { 0 }
        };
        let (old, new) = (from.room, self.room);
        let left = along(window.left, window.width(), old.left, old.width(), width, new.left, new.width());
        let top = along(window.top, window.height(), old.top, old.height(), height, new.top, new.height());
        Rect { left, top, right: left + width, bottom: top + height }
    }
}

/// What's where, for someone with more than one monitor. Empty for everyone else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitors {
    pub all: Vec<Monitor>,
    /// Which one each open window is on, counted from 0.
    pub windows: Vec<usize>,
    pub front: usize,
    /// The one the user's mouse is on.
    pub user: usize,
}

impl Monitors {
    /// Claude knows them as M1, M2 and so on.
    pub fn get(&self, number: usize) -> Result<&Monitor, String> {
        let monitor = number.checked_sub(1).and_then(|index| self.all.get(index));
        monitor.ok_or_else(|| match self.all.len() {
            0 | 1 => "there's only one monitor".into(),
            count => format!("there's no monitor M{number}, only M1 to M{count}"),
        })
    }

    /// One that the user isn't on.
    pub fn other(&self) -> Option<&Monitor> {
        self.all.iter().enumerate().find(|(index, _)| *index != self.user).map(|(_, monitor)| monitor)
    }

    fn on(&self, monitor: Option<&usize>) -> String {
        monitor.filter(|_| self.all.len() > 1).map_or_else(String::new, |index| format!(" on M{}", index + 1))
    }

    fn describe(&self) -> String {
        let [main, others @ ..] = self.all.as_slice() else { return String::new() };
        if others.is_empty() {
            return String::new();
        }
        let mut out = format!("Monitors: M1 {}x{}, the main one", main.area.width(), main.area.height());
        for (index, Monitor { area, .. }) in others.iter().enumerate() {
            let side = match () {
                () if area.left >= main.area.right => "right of",
                () if area.right <= main.area.left => "left of",
                () if area.bottom <= main.area.top => "above",
                () => "below",
            };
            _ = write!(out, "; M{} {}x{}, {side} M1", index + 2, area.width(), area.height());
        }
        _ = writeln!(out, ". The user is on M{}.", self.user + 1);
        out.push_str(
            "Also possible with these, if the user wants something on a certain monitor: place W1 M2 moves an open window to one, and goes on with that window; open NAME on M2 opens something there. Tell the user left, right or main, and not M2.\n",
        );
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Observation {
    pub app: String,
    pub title: String,
    pub controls: Vec<Control>,
    /// Titles of the open windows, front to back.
    pub windows: Vec<String>,
    pub monitors: Monitors,
    pub picture: Option<Picture>,
    /// Which window this is, where, and with how many others over it. Points on a picture of it count for as long as
    /// that's the same.
    pub place: Option<(isize, Rect, usize)>,
    /// The picture is of a whole monitor, and not only of the window.
    pub shows_all: bool,
    /// Another from a moment earlier, if the screen keeps changing, so that Claude can see how.
    pub earlier: Option<Picture>,
    /// What happened since Claude last saw it. It then gets this instead of the earlier one.
    pub missed: Option<Missed>,
    /// How much room there is to draw, and what's drawn already.
    pub drawing: String,
    /// The window in front is one Kitesurf doesn't look at.
    pub off_limits: bool,
    /// The app doesn't respond, so nobody knows what's in its window.
    pub frozen: bool,
}

/// Enough for any normal window, while keeping each step small.
const FEWEST_CONTROLS: usize = 6;
const MOST_PRESSABLE: usize = 140;
const MOST_TEXT: usize = 40;
const LONGEST_NAME: usize = 80;
const LONGEST_VALUE: usize = 400;

/// Leaves out what Claude can't use: controls without a name, ones that aren't visible, repeats, and
/// anything past the limits. What's left is numbered by its place in the list.
pub fn tidy(controls: Vec<Control>, visible: Rect) -> Vec<Control> {
    let (mut pressable, mut texts) = (0, 0);
    let mut kept: Vec<Control> = Vec::new();
    for mut control in controls {
        control.name = one_line(&control.name);
        control.value = written(&control.value);
        let nameless = control.name.is_empty() && control.role != Role::Edit;
        if nameless || control.rect.overlap(visible).is_empty() {
            continue;
        }
        // The label inside a button says the same as the button.
        let repeats = |other: &Control| {
            other.name == control.name
                && (other.rect == control.rect || (control.role == Role::Text && !other.rect.overlap(control.rect).is_empty()))
        };
        if kept.iter().rev().take(12).any(repeats) {
            continue;
        }
        let (count, most) = if control.role == Role::Text { (&mut texts, MOST_TEXT) } else { (&mut pressable, MOST_PRESSABLE) };
        if *count < most {
            *count += 1;
            kept.push(control);
        }
    }
    kept
}

fn one_line(text: &str) -> String {
    // Icon fonts put private characters in names; they only cost space.
    let words = text.split(|c: char| c.is_whitespace() || c.is_control() || ('\u{E000}'..='\u{F8FF}').contains(&c));
    let mut line = words.filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    if let Some((end, _)) = line.char_indices().nth(LONGEST_NAME) {
        line.truncate(end);
        line.push('…');
    }
    line
}

/// What's in a field, with its line breaks as Claude types them. When it's long, only the start and the end.
fn written(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let count = text.chars().count();
    let shown = if count <= LONGEST_VALUE {
        text
    } else {
        let start = text.chars().take(LONGEST_VALUE / 2).collect::<String>();
        let end = text.chars().skip(count - LONGEST_VALUE / 2).collect::<String>();
        format!("{start} […] {end}")
    };
    shown.replace('\\', r"\\").replace('\n', "\\n").replace(char::is_control, " ")
}

/// A name without what may differ between two ways to write it.
fn plain(text: &str) -> String {
    text.trim().trim_end_matches('…').to_lowercase()
}

impl Observation {
    /// Whether the list says too little to work with, as in games, drawing apps and many others that draw
    /// everything themselves. Every window has a few buttons in its frame, and menus only say what's in them.
    pub fn is_bare(&self) -> bool {
        let useful = |control: &&Control| !matches!(control.role, Role::Text | Role::Menu);
        !self.off_limits && self.controls.iter().filter(useful).count() < FEWEST_CONTROLS
    }

    /// Controls are numbered from 1, as Claude refers to them.
    pub fn control(&self, number: usize) -> Option<&Control> {
        self.controls.get(number.checked_sub(1)?)
    }

    /// The smallest control at a point of the picture.
    pub fn at(&self, x: i32, y: i32) -> Option<&Control> {
        self.at_screen(self.picture.as_ref()?.to_screen(x, y)?)
    }

    /// The smallest control at a point of the whole screen.
    pub fn at_screen(&self, (x, y): (i32, i32)) -> Option<&Control> {
        let has = |c: &&Control| (c.rect.left..c.rect.right).contains(&x) && (c.rect.top..c.rect.bottom).contains(&y);
        self.controls.iter().filter(has).min_by_key(|c| i64::from(c.rect.width()) * i64::from(c.rect.height()))
    }

    /// The control Claude means by a number and a name. When they disagree the name is right: it's copied, while
    /// numbers get mixed up. Err holds what to tell Claude.
    pub fn meant(&self, number: usize, name: &str) -> Result<usize, String> {
        let wanted = plain(name);
        let numbered = self.control(number).map(|control| plain(&control.name));
        if numbered.as_ref() == Some(&wanted) {
            return Ok(number);
        }
        if let [only] = self.called(name)[..] {
            return Ok(only);
        }
        match numbered {
            // Long names get shortened, and some fields have none.
            Some(numbered) if numbered.is_empty() || (wanted.len() > 2 && numbered.starts_with(&wanted)) => Ok(number),
            Some(numbered) if numbered.len() > 2 && wanted.starts_with(&numbered) => Ok(number),
            Some(_) => Err(format!("control {number} is \"{}\", not \"{name}\"", self.controls[number - 1].name)),
            None => Err(format!("there's no control {number}, and not exactly one called \"{name}\"")),
        }
    }

    /// Whether it's still the same window with the same things in it, whatever is typed or chosen there.
    pub fn lists_the_same(&self, other: &Self) -> bool {
        let same = |(one, two): (&Control, &Control)| one.role == two.role && one.name == two.name;
        (&self.app, &self.title, self.controls.len()) == (&other.app, &other.title, other.controls.len())
            && self.controls.iter().zip(&other.controls).all(same)
    }

    /// The numbers of those with exactly this name. What only says so counts if there's nothing else.
    pub fn called(&self, name: &str) -> Vec<usize> {
        let wanted = plain(name);
        let mut same = (1..=self.controls.len()).filter(|n| plain(&self.controls[n - 1].name) == wanted).collect::<Vec<_>>();
        if same.len() > 1 {
            same.retain(|n| self.controls[n - 1].role != Role::Text);
        }
        same
    }

    /// Whether this can be read anywhere in the window. What's typed in a field is no answer to anything.
    pub fn says(&self, text: &str) -> bool {
        let simple = |text: &str| one_line(text).to_lowercase();
        let wanted = simple(text);
        let shown = |control: &Control| {
            simple(&control.name).contains(&wanted) || control.role != Role::Edit && simple(&control.value).contains(&wanted)
        };
        simple(&self.title).contains(&wanted) || self.controls.iter().any(shown)
    }

    pub fn describe(&self) -> String {
        let mut out = self.drawing.clone();
        if self.off_limits {
            out.push_str("The window in front is off limits: you can't see or use it. Switch to another window, or stop.\n");
            return out;
        }
        let here = self.monitors.on(Some(&self.monitors.front));
        _ = writeln!(out, "In front: \"{}\" ({}){here}", one_line(&self.title), self.app);
        if self.frozen {
            out.push_str("This app isn't responding, so it takes no clicks or keys right now. Wait first: it may only be busy. Closing it would lose what isn't saved in it.\n");
        }
        for (index, control) in self.controls.iter().enumerate() {
            _ = write!(out, "[{}] {} \"{}\"", index + 1, control.role.word(), control.name);
            if !control.value.is_empty() {
                _ = write!(out, " = \"{}\"", control.value);
            }
            out.push_str(if control.focused { " (has the keyboard)\n" } else { "\n" });
        }
        if self.controls.is_empty() && self.picture.is_some() {
            out.push_str("(no controls found; go by the picture)\n");
        } else if self.controls.is_empty() {
            out.push_str("(no controls found; use look to get a picture)\n");
        } else if !self.controls.iter().any(|control| control.focused) {
            out.push_str("Nothing in the list has the keyboard, so typing may go nowhere: click a field first.\n");
        }
        if self.windows.len() > 1 || self.monitors.all.len() > 1 && !self.windows.is_empty() {
            out.push_str("Open windows:");
            for (index, title) in self.windows.iter().enumerate() {
                let there = self.monitors.on(self.monitors.windows.get(index));
                _ = write!(out, " W{} \"{}\"{there}", index + 1, one_line(title));
            }
            out.push('\n');
        }
        out.push_str(&self.monitors.describe());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_go_where_they_are_put() {
        let area = Rect { left: 1000, top: 0, right: 2000, bottom: 800 };
        let monitor = Monitor { area, room: Rect { bottom: 750, ..area }, is_main: false, percent: 100 };
        let side = |across, down, percent| monitor.part(Room::Side { across, down, percent }).unwrap();
        assert_eq!(side(-1, 0, 50), Rect { left: 1000, top: 0, right: 1500, bottom: 750 });
        assert_eq!(side(1, 0, 30), Rect { left: 1700, top: 0, right: 2000, bottom: 750 });
        assert_eq!(side(0, 1, 40), Rect { left: 1000, top: 450, right: 2000, bottom: 750 });
        assert_eq!(side(1, -1, 50), Rect { left: 1500, top: 0, right: 2000, bottom: 375 });
        assert_eq!(side(0, 0, 80), Rect { left: 1100, top: 75, right: 1900, bottom: 675 });
        let between = monitor.part(Room::Between((500, 790), (100, 20))).unwrap();
        assert_eq!(between, Rect { left: 1100, top: 20, right: 1500, bottom: 750 }, "never under the taskbar");
        assert_eq!(monitor.part(Room::Same), None);
    }

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1000, bottom: 800 };

    fn control(role: Role, name: &str, left: i32) -> Control {
        let rect = Rect { left, top: 10, right: left + 50, bottom: 30 };
        Control { role, name: name.into(), value: String::new(), rect, focused: false, source: 0 }
    }

    fn monitor(left: i32, top: i32, width: i32, height: i32) -> Monitor {
        let area = Rect { left, top, right: left + width, bottom: top + height };
        Monitor { area, room: Rect { bottom: area.bottom - 40, ..area }, is_main: (left, top) == (0, 0), percent: 100 }
    }

    #[test]
    fn windows_keep_their_place_on_another_monitor() {
        let (main, small) = (monitor(0, 0, 1920, 1080), monitor(-1280, 100, 1280, 720));
        let window = |left, top, right, bottom| Rect { left, top, right, bottom };
        assert_eq!(small.moved(window(0, 0, 640, 400), &main), window(-1280, 100, -640, 500), "in the corner");
        assert_eq!(small.moved(window(1280, 640, 1920, 1040), &main), window(-640, 380, 0, 780), "in the other corner");
        assert_eq!(small.moved(window(640, 320, 1280, 720), &main), window(-960, 240, -320, 640), "in the middle");
        assert_eq!(small.moved(window(0, 0, 1920, 1040), &main), small.room, "as large as there's room for");
        assert_eq!(small.moved(window(-300, -50, 340, 350), &main).left, -1280, "all of it in sight");
        let sharp = Monitor { percent: 200, ..monitor(1920, 0, 3840, 2160) };
        assert_eq!(sharp.moved(window(0, 0, 640, 400), &main), window(1920, 0, 3200, 800), "looks as large as before");
        assert_eq!(main.moved(sharp.moved(window(0, 0, 640, 400), &main), &sharp), window(0, 0, 640, 400), "and back");
    }

    #[test]
    fn only_several_monitors_are_mentioned() {
        let mut seen = Observation { title: "Page".into(), app: "a.exe".into(), ..Observation::default() };
        seen.windows = vec!["Page".into(), "Notes".into()];
        seen.monitors = Monitors { all: vec![monitor(0, 0, 1920, 1080)], windows: vec![0, 0], ..Monitors::default() };
        let alone = Observation { monitors: Monitors::default(), ..seen.clone() }.describe();
        assert_eq!(seen.describe(), alone);
        assert!(seen.monitors.get(2).is_err() && seen.monitors.other().is_none());

        seen.monitors.all.extend([monitor(-1280, 0, 1280, 720), monitor(0, -1080, 1920, 1080)]);
        seen.monitors.windows = vec![1, 0];
        seen.monitors.front = 1;
        let text = seen.describe();
        assert!(text.contains("In front: \"Page\" (a.exe) on M2\n"), "{text}");
        assert!(text.contains("W1 \"Page\" on M2 W2 \"Notes\" on M1\n"), "{text}");
        let monitors = "M1 1920x1080, the main one; M2 1280x720, left of M1; M3 1920x1080, above M1. The user is on M1.";
        assert!(text.contains(monitors), "{text}");
        assert_eq!(seen.monitors.other(), Some(&seen.monitors.all[1]));
        assert_eq!(seen.monitors.get(3), Ok(&seen.monitors.all[2]));
        assert!(seen.monitors.get(4).is_err() && seen.monitors.get(0).is_err());
    }

    #[test]
    fn leaves_out_what_cannot_be_used() {
        let kept = tidy(
            vec![
                control(Role::Button, "Save", 0),
                control(Role::Text, "Save", 5),
                control(Role::Button, "", 100),
                control(Role::Button, "\u{E8BB}", 100),
                control(Role::Edit, "", 200),
                control(Role::Button, "Off the screen", 5000),
                control(Role::Button, "Save", 300),
            ],
            SCREEN,
        );
        let left = kept.iter().map(|c| (c.role, c.rect.left)).collect::<Vec<_>>();
        assert_eq!(left, [(Role::Button, 0), (Role::Edit, 200), (Role::Button, 300)]);
    }

    #[test]
    fn huge_windows_are_cut_short() {
        let many = (0..900).map(|i| control(if i % 2 == 0 { Role::Item } else { Role::Text }, &format!("row {i}"), i)).collect();
        assert_eq!(tidy(many, Rect { right: 9000, ..SCREEN }).len(), MOST_PRESSABLE + MOST_TEXT);
        let kept = tidy(vec![control(Role::Item, &"é".repeat(500), 0)], SCREEN);
        assert_eq!(kept[0].name.chars().count(), LONGEST_NAME + 1);
    }

    #[test]
    fn describes_the_window_briefly() {
        let mut field = control(Role::Edit, "Subject", 100);
        field.value = "Hi\nthere".into();
        field.focused = true;
        let seen = Observation {
            app: "mail.exe".into(),
            title: "New mail".into(),
            controls: tidy(vec![control(Role::Button, "Send", 0), field], SCREEN),
            windows: vec!["New mail".into(), "Notes".into()],
            ..Observation::default()
        };
        assert_eq!(
            seen.describe(),
            "In front: \"New mail\" (mail.exe)\n[1] button \"Send\"\n[2] field \"Subject\" = \"Hi\\nthere\" (has the keyboard)\n\
             Open windows: W1 \"New mail\" W2 \"Notes\"\n"
        );
        let mut elsewhere = seen.clone();
        elsewhere.controls[1].focused = false;
        assert!(elsewhere.describe().contains("Nothing in the list has the keyboard"));
        assert_eq!(seen.control(2).map(|c| c.name.as_str()), Some("Subject"));
        assert_eq!(seen.control(0), None);
        assert_eq!(seen.control(3), None);
    }

    /// Claude has to see where lines end, and what's last, to know whether its typing worked.
    #[test]
    fn a_long_field_keeps_its_lines_and_its_end() {
        let mut field = control(Role::Edit, "Text", 0);
        field.value = format!("Shopping\r\n- rice\r\r\n{}\n- coffee\n", "word ".repeat(200));
        let value = tidy(vec![field], SCREEN)[0].value.clone();
        assert!(value.starts_with(r"Shopping\n- rice\n\nword word"), "{value}");
        assert!(value.ends_with(r"word \n- coffee\n"), "{value}");
        assert!(value.contains(" […] "), "{value}");
        assert!(value.chars().count() <= LONGEST_VALUE + 20, "{value}");
    }

    #[test]
    fn a_path_in_a_field_is_not_a_line_break() {
        let mut field = control(Role::Edit, "Path", 0);
        field.value = r"C:\new".into();
        assert_eq!(tidy(vec![field], SCREEN)[0].value, r"C:\\new");
    }

    #[test]
    fn an_off_limits_window_gives_nothing_away() {
        let seen =
            Observation { title: "My vault".into(), app: "bitwarden.exe".into(), off_limits: true, ..Observation::default() };
        assert!(!seen.describe().contains("vault") && !seen.describe().contains("bitwarden"));
    }

    #[test]
    fn a_window_with_only_a_frame_is_bare() {
        let window = |count: i32| Observation {
            controls: (0..count).map(|i| control(Role::Button, "x", i * 60)).chain([control(Role::Text, "t", 0)]).collect(),
            ..Observation::default()
        };
        assert!(window(0).is_bare() && window(4).is_bare());
        assert!(!window(12).is_bare());
        let mut with_menus = window(3);
        with_menus.controls.extend((0..9).map(|i| control(Role::Menu, "File", i * 60)));
        assert!(with_menus.is_bare(), "menus say nothing about what's in the window");
        assert!(!Observation { off_limits: true, ..window(0) }.is_bare());
    }

    #[test]
    fn picture_points_land_in_the_right_place() {
        let area = Rect { left: -1920, top: 100, right: 0, bottom: 1180 };
        let picture = Picture { width: 1280, height: 720, area, ..Picture::default() };
        assert_eq!(picture.to_screen(0, 0), Some((-1920, 100)));
        assert_eq!(picture.to_screen(640, 360), Some((-960, 640)));
        assert_eq!(picture.to_screen(1280, 0), None);
        assert_eq!(picture.to_screen(-1, 5), None);
    }
}
