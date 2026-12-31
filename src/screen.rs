//! What's on the screen, as Claude is told about it.

use std::fmt::Write;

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
pub struct Observation {
    pub app: String,
    pub title: String,
    pub controls: Vec<Control>,
    /// Titles of the open windows, front to back.
    pub windows: Vec<String>,
    pub picture: Option<Picture>,
    /// Another from a moment earlier, if the screen keeps changing, so that Claude can see how.
    pub earlier: Option<Picture>,
    /// How much room there is to draw, and what's drawn already.
    pub drawing: String,
    /// The window in front is one Kitesurf doesn't look at.
    pub off_limits: bool,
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
        let (x, y) = self.picture.as_ref()?.to_screen(x, y)?;
        let has = |c: &&Control| (c.rect.left..c.rect.right).contains(&x) && (c.rect.top..c.rect.bottom).contains(&y);
        self.controls.iter().filter(has).min_by_key(|c| i64::from(c.rect.width()) * i64::from(c.rect.height()))
    }

    /// The control Claude means by a number and a name. When they disagree the name is right: it's copied, while
    /// numbers get mixed up. Err holds what to tell Claude.
    pub fn meant(&self, number: usize, name: &str) -> Result<usize, String> {
        let plain = |text: &str| text.trim().trim_end_matches('…').to_lowercase();
        let wanted = plain(name);
        let numbered = self.control(number).map(|control| plain(&control.name));
        if numbered.as_ref() == Some(&wanted) {
            return Ok(number);
        }
        let mut same = (1..=self.controls.len()).filter(|n| plain(&self.controls[n - 1].name) == wanted).collect::<Vec<_>>();
        if same.len() > 1 {
            same.retain(|n| self.controls[n - 1].role != Role::Text);
        }
        if let [only] = same[..] {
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

    pub fn describe(&self) -> String {
        let mut out = self.drawing.clone();
        if self.off_limits {
            out.push_str("The window in front is off limits: you can't see or use it. Switch to another window, or stop.\n");
            return out;
        }
        _ = writeln!(out, "In front: \"{}\" ({})", one_line(&self.title), self.app);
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
        if self.windows.len() > 1 {
            out.push_str("Open windows:");
            for (index, title) in self.windows.iter().enumerate() {
                _ = write!(out, " W{} \"{}\"", index + 1, one_line(title));
            }
            out.push('\n');
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1000, bottom: 800 };

    fn control(role: Role, name: &str, left: i32) -> Control {
        let rect = Rect { left, top: 10, right: left + 50, bottom: 30 };
        Control { role, name: name.into(), value: String::new(), rect, focused: false, source: 0 }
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
