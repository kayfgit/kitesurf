//! Drawings on the screen: what Claude can draw, and how it changes. Everything drawn keeps its name and its
//! exact places, so "a little bigger" is a sum done here, and nothing has to be drawn again.

use std::fmt::{self, Write};
use std::sync::Arc;

use crate::screen::Rect;

mod touch;
pub use touch::{Edit, Grip, Handle, Handles, Hold, TOUCH, called, part, whole};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Red, green, blue and how solid it is, from 0 to 1.
pub type Color = [f32; 4];

const WHITE: Color = [0.96, 0.96, 0.96, 1.0];

/// Clear on any background, and easy to tell apart.
const COLORS: &[(&str, u32)] = &[
    ("white", 0xF5F5F5),
    ("black", 0x000000),
    ("gray", 0x8A8A8A),
    ("grey", 0x8A8A8A),
    ("red", 0xFF453A),
    ("orange", 0xFF9F0A),
    ("yellow", 0xFFD60A),
    ("green", 0x32D74B),
    ("cyan", 0x64D2FF),
    ("blue", 0x0A84FF),
    ("purple", 0xBF5AF2),
    ("pink", 0xFF6482),
    ("brown", 0x9C6B3F),
    ("darkbrown", 0x5C3A1E),
    ("lightbrown", 0xC69C6D),
    ("darkorange", 0xD9730D),
    ("lightyellow", 0xFFF3A3),
    ("lightpink", 0xFFC2D1),
    ("peach", 0xFFCBA4),
    ("lightblue", 0xA8DCFF),
    ("skyblue", 0x87CEEB),
    ("darkblue", 0x0B3D91),
    ("navy", 0x12204A),
    ("teal", 0x1F8A8A),
    ("turquoise", 0x40E0D0),
    ("lightgreen", 0x9BE89B),
    ("darkgreen", 0x1E6B34),
    ("lime", 0xA6F03A),
    ("darkred", 0x8B1E1E),
    ("maroon", 0x6E1423),
    ("gold", 0xF2B91D),
    ("beige", 0xF0E2C4),
    ("cream", 0xFFF4D6),
    ("tan", 0xD2B48C),
    ("violet", 0x8F6BF2),
    ("magenta", 0xF23DC8),
    ("silver", 0xC4C4C8),
    ("lightgray", 0xD0D0D0),
    ("lightgrey", 0xD0D0D0),
    ("darkgray", 0x444444),
    ("darkgrey", 0x444444),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Line,
    /// Smooth, through every point.
    Curve,
    /// Straight sides, closed.
    Shape,
    /// Smooth and closed.
    Blob,
    /// Two opposite corners.
    Rect,
    /// In the box between two corners.
    Oval,
    /// Its head is at the last point.
    Arrow,
    /// Around its point.
    Text(String),
    /// A real picture, as large as fits between two opposite corners.
    Image(Art),
}

/// Where a picture comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Art {
    /// On this PC.
    File(String),
    /// Two corners of a part of the picture Claude was sent.
    Cut(Point, Point),
    /// What was copied last.
    Clipboard,
    Ready(Image),
}

/// Blue, green, red and how solid, already multiplied by the last, row after row.
#[derive(Clone)]
pub struct Image {
    pub width: i32,
    pub height: i32,
    pub pixels: Arc<Vec<u8>>,
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels)
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "{}x{}", self.width, self.height)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// A group is everything that starts with the same word and a dot, such as "house.roof".
    pub name: String,
    pub kind: Kind,
    pub points: Vec<Point>,
    /// In degrees, for the kinds that are described by their box.
    pub angle: f32,
    pub color: Color,
    pub fill: Option<Color>,
    /// How thick the line is, or how tall the letters are.
    pub size: f32,
}

/// Where something new goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// True for points on the picture Claude was sent, instead of on the screen.
    Points(Vec<(Point, bool)>),
    /// At a control from the list, by its number and name.
    Around(usize, Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub name: String,
    pub kind: Kind,
    pub place: Place,
    pub angle: f32,
    pub color: Color,
    pub fill: Option<Color>,
    pub size: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Draw(Draft),
    Scale(String, f32),
    Move(String, f32, f32),
    /// Its middle goes here, or as near as fits on the screen.
    MoveTo(String, Point),
    Turn(String, f32),
    /// The inside, or the line of what has no inside.
    Color(String, Color),
    Outline(String, Color),
    Fill(String, Option<Color>),
    Erase(String),
}

impl Change {
    /// For the person.
    pub fn summary(&self) -> String {
        let group = |name: &String| if is_all(name) { "the drawing".into() } else { name.replace(['.', '_'], " ") };
        match self {
            Self::Draw(draft) => match &draft.kind {
                Kind::Text(_) => "Write on the screen".into(),
                Kind::Image(_) => "Show a picture".into(),
                _ => format!("Draw {}", group(&draft.name)),
            },
            Self::Scale(name, by) => format!("Make {} {}", group(name), if *by < 1.0 { "smaller" } else { "bigger" }),
            Self::Move(name, ..) | Self::MoveTo(name, _) => format!("Move {}", group(name)),
            Self::Turn(name, _) => format!("Turn {}", group(name)),
            Self::Color(name, _) | Self::Outline(name, _) | Self::Fill(name, _) => format!("Color {}", group(name)),
            Self::Erase(name) => format!("Erase {}", group(name)),
        }
    }
}

impl Change {
    /// What's happening, in a few calm words. The eight rays of a sun all say "Drawing the sun".
    pub fn simply(&self) -> String {
        let thing = |name: &String| {
            let whole = name.split('.').next().unwrap_or_default().trim_end_matches(|c: char| c.is_ascii_digit());
            let whole = whole.replace(['_', '-'], " ");
            if is_all(name) || whole.trim().is_empty() { "the drawing".into() } else { format!("the {}", whole.trim()) }
        };
        match self {
            Self::Draw(draft) if draft.name.split('.').next() == Some("tip") => "Showing you where".into(),
            Self::Draw(draft) if matches!(draft.kind, Kind::Text(_)) => "Writing on the screen".into(),
            Self::Draw(draft) if matches!(draft.kind, Kind::Image(_)) => "Showing you a picture".into(),
            Self::Draw(draft) => format!("Drawing {}", thing(&draft.name)).replace(" the drawing", ""),
            Self::Scale(name, by) => format!("Making {} {}", thing(name), if *by < 1.0 { "smaller" } else { "bigger" }),
            Self::Move(name, ..) | Self::MoveTo(name, _) => format!("Moving {}", thing(name)),
            Self::Turn(name, _) => format!("Turning {}", thing(name)),
            Self::Color(name, _) | Self::Outline(name, _) | Self::Fill(name, _) => format!("Coloring {}", thing(name)),
            Self::Erase(name) => format!("Erasing {}", thing(name)),
        }
    }
}

fn is_all(name: &str) -> bool {
    matches!(name, "all" | "everything" | "*")
}

// ---- Reading what Claude writes ----

/// Whether a line starting with this word is about drawing.
pub fn is_verb(verb: &str) -> bool {
    matches!(verb, "draw" | "scale" | "move" | "turn" | "color" | "outline" | "fill" | "erase")
}

pub fn parse(verb: &str, argument: &str) -> Option<Change> {
    // In the name of a file, \ is no sign for what comes after it.
    let is_image = verb == "draw" && argument.split_whitespace().nth(1).is_some_and(is_image);
    let words = if is_image { words(&argument.replace('\\', "/")) } else { words(argument) };
    let mut words = words.iter().map(String::as_str);
    let name = words.next()?.trim_end_matches(':').to_lowercase();
    let number = |word: Option<&str>| word?.trim_end_matches(['x', '°']).parse::<f32>().ok().filter(|n| n.is_finite());
    Some(match verb {
        "draw" => Change::Draw(draft(name, words)?),
        "scale" => Change::Scale(name, number(words.next()).filter(|by| *by > 0.0)?.clamp(0.05, 20.0)),
        "move" => match words.next()? {
            "to" => Change::MoveTo(name, point(words.next()?)?),
            by => point(by).map(|by| Change::Move(name, by.x, by.y))?,
        },
        "turn" => Change::Turn(name, number(words.next())?),
        "color" => match words.next()? {
            part @ ("fill" | "outline") => return parse(part, &format!("{name} {}", words.next()?)),
            word => Change::Color(name, color(word)?),
        },
        "outline" => Change::Outline(name, color(words.next()?)?),
        "fill" => Change::Fill(name, fill(words.next()?)?),
        "erase" => Change::Erase(name),
        _ => return None,
    })
}

fn is_image(word: &str) -> bool {
    matches!(word.to_lowercase().as_str(), "image" | "picture" | "photo")
}

fn draft<'a>(name: String, mut words: impl Iterator<Item = &'a str>) -> Option<Draft> {
    let word = words.next()?.to_lowercase();
    let kind = match word.as_str() {
        "line" | "pen" => Kind::Line,
        "curve" => Kind::Curve,
        "shape" | "polygon" | "triangle" => Kind::Shape,
        "blob" => Kind::Blob,
        "rect" | "box" | "square" => Kind::Rect,
        "circle" | "oval" | "ellipse" => Kind::Oval,
        "arrow" => Kind::Arrow,
        "text" => Kind::Text(String::new()),
        word if is_image(word) => Kind::Image(Art::File(String::new())),
        _ => return None,
    };
    let mut draft = Draft { name, kind, place: Place::Points(Vec::new()), angle: 0.0, color: WHITE, fill: None, size: None };
    let (mut points, mut radius) = (Vec::new(), None);
    while let Some(word) = words.next() {
        if let Some(said) = word.strip_prefix('"') {
            match (&mut draft.kind, &mut draft.place) {
                (_, Place::Around(_, name @ None)) => *name = Some(said.into()),
                (Kind::Text(text) | Kind::Image(Art::File(text)), _) => *text = said.into(),
                _ => return None,
            }
        } else if let Some(at) = word.strip_prefix('p').and_then(point) {
            points.push((at, true));
        } else if let Some(at) = point(word) {
            points.push((at, false));
        } else if let Ok(number) = word.parse::<f32>() {
            radius = Some(number.abs());
        } else {
            match word {
                "clipboard" if matches!(draft.kind, Kind::Image(_)) => draft.kind = Kind::Image(Art::Clipboard),
                "fill" => draft.fill = fill(words.next()?)?,
                "size" => draft.size = Some(words.next()?.parse::<f32>().ok()?.clamp(1.0, 600.0)),
                "turned" => draft.angle = words.next()?.parse().ok()?,
                "around" | "at" => {
                    let number = words.next()?.trim_matches(['[', ']', '#']).parse().ok()?;
                    draft.place = Place::Around(number, None);
                }
                // Words that say what comes next, which is clear without them.
                "color" | "outline" | "radius" | "to" | "from" => {}
                word => draft.color = color(word)?,
            }
        }
    }
    if let (Kind::Oval, [(middle, on_picture)], Some(radius)) = (&draft.kind, points.as_slice(), radius) {
        let corner = |by: f32| (Point { x: middle.x + by, y: middle.y + by }, *on_picture);
        points = vec![corner(-radius), corner(radius)];
    }
    if matches!(draft.kind, Kind::Image(_)) {
        // The ones on the picture say what to cut out of it.
        let cut = points.iter().filter(|(_, on_picture)| *on_picture).map(|(p, _)| *p).collect::<Vec<_>>();
        points.retain(|(_, on_picture)| !on_picture);
        match cut[..] {
            [] => {}
            [a, b] => draft.kind = Kind::Image(Art::Cut(a, b)),
            _ => return None,
        }
    }
    let fewest = match &draft.kind {
        Kind::Text(text) | Kind::Image(Art::File(text)) if text.is_empty() => return None,
        Kind::Text(_) => 1,
        Kind::Shape | Kind::Blob => 3,
        _ => 2,
    };
    if let Place::Points(place) = &mut draft.place {
        if points.len() < fewest
            || (matches!(draft.kind, Kind::Rect | Kind::Oval | Kind::Text(_) | Kind::Image(_)) && points.len() > fewest)
        {
            return None;
        }
        *place = points;
    }
    Some(draft)
}

/// Splits at spaces, except in quotes; those keep their first quote, as a sign. "10, 20" is one word.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::<String>::new();
    let mut rest = line.trim();
    while !rest.is_empty() {
        if let Some(quoted) = rest.strip_prefix('"') {
            let (mut text, mut end, mut escaped) = (String::from('"'), quoted.len(), false);
            for (index, c) in quoted.char_indices() {
                match c {
                    'n' if escaped => text.push('\n'),
                    '\\' if !escaped => {
                        escaped = true;
                        continue;
                    }
                    '"' if !escaped => {
                        end = index + 1;
                        break;
                    }
                    c => text.push(c),
                }
                escaped = false;
            }
            words.push(text);
            rest = quoted[end..].trim_start();
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == '"').unwrap_or(rest.len());
            let (word, after) = rest.split_at(end);
            match words.last_mut() {
                Some(last) if last.ends_with(',') && !last.starts_with('"') => last.push_str(word),
                _ => words.push(word.into()),
            }
            rest = after.trim_start();
        }
    }
    words
}

fn point(word: &str) -> Option<Point> {
    let (x, y) = word.trim_matches(['(', ')', ';']).split_once(',')?;
    let number = |text: &str| text.trim_start_matches('+').parse::<f32>().ok().filter(|n| n.abs() < 100_000.0);
    Some(Point { x: number(x)?, y: number(y)? })
}

/// None for a color that isn't known, and `Some(None)` for no color at all.
fn fill(word: &str) -> Option<Option<Color>> {
    if matches!(word, "none" | "transparent") { Some(None) } else { color(word).map(Some) }
}

pub fn color(word: &str) -> Option<Color> {
    let word = word.trim_end_matches(',').to_lowercase();
    let known = COLORS.iter().find(|(name, _)| *name == word).map(|(_, rgb)| *rgb);
    let rgb = known.or_else(|| {
        let digits = word.strip_prefix('#')?;
        let long = if digits.len() == 3 { digits.chars().flat_map(|c| [c, c]).collect() } else { digits.to_owned() };
        (long.len() == 6).then(|| u32::from_str_radix(&long, 16).ok())?
    })?;
    let part = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    Some([part(16), part(8), part(0), 1.0])
}

/// Too dark to be seen on something dark.
pub fn is_dark([r, g, b, _]: Color) -> bool {
    r * 0.3 + g * 0.59 + b * 0.11 < 0.2
}

fn color_name([r, g, b, _]: Color) -> String {
    let byte = |part: f32| (part * 255.0).round() as u32;
    let rgb = byte(r) << 16 | byte(g) << 8 | byte(b);
    COLORS.iter().find(|(_, known)| *known == rgb).map_or_else(|| format!("#{rgb:06x}"), |(name, _)| (*name).into())
}

// ---- Shapes ----

/// A box, from its smallest to its largest corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub from: Point,
    pub to: Point,
}

impl Bounds {
    fn around(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        points.into_iter().fold(None, |bounds: Option<Self>, p| {
            let Self { from, to } = bounds.unwrap_or(Self { from: p, to: p });
            Some(Self {
                from: Point { x: from.x.min(p.x), y: from.y.min(p.y) },
                to: Point { x: to.x.max(p.x), y: to.y.max(p.y) },
            })
        })
    }
    pub fn union(self, other: Self) -> Self {
        Self::around([self.from, self.to, other.from, other.to]).unwrap_or(self)
    }
    pub fn grown(self, by: f32) -> Self {
        let (from, to) = (self.from, self.to);
        Self { from: Point { x: from.x - by, y: from.y - by }, to: Point { x: to.x + by, y: to.y + by } }
    }
    pub fn contains(&self, p: Point) -> bool {
        (self.from.x..=self.to.x).contains(&p.x) && (self.from.y..=self.to.y).contains(&p.y)
    }
    fn touches(&self, other: Self) -> bool {
        self.from.x <= other.to.x && other.from.x <= self.to.x && self.from.y <= other.to.y && other.from.y <= self.to.y
    }
    /// In whole pixels.
    fn outside(&self) -> Rect {
        let (left, top) = (self.from.x.floor() as i32, self.from.y.floor() as i32);
        Rect { left, top, right: self.to.x.ceil() as i32, bottom: self.to.y.ceil() as i32 }
    }
    fn middle(&self) -> Point {
        Point { x: (self.from.x + self.to.x) / 2.0, y: (self.from.y + self.to.y) / 2.0 }
    }
    fn size(&self) -> (f32, f32) {
        (self.to.x - self.from.x, self.to.y - self.from.y)
    }
}

fn turned(p: Point, around: Point, degrees: f32) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (x, y) = (p.x - around.x, p.y - around.y);
    Point { x: around.x + x * cos - y * sin, y: around.y + x * sin + y * cos }
}

/// A smooth line through all points.
fn smooth(points: &[Point], closed: bool) -> Vec<Point> {
    const STEPS: usize = 12;
    let count = points.len() as isize;
    let at = |i: isize| points[if closed { i.rem_euclid(count) } else { i.clamp(0, count - 1) } as usize];
    let parts = if closed { count } else { count - 1 };
    let mut out = vec![at(0)];
    for i in 0..parts {
        let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for step in 1..=STEPS {
            let t = step as f32 / STEPS as f32;
            let mix = |a: f32, b: f32, c: f32, d: f32| {
                let (t2, t3) = (t * t, t * t * t);
                0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            out.push(Point { x: mix(a.x, b.x, c.x, d.x), y: mix(a.y, b.y, c.y, d.y) });
        }
    }
    out
}

/// About as wide as a letter is, for its height.
const LETTER: f32 = 0.54;
pub const LINE_HEIGHT: f32 = 1.3;

impl Shape {
    /// The lines a pen would follow. Text has none.
    pub fn outlines(&self) -> Vec<Vec<Point>> {
        let closed = |mut points: Vec<Point>| {
            points.extend(points.first().copied());
            points
        };
        match (&self.kind, self.points.as_slice()) {
            (Kind::Line, points) => vec![points.to_vec()],
            (Kind::Curve, points) => vec![smooth(points, false)],
            (Kind::Shape, points) => vec![closed(points.to_vec())],
            (Kind::Blob, points) => vec![smooth(points, true)],
            (Kind::Rect | Kind::Image(_), &[a, b]) => {
                let middle = self.middle();
                let corners = [a, Point { x: b.x, y: a.y }, b, Point { x: a.x, y: b.y }];
                vec![closed(corners.map(|corner| turned(corner, middle, self.angle)).to_vec())]
            }
            (Kind::Oval, &[a, b]) => {
                const SIDES: usize = 64;
                let middle = self.middle();
                let (wide, tall) = ((b.x - a.x) / 2.0, (b.y - a.y) / 2.0);
                let around = (0..SIDES).map(|side| {
                    // From the top, the way people draw one.
                    let turn = side as f32 / SIDES as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
                    turned(Point { x: middle.x + wide * turn.cos(), y: middle.y + tall * turn.sin() }, middle, self.angle)
                });
                vec![closed(around.collect())]
            }
            (Kind::Arrow, points) => {
                let mut lines = vec![points.to_vec()];
                if let [.., before, tip] = points {
                    let length = (tip.x - before.x).hypot(tip.y - before.y).max(1.0);
                    let reach = (self.size * 4.5).min(length * 0.6) / length;
                    let back = Point { x: tip.x + (before.x - tip.x) * reach, y: tip.y + (before.y - tip.y) * reach };
                    lines.push(vec![turned(back, *tip, 32.0), *tip, turned(back, *tip, -32.0)]);
                }
                lines
            }
            _ => Vec::new(),
        }
    }

    fn middle(&self) -> Point {
        Bounds::around(self.points.iter().copied()).map_or_else(Point::default, |bounds| bounds.middle())
    }

    /// Without the thickness of its line.
    pub fn bounds(&self) -> Bounds {
        let middle = self.middle();
        if let Kind::Text(text) = &self.kind {
            let letters = text.lines().map(|line| line.chars().count()).max().unwrap_or(0) as f32;
            let (wide, tall) = (letters * self.size * LETTER / 2.0, text.lines().count() as f32 * self.size * LINE_HEIGHT / 2.0);
            let corners = [(-wide, -tall), (wide, -tall), (wide, tall), (-wide, tall)];
            let corners = corners.map(|(x, y)| turned(Point { x: middle.x + x, y: middle.y + y }, middle, self.angle));
            return Bounds::around(corners).expect("four corners");
        }
        Bounds::around(self.outlines().into_iter().flatten()).unwrap_or(Bounds { from: middle, to: middle })
    }

    fn margin(&self) -> f32 {
        // Text can be wider than it was guessed to be, and may have a card.
        if let Kind::Text(text) = &self.kind {
            self.size * (1.0 + text.len().min(60) as f32 * 0.12)
        } else {
            self.size + TOUCH + 2.0
        }
    }

    fn in_group(&self, group: &str) -> bool {
        is_all(group) || self.name.strip_prefix(group).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    }

    /// The same line Claude would write to draw it as it is now.
    fn describe(&self) -> String {
        let (word, text) = match &self.kind {
            Kind::Line => ("line", None),
            Kind::Curve => ("curve", None),
            Kind::Shape => ("shape", None),
            Kind::Blob => ("blob", None),
            Kind::Rect => ("rect", None),
            Kind::Oval => ("oval", None),
            Kind::Arrow => ("arrow", None),
            Kind::Text(text) => ("text", Some(text)),
            Kind::Image(_) => ("image", None),
        };
        let mut out = format!("draw {} {word}", self.name);
        for point in &self.points {
            _ = write!(out, " {:.0},{:.0}", point.x, point.y);
        }
        if let Some(text) = text {
            _ = write!(out, " \"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"));
        }
        if matches!(self.kind, Kind::Image(_)) {
            return out;
        }
        _ = write!(out, " {}", color_name(self.color));
        if let Some(fill) = self.fill {
            _ = write!(out, " fill {}", color_name(fill));
        }
        _ = write!(out, " size {:.0}", self.size);
        if self.angle.rem_euclid(360.0).round() != 0.0 {
            _ = write!(out, " turned {:.0}", self.angle.rem_euclid(360.0));
        }
        out
    }
}

// ---- The drawing, over time ----

/// How long a change takes, in seconds.
const CHANGE: f64 = 0.35;
const FADE: f64 = 0.2;
/// Pixels a second, so that it looks like a quick hand.
const PEN_SPEED: f64 = 2600.0;

struct Live {
    shape: Shape,
    /// How far it was turned since it was drawn, in degrees.
    turn: f32,
    /// What it looked like before the last change, and when that was.
    before: Shape,
    changed: f64,
    /// When the pen starts, and for how long it draws.
    begins: f64,
    lasts: f64,
    erased: Option<f64>,
}

impl Live {
    /// Something that isn't being drawn anymore. It still needs its shape.
    fn done(turn: f32) -> Self {
        let shape =
            Shape { name: String::new(), kind: Kind::Line, points: Vec::new(), angle: 0.0, color: WHITE, fill: None, size: 1.0 };
        Self { before: shape.clone(), shape, turn, changed: f64::MIN, begins: f64::MIN, lasts: FADE, erased: None }
    }

    fn is_moving(&self, now: f64) -> bool {
        self.erased.is_some() || now < self.begins + self.lasts || now < self.changed + CHANGE
    }

    /// Somewhere between before and after.
    fn look(&self, now: f64) -> Shape {
        let part = ((now - self.changed) / CHANGE).clamp(0.0, 1.0) as f32;
        if part >= 1.0 {
            return self.shape.clone();
        }
        let part = 1.0 - (1.0 - part).powi(3);
        let mix = |a: f32, b: f32| a + (b - a) * part;
        let colors = |a: Color, b: Color| [0, 1, 2, 3].map(|i| mix(a[i], b[i]));
        let (from, to) = (&self.before, &self.shape);
        let clear = |[r, g, b, _]: Color| [r, g, b, 0.0];
        Shape {
            points: from.points.iter().zip(&to.points).map(|(a, b)| Point { x: mix(a.x, b.x), y: mix(a.y, b.y) }).collect(),
            angle: mix(from.angle, to.angle),
            size: mix(from.size, to.size),
            color: colors(from.color, to.color),
            fill: match (from.fill, to.fill) {
                (None, None) => None,
                (a, b) => Some(colors(a.unwrap_or(clear(b.unwrap_or(WHITE))), b.unwrap_or(clear(a.unwrap_or(WHITE))))),
            },
            ..to.clone()
        }
    }
}

/// One thing to paint, as it looks at some moment.
#[derive(Clone, Debug)]
pub struct Mark {
    pub shape: Shape,
    /// How much of it the pen has drawn, from 0 to 1.
    pub drawn: f32,
    /// How solid it is, from 0 to 1.
    pub solid: f32,
}

impl Mark {
    /// The part of the outlines that's drawn so far.
    pub fn lines(&self) -> Vec<Vec<Point>> {
        let lines = self.shape.outlines();
        let mut left = length(&lines) * (if self.shape.fill.is_some() { self.drawn / 0.75 } else { self.drawn }).min(1.0);
        let mut out = Vec::new();
        for line in lines {
            let mut part = Vec::from_iter(line.first().copied());
            for ends in line.windows(2) {
                let long = (ends[1].x - ends[0].x).hypot(ends[1].y - ends[0].y);
                let share = if long > 0.0 { (left / long).clamp(0.0, 1.0) } else { 1.0 };
                part.push(Point {
                    x: ends[0].x + (ends[1].x - ends[0].x) * share,
                    y: ends[0].y + (ends[1].y - ends[0].y) * share,
                });
                left -= long;
                if left <= 0.0 {
                    break;
                }
            }
            if part.len() > 1 {
                out.push(part);
            }
            if left <= 0.0 {
                break;
            }
        }
        out
    }

    /// How solid the inside is. It comes once the line is closed.
    pub fn filled(&self) -> f32 {
        ((self.drawn - 0.75) / 0.25).clamp(0.0, 1.0) * self.solid
    }
}

fn length(lines: &[Vec<Point>]) -> f32 {
    lines.iter().flat_map(|line| line.windows(2)).map(|ends| (ends[1].x - ends[0].x).hypot(ends[1].y - ends[0].y)).sum()
}

/// The time drawings live in, in seconds. It can run faster or slower than the real one, and never jumps when
/// that changes, so whatever is moving goes on from where it is.
#[derive(Default)]
pub struct Clock {
    speed: f64,
    /// The real time when the speed was last set, and what this clock said then.
    since: (f64, f64),
}

impl Clock {
    /// So fast that everything is over by the next time it's painted.
    const AT_ONCE: f64 = 1e6;

    /// In percent. 0 is without any animation.
    pub fn set_speed(&mut self, percent: u32, real: f64) {
        self.since = (real, self.now(real));
        self.speed = if percent == 0 { Self::AT_ONCE } else { f64::from(percent) / 100.0 };
    }

    pub fn now(&self, real: f64) -> f64 {
        let (since, then) = self.since;
        then + (real - since) * self.speed
    }
}

/// Everything that's drawn. Times are in seconds from any fixed moment.
#[derive(Default)]
pub struct Stage {
    /// The monitor it's on. Points count from its upper left corner.
    pub space: Rect,
    live: Vec<Live>,
    /// When the pen is free again.
    free: f64,
    /// How everything was before each of the last things the user did by hand.
    undo: Vec<Vec<(Shape, f32)>>,
    /// What the user changed by hand, the last one last.
    by_hand: Vec<String>,
}

impl Stage {
    pub fn new(space: Rect) -> Self {
        Self { space, ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    fn there(&self) -> impl Iterator<Item = &Shape> {
        self.live.iter().filter(|live| live.erased.is_none()).map(|live| &live.shape)
    }

    /// Err holds what to tell Claude. `Draw` needs its place turned into a shape first.
    pub fn apply(&mut self, change: &Change, now: f64) -> Result<(), String> {
        self.forget(now);
        let (Change::Scale(group, _)
        | Change::Move(group, ..)
        | Change::MoveTo(group, _)
        | Change::Turn(group, _)
        | Change::Color(group, _)
        | Change::Outline(group, _)
        | Change::Fill(group, _)
        | Change::Erase(group)) = change
        else {
            return Err("that needs a place first".into());
        };
        let bounds = self.there().filter(|shape| shape.in_group(group)).map(Shape::bounds).reduce(Bounds::union);
        let Some(bounds) = bounds else {
            if is_all(group) && matches!(change, Change::Erase(_)) {
                return Ok(());
            }
            let names = self.there().map(|shape| shape.name.as_str()).collect::<Vec<_>>().join(", ");
            return Err(if names.is_empty() {
                "nothing is drawn on the screen".into()
            } else {
                format!("nothing drawn is called \"{group}\". There is: {names}")
            });
        };
        self.claude_changes(group);
        let (middle, shift, factor) = match change {
            Change::Scale(_, by) => {
                let (wide, tall) = bounds.size();
                let room = (self.space.width() as f32 / wide.max(1.0)).min(self.space.height() as f32 / tall.max(1.0));
                let by = by.min(room.max(1.0));
                (bounds.middle(), self.back_inside(bounds, by), by)
            }
            Change::MoveTo(_, to) => {
                let ((wide, tall), middle) = (bounds.size(), bounds.middle());
                let near = |to: f32, size: f32, space: i32| to.min(space as f32 - size / 2.0).max(size / 2.0);
                let (x, y) = (near(to.x, wide, self.space.width()), near(to.y, tall, self.space.height()));
                (middle, Point { x: x - middle.x, y: y - middle.y }, 1.0)
            }
            Change::Move(_, x, y) => (bounds.middle(), Point { x: *x, y: *y }, 1.0),
            _ => (bounds.middle(), Point::default(), 1.0),
        };
        for live in self.live.iter_mut().filter(|live| live.erased.is_none() && live.shape.in_group(group)) {
            if let Change::Erase(_) = change {
                live.erased = Some(now);
                continue;
            }
            (live.before, live.changed) = (live.look(now), now);
            if let Change::Turn(_, by) = change {
                live.turn += by;
            }
            let shape = &mut live.shape;
            if let Some(map) = touch::map_of(change, middle, shift, factor) {
                map.shape(shape);
                continue;
            }
            match change {
                Change::Color(_, color) => {
                    let is_text = matches!(shape.kind, Kind::Text(_));
                    match &mut shape.fill {
                        Some(fill) if !is_text => {
                            // A line of the same color goes along.
                            if shape.color == *fill {
                                shape.color = *color;
                            }
                            *fill = *color;
                        }
                        _ => shape.color = *color,
                    }
                }
                Change::Outline(_, color) => shape.color = *color,
                Change::Fill(_, color) => shape.fill = *color,
                _ => {}
            }
        }
        Ok(())
    }

    /// How far something has to move to stay on the screen when it grows.
    fn back_inside(&self, bounds: Bounds, by: f32) -> Point {
        let one = |from: f32, to: f32, space: i32| {
            let (middle, half) = ((from + to) / 2.0, (to - from) / 2.0);
            let (new, space) = (half * by, space as f32);
            // What was over the edge before may stay so.
            if from < 0.0 || to > space || new * 2.0 > space {
                0.0
            } else {
                (new - middle).max(0.0) - (middle + new - space).max(0.0)
            }
        };
        Point { x: one(bounds.from.x, bounds.to.x, self.space.width()), y: one(bounds.from.y, bounds.to.y, self.space.height()) }
    }

    /// Draws something new, one after the other like a hand would, and faster when a lot is waiting.
    pub fn draw(&mut self, shape: Shape, now: f64) {
        self.forget(now);
        let begins = self.free.max(now);
        let long = if let Kind::Text(text) = &shape.kind {
            text.chars().count() as f64 * 30.0
        } else {
            f64::from(length(&shape.outlines()))
        };
        let lasts = (long / PEN_SPEED).clamp(0.12, 0.6) / (1.0 + (begins - now) * 3.0);
        self.free = begins + lasts * 0.9;
        self.claude_changes(&shape.name);
        let live = Live { before: shape.clone(), shape, begins, lasts, ..Live::done(0.0) };
        // A new one with the same name takes its place, also in what covers what.
        match self.live.iter().position(|old| old.erased.is_none() && old.shape.name == live.shape.name) {
            Some(index) => {
                self.live[index].erased = Some(now);
                self.live.insert(index + 1, live);
            }
            None => self.live.push(live),
        }
    }

    fn forget(&mut self, now: f64) {
        self.live.retain(|live| live.erased.is_none_or(|erased| now < erased + FADE));
        if self.live.is_empty() {
            self.free = 0.0;
        }
    }

    pub fn is_moving(&self, now: f64) -> bool {
        self.live.iter().any(|live| live.is_moving(now))
    }

    /// What to paint now, from the back to the front.
    pub fn marks(&mut self, now: f64) -> Vec<Mark> {
        self.forget(now);
        let mark = |live: &Live| Mark {
            shape: live.look(now),
            drawn: ((now - live.begins) / live.lasts).clamp(0.0, 1.0) as f32,
            solid: live.erased.map_or(1.0, |erased| 1.0 - ((now - erased) / FADE).clamp(0.0, 1.0) as f32),
        };
        self.live.iter().filter(|live| now >= live.begins).map(mark).collect()
    }

    /// The part of the monitor that all of it needs, before, during and after what's happening now.
    pub fn reach(&self) -> Option<Rect> {
        let needs = |shape: &Shape| shape.bounds().grown(shape.margin());
        let all = self.live.iter().map(|live| needs(&live.shape).union(needs(&live.before))).reduce(Bounds::union)?;
        let whole = Rect { left: 0, top: 0, right: self.space.width(), bottom: self.space.height() };
        let part = all.outside().overlap(whole);
        (!part.is_empty()).then_some(part)
    }

    /// For Claude: how much room there is, and what's drawn.
    pub fn describe(&self) -> String {
        const MOST: usize = 80;
        let mut out = format!("You can draw on the whole screen, {}x{}.", self.space.width(), self.space.height());
        let count = self.there().count();
        if count == 0 {
            return out + "\n";
        }
        out.push_str(" You have drawn this, and it's still there:\n");
        for shape in self.there().take(MOST) {
            _ = writeln!(out, "{}", shape.describe());
        }
        if count > MOST {
            _ = writeln!(out, "(and {} more)", count - MOST);
        }
        out.push_str(&self.done_by_hand());
        out
    }

    /// Which of these parts touch nothing else of what they belong to, such as a door below its house. Only
    /// solid ones: smoke and rays are often apart.
    pub fn loose(&self, names: &[String]) -> Vec<String> {
        let is_loose = |shape: &&Shape| {
            let Some((group, _)) = shape.name.split_once('.') else { return false };
            let own = shape.bounds().grown(shape.size);
            let mut others = self.there().filter(|other| other.name != shape.name && other.in_group(group)).peekable();
            matches!(shape.kind, Kind::Rect | Kind::Shape)
                && names.contains(&shape.name)
                && others.peek().is_some()
                && !others.any(|other| own.touches(other.bounds()))
        };
        self.there().filter(is_loose).map(|shape| shape.name.clone()).collect()
    }

    /// Finds the place of something new. `on_picture` turns a point of the picture into one of the screen, and
    /// `control` finds a control from the list; both in pixels of all monitors together.
    pub fn place(
        &self,
        draft: &Draft,
        on_picture: impl Fn(i32, i32) -> Option<(i32, i32)>,
        control: impl Fn(usize, Option<&str>) -> Result<Rect, String>,
    ) -> Result<Shape, String> {
        let (wide, tall) = (self.space.width() as f32, self.space.height() as f32);
        let is_text = matches!(draft.kind, Kind::Text(_));
        let size = draft.size.unwrap_or(if is_text { tall / 27.0 } else { (tall / 180.0).max(3.0) }).max(1.0);
        let local = |x: i32, y: i32| Point { x: (x - self.space.left) as f32, y: (y - self.space.top) as f32 };
        let points = match &draft.place {
            Place::Points(points) => {
                let place = |&(p, from_picture): &(Point, bool)| {
                    if !from_picture {
                        return Ok(p);
                    }
                    on_picture(p.x as i32, p.y as i32).map(|(x, y)| local(x, y)).ok_or("points with p need a picture they're on")
                };
                points.iter().map(place).collect::<Result<Vec<_>, _>>()?
            }
            Place::Around(number, name) => {
                let rect = control(*number, name.as_deref())?;
                let (from, to) = (local(rect.left, rect.top), local(rect.right, rect.bottom));
                let bounds = Bounds { from, to };
                let middle = bounds.middle();
                match &draft.kind {
                    Kind::Arrow => {
                        // From the side with more room, ending at the edge.
                        let long = tall / 9.0;
                        let down = middle.y > tall / 2.0;
                        let across = if middle.x > wide / 2.0 { -long } else { long };
                        let (tip, tail) = if down { (from.y - 6.0, from.y - long) } else { (to.y + 6.0, to.y + long) };
                        vec![Point { x: middle.x + across, y: tail }, Point { x: middle.x, y: tip }]
                    }
                    Kind::Line | Kind::Curve => vec![Point { x: from.x, y: to.y + size }, Point { x: to.x, y: to.y + size }],
                    Kind::Text(_) => {
                        let above = from.y - size;
                        vec![Point { x: middle.x, y: if above > size { above } else { to.y + size } }]
                    }
                    Kind::Oval => {
                        // Large enough for the corners.
                        let (w, h) = bounds.size();
                        let (x, y) = (w * 0.71 + size + 4.0, h * 0.71 + size + 4.0);
                        vec![Point { x: middle.x - x, y: middle.y - y }, Point { x: middle.x + x, y: middle.y + y }]
                    }
                    Kind::Rect | Kind::Shape | Kind::Blob | Kind::Image(_) => {
                        let around = bounds.grown(size + 4.0);
                        vec![around.from, around.to]
                    }
                }
            }
        };
        if let (Kind::Rect | Kind::Oval | Kind::Image(_), [a, b]) = (&draft.kind, points.as_slice())
            && ((a.x - b.x).abs() < 1.0 || (a.y - b.y).abs() < 1.0)
        {
            return Err("it needs two opposite corners, with a different X and a different Y".into());
        }
        let points = match (&draft.kind, points.as_slice()) {
            (Kind::Image(Art::Ready(image)), &[a, b]) => fitted(image, a, b).to_vec(),
            (Kind::Image(_), _) => return Err("there's no such picture".into()),
            _ => points,
        };
        let (mut points, is_closed) = (points, points_meet(&draft.place));
        if is_closed && matches!(draft.kind, Kind::Line | Kind::Curve) {
            points.pop();
        }
        let kind = match &draft.kind {
            Kind::Line if is_closed => Kind::Shape,
            Kind::Curve if is_closed => Kind::Blob,
            Kind::Text(text) => Kind::Text(wrap(text, (wide * 0.8 / (size * LETTER)) as usize)),
            Kind::Shape | Kind::Blob if points.len() == 2 => Kind::Rect,
            kind => kind.clone(),
        };
        // A whole sentence is hard to read on top of a window.
        let is_sentence = matches!(&kind, Kind::Text(text) if text.split_whitespace().count() > 4);
        let card = if is_dark(draft.color) { "white" } else { "black" };
        let fill = draft.fill.or_else(|| if is_sentence { color(card) } else { None });
        Ok(Shape { name: draft.name.clone(), kind, points, angle: draft.angle, color: draft.color, fill, size })
    }
}

/// The corners of a picture with its own proportions, in the middle between these.
fn fitted(image: &Image, a: Point, b: Point) -> [Point; 2] {
    let bounds = Bounds::around([a, b]).expect("two corners");
    let ((wide, tall), middle) = (bounds.size(), bounds.middle());
    let by = (wide / image.width.max(1) as f32).min(tall / image.height.max(1) as f32) / 2.0;
    let (x, y) = (image.width as f32 * by, image.height as f32 * by);
    [Point { x: middle.x - x, y: middle.y - y }, Point { x: middle.x + x, y: middle.y + y }]
}

/// Whether a line of at least three corners ends where it began.
fn points_meet(place: &Place) -> bool {
    matches!(place, Place::Points(points) if points.len() > 3 && points.first() == points.last())
}

/// Breaks long lines at spaces.
fn wrap(text: &str, most: usize) -> String {
    let mut lines = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split(' ') {
            if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > most.max(8) {
                lines.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        lines.push(current);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_of(line: &str) -> Option<(Art, Vec<(Point, bool)>)> {
        let Some(Change::Draw(Draft { kind: Kind::Image(art), place: Place::Points(points), .. })) = parse("draw", line) else {
            return None;
        };
        Some((art, points))
    }

    #[test]
    fn a_picture_comes_from_a_file_the_clipboard_or_what_claude_sees() {
        let at = |x: f32, y: f32| Point { x, y };
        let place = vec![(at(10.0, 20.0), false), (at(300.0, 400.0), false)];
        let file = r#"ref image 10,20 300,400 "C:\new\top 1.png""#;
        assert_eq!(image_of(file), Some((Art::File("C:/new/top 1.png".into()), place.clone())));
        assert_eq!(image_of("ref image 10,20 300,400 clipboard"), Some((Art::Clipboard, place.clone())));
        let cut = Art::Cut(at(5.0, 6.0), at(70.0, 80.0));
        assert_eq!(image_of("ref picture 10,20 300,400 from p5,6 to p70,80"), Some((cut, place)));
        for no in ["ref image 10,20 300,400", "ref image 10,20 clipboard", "ref image 10,20 300,400 p5,6"] {
            assert_eq!(image_of(no), None, "{no}");
        }
    }

    #[test]
    fn a_picture_keeps_its_proportions_and_can_be_changed() {
        let mut stage = Stage::new(Rect { left: 0, top: 0, right: 1000, bottom: 1000 });
        let image = Image { width: 200, height: 100, pixels: Arc::new(vec![0; 200 * 100 * 4]) };
        let Some(Change::Draw(mut draft)) = parse("draw", "ref image 100,100 300,500 clipboard") else { panic!() };
        let none = |_: usize, _: Option<&str>| Err(String::new());
        assert!(stage.place(&draft, |_, _| None, none).is_err(), "it has to be loaded first");
        draft.kind = Kind::Image(Art::Ready(image));
        let shape = stage.place(&draft, |_, _| None, none).unwrap();
        assert_eq!(shape.points, [Point { x: 100.0, y: 250.0 }, Point { x: 300.0, y: 350.0 }]);
        stage.draw(shape, 0.0);
        stage.apply(&Change::Scale("ref".into(), 2.0), 1.0).unwrap();
        assert!(stage.describe().contains("draw ref image 0,200 400,400\n"), "{}", stage.describe());
        stage.apply(&Change::Erase("ref".into()), 2.0).unwrap();
        assert!(!stage.describe().contains("ref"));
    }

    const SPACE: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };

    fn change(line: &str) -> Change {
        let (verb, argument) = line.split_once(' ').unwrap();
        parse(verb, argument).unwrap_or_else(|| panic!("{line}"))
    }

    /// Does lines one after the other, each a second later, and gives the time after the last.
    fn stage(lines: &[&str]) -> (Stage, f64) {
        let mut stage = Stage::new(SPACE);
        let mut now = 0.0;
        for line in lines {
            give(&mut stage, line, now).unwrap();
            now += 1.0;
        }
        (stage, now)
    }

    fn give(stage: &mut Stage, line: &str, now: f64) -> Result<(), String> {
        match change(line) {
            Change::Draw(draft) => {
                let shape = stage.place(
                    &draft,
                    |x, y| Some((x * 2, y * 2)),
                    |_, _| Ok(Rect { left: 100, top: 100, right: 200, bottom: 140 }),
                )?;
                stage.draw(shape, now);
                Ok(())
            }
            change => stage.apply(&change, now),
        }
    }

    const HOUSE: [&str; 3] = [
        "draw house.walls rect 800,500 1100,700 white fill #222222",
        "draw house.roof shape 780,500 950,350 1120,500 red size 8",
        "draw house.door rect 920,600 980,700 brown",
    ];

    fn bounds(stage: &Stage, group: &str) -> Bounds {
        let shapes = stage.there().filter(|shape| shape.in_group(group));
        shapes.map(|shape| shape.bounds().grown(shape.size.min(12.0))).reduce(Bounds::union).unwrap()
    }

    #[test]
    fn says_simply_what_it_draws() {
        let simply = |line: &str| {
            let (verb, rest) = line.split_once(' ').unwrap();
            parse(verb, rest).unwrap().simply()
        };
        for (line, expected) in [
            ("draw sun.ray1 line 1,1 5,5", "Drawing the sun"),
            ("draw sun.ray2 line 2,1 5,5", "Drawing the sun"),
            ("draw palm_tree2 circle 5,5 3", "Drawing the palm tree"),
            ("draw 7 circle 5,5 3", "Drawing"),
            ("draw tip.words text \"Here\" around 3", "Showing you where"),
            ("draw note text 5,5 \"Hi\"", "Writing on the screen"),
            ("scale house 1.25", "Making the house bigger"),
            ("fill house.door blue", "Coloring the house"),
            ("erase all", "Erasing the drawing"),
        ] {
            assert_eq!(simply(line), expected, "{line}");
        }
    }

    #[test]
    fn reads_what_claude_writes() {
        let Change::Draw(sun) = change("draw sun circle 900, 200 60 yellow fill yellow") else { panic!() };
        assert_eq!(sun.kind, Kind::Oval);
        assert_eq!(sun.place, Place::Points(vec![(Point { x: 840.0, y: 140.0 }, false), (Point { x: 960.0, y: 260.0 }, false)]));
        assert_eq!(sun.fill, Some(sun.color));
        let Change::Draw(text) = change(r#"draw hi text 500,250 "Say \"hi\"\nred" size 40"#) else { panic!() };
        assert_eq!((text.kind, text.size, text.color), (Kind::Text("Say \"hi\"\nred".into()), Some(40.0), WHITE));
        let Change::Draw(tip) = change(r#"draw tip arrow around [12] "Save as" #f00"#) else { panic!() };
        assert_eq!((tip.place, tip.color), (Place::Around(12, Some("Save as".into())), [1.0, 0.0, 0.0, 1.0]));
        let Change::Draw(here) = change("draw here circle p640,360 40") else { panic!() };
        assert_eq!(here.place, Place::Points(vec![(Point { x: 600.0, y: 320.0 }, true), (Point { x: 680.0, y: 400.0 }, true)]));
        assert_eq!(change("scale house 1.25"), Change::Scale("house".into(), 1.25));
        assert_eq!(change("move house.door -40,+10"), Change::Move("house.door".into(), -40.0, 10.0));
        assert_eq!(change("fill house none"), Change::Fill("house".into(), None));
        assert_eq!(change("erase all"), Change::Erase("all".into()));
    }

    #[test]
    fn nonsense_is_not_drawn() {
        for line in [
            "draw house",
            "draw house rect 1,2",
            "draw house rect 1,2 3,4 5,6",
            "draw house shape 1,2 3,4",
            "draw house blobby 1,2 3,4",
            "draw house line 1,2 3,4 greenish",
            "draw house line nan,2 3,4",
            "draw hi text 5,5",
            "draw sun circle 5,5",
            "scale house",
            "scale house -1",
            "scale house 0",
            "move house left",
            "color house",
            "fill house shiny",
        ] {
            let (verb, argument) = line.split_once(' ').unwrap();
            assert_eq!(parse(verb, argument), None, "{line}");
        }
    }

    #[test]
    fn bigger_keeps_the_middle_and_every_proportion() {
        let (mut stage, now) = stage(&HOUSE);
        let before = stage.there().cloned().collect::<Vec<_>>();
        let middle = stage.there().map(Shape::bounds).reduce(Bounds::union).unwrap().middle();
        give(&mut stage, "scale house 1.25", now).unwrap();
        for (old, new) in before.iter().zip(stage.there()) {
            assert_eq!(new.size, old.size * 1.25);
            for (a, b) in old.points.iter().zip(&new.points) {
                assert!(((b.x - middle.x) - (a.x - middle.x) * 1.25).abs() < 0.01, "{a:?} {b:?}");
                assert!(((b.y - middle.y) - (a.y - middle.y) * 1.25).abs() < 0.01, "{a:?} {b:?}");
            }
        }
        // And back again to exactly where it was.
        give(&mut stage, "scale house 0.8", now + 1.0).unwrap();
        for (old, new) in before.iter().zip(stage.there()) {
            assert!(old.points.iter().zip(&new.points).all(|(a, b)| (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01));
        }
    }

    #[test]
    fn what_grows_stays_on_the_screen() {
        let (mut stage, now) = stage(&["draw box rect 1700,20 1900,120"]);
        give(&mut stage, "scale box 2", now).unwrap();
        let bounds = stage.there().next().unwrap().bounds();
        assert_eq!((bounds.to.x, bounds.from.y), (1920.0, 0.0));
        assert_eq!(bounds.size(), (400.0, 200.0));
        give(&mut stage, "scale box 20", now + 1.0).unwrap();
        assert!(stage.there().next().unwrap().bounds().size().1 <= 1080.5);
    }

    #[test]
    fn a_change_is_smooth_and_can_be_interrupted() {
        let (mut stage, now) = stage(&HOUSE);
        let left = |stage: &mut Stage, now: f64| stage.marks(now)[0].shape.points[0].x;
        give(&mut stage, "move house 100,0", now).unwrap();
        assert_eq!(left(&mut stage, now), 800.0);
        let halfway = left(&mut stage, now + CHANGE / 2.0);
        assert!(halfway > 820.0 && halfway < 899.0, "{halfway}");
        give(&mut stage, "move house 100,0", now + CHANGE / 2.0).unwrap();
        assert!((left(&mut stage, now + CHANGE / 2.0) - halfway).abs() < 0.01, "no jump");
        assert_eq!(left(&mut stage, now + 2.0), 1000.0);
        assert!(!stage.is_moving(now + 2.0));
    }

    #[test]
    fn a_part_changes_alone() {
        let (mut stage, now) = stage(&HOUSE);
        give(&mut stage, "color house.roof blue", now).unwrap();
        give(&mut stage, "erase house.door", now).unwrap();
        let marks = stage.marks(now + 1.0);
        let names = marks.iter().map(|mark| (mark.shape.name.as_str(), color_name(mark.shape.color))).collect::<Vec<_>>();
        assert_eq!(names, [("house.walls", "white".into()), ("house.roof", "blue".into())]);
    }

    #[test]
    fn understands_words_that_were_not_needed() {
        let same = [
            ("head circle 940,625 radius 22 fill red size 2", "head circle 940,625 22 fill red size 2"),
            ("sea line 1,2 3,4 color white size 4", "sea line 1,2 3,4 white size 4"),
        ];
        for (long, short) in same {
            assert_eq!(parse("draw", long).unwrap(), parse("draw", short).unwrap());
        }
    }

    #[test]
    fn color_may_say_which_part_it_means() {
        assert_eq!(parse("color", "kite fill red"), parse("fill", "kite red"));
        assert_eq!(parse("color", "kite outline red"), parse("outline", "kite red"));
    }

    #[test]
    fn a_sentence_gets_a_card_to_be_readable_on() {
        let (stage, _) = stage(&[
            "draw a text 500,100 \"Plants make sugar out of light.\"",
            "draw b text 500,300 \"Plants make sugar out of light.\" black",
            "draw c text 500,500 \"Hello there\"",
        ]);
        let fills = stage.there().map(|shape| shape.fill.map(color_name)).collect::<Vec<_>>();
        assert_eq!(fills, [Some("black".into()), Some("white".into()), None]);
    }

    #[test]
    fn a_color_nobody_knows_is_a_mistake_and_not_left_out() {
        assert_eq!(parse("draw", "sail shape 1,2 3,4 5,9 white fill blurple"), None);
        let Some(Change::Draw(sail)) = parse("draw", "sail shape 1,2 3,4 5,9 white fill lightblue") else { panic!() };
        assert_eq!(sail.fill.map(color_name), Some("lightblue".into()));
        let Some(Change::Draw(smoke)) = parse("draw", "smoke circle 9,9 3 fill none") else { panic!() };
        assert_eq!(smoke.fill, None);
    }

    #[test]
    fn notices_a_door_below_its_house() {
        let (stage, _) = stage(&[
            HOUSE[0],
            HOUSE[1],
            "draw house.door rect 920,730 980,830 brown",
            "draw house.smoke circle 1100,200 20",
            "draw sign rect 100,100 200,200",
        ]);
        let names = ["house.walls", "house.roof", "house.door", "house.smoke", "sign"].map(String::from);
        assert_eq!(stage.loose(&names), ["house.door"]);
        assert!(stage.loose(&names[..2]).is_empty(), "only what's new");
        let (stage, _) = self::stage(&HOUSE);
        assert!(stage.loose(&names).is_empty());
    }

    #[test]
    fn a_line_that_ends_where_it_began_has_an_inside() {
        let (stage, _) =
            stage(&["draw a curve 1,1 9,1 9,9 1,1 blue fill green", "draw b line 1,1 9,1 9,9 1,1", "draw c line 1,1 9,1"]);
        let kinds = stage.there().map(|shape| shape.kind.clone()).collect::<Vec<_>>();
        assert_eq!(kinds, [Kind::Blob, Kind::Shape, Kind::Line]);
        assert_eq!(stage.there().next().unwrap().points.len(), 3);
    }

    #[test]
    fn a_box_without_a_height_is_a_mistake() {
        let mut stage = Stage::new(SPACE);
        assert!(give(&mut stage, "draw window rect 1140,500 1040,500", 0.0).unwrap_err().contains("opposite corners"));
        assert!(give(&mut stage, "draw floor line 1140,500 1040,500", 0.0).is_ok());
    }

    #[test]
    fn painting_something_paints_its_inside() {
        let (mut stage, now) = stage(&HOUSE);
        give(&mut stage, "draw house.say text 900,300 \"hi\" fill black", now).unwrap();
        for line in ["color house blue", "outline house.door green"] {
            give(&mut stage, line, now).unwrap();
        }
        let colors = |shape: &Shape| (color_name(shape.color), shape.fill.map(color_name));
        let colors = stage.there().map(colors).collect::<Vec<_>>();
        let blue = || Some("blue".to_owned());
        assert_eq!(colors[0], ("white".into(), blue()), "the outline of the walls stays");
        assert_eq!(colors[1], ("blue".into(), None));
        assert_eq!(colors[2], ("green".into(), None));
        assert_eq!(colors[3], ("blue".into(), Some("black".into())), "the letters, not the card");
    }

    #[test]
    fn goes_to_a_place_and_stays_on_the_screen() {
        let (mut stage, now) = stage(&["draw box rect 700,500 900,600"]);
        for (to, middle) in [("500,400", (500.0, 400.0)), ("0,0", (100.0, 50.0)), ("5000,400", (1820.0, 400.0))] {
            give(&mut stage, &format!("move box to {to}"), now).unwrap();
            let now = stage.there().next().unwrap().middle();
            assert_eq!((now.x, now.y), middle, "{to}");
        }
    }

    #[test]
    fn turning_keeps_the_group_together() {
        let (mut stage, now) = stage(&HOUSE);
        for i in 0..4 {
            give(&mut stage, "turn house 90", now + f64::from(i)).unwrap();
        }
        let (again, _) = self::stage(&HOUSE);
        let (a, b) = (bounds(&stage, "house"), bounds(&again, "house"));
        // The middle of the box moves a little when a house stands on its side, so only its size is exact.
        assert!((a.size().0 - b.size().0).abs() < 0.1 && (a.size().1 - b.size().1).abs() < 0.1, "{a:?} {b:?}");
    }

    #[test]
    fn unknown_names_say_what_there_is() {
        let (mut stage, now) = stage(&[]);
        assert_eq!(give(&mut stage, "scale house 2", now), Err("nothing is drawn on the screen".into()));
        assert_eq!(give(&mut stage, "erase all", now), Ok(()));
        let (mut stage, now) = self::stage(&HOUSE);
        assert!(give(&mut stage, "scale hous 2", now).unwrap_err().contains("house.roof"));
    }

    /// What Claude is told has to draw the same thing again.
    #[test]
    fn the_description_is_what_claude_would_write() {
        let mut lines = HOUSE.to_vec();
        lines.extend([
            r#"draw say text 300,300 "a \"b\" \\ c" fill black size 30 turned 15"#,
            "draw wind curve 1,2 30,40 50,6 cyan",
        ]);
        let (stage, _) = stage(&lines);
        let said = stage.describe();
        let again = said.lines().skip(1).collect::<Vec<_>>();
        assert_eq!(again.len(), 5);
        assert_eq!(self::stage(&again).0.describe(), said);
        assert!(said.contains("1920x1080"));
    }

    #[test]
    fn the_pen_draws_one_thing_after_the_other() {
        let mut stage = Stage::new(SPACE);
        for line in HOUSE {
            give(&mut stage, line, 0.0).unwrap();
        }
        assert_eq!(stage.marks(0.05).len(), 1);
        let early = stage.marks(0.05)[0].clone();
        assert!(length(&early.lines()) < 200.0 && early.filled() == 0.0);
        assert_eq!(stage.marks(3.0).len(), 3);
        let late = stage.marks(3.0)[0].clone();
        assert!((length(&late.lines()) - 1000.0).abs() < 0.1 && late.filled() == 1.0);
        assert!(stage.is_moving(0.5) && !stage.is_moving(3.0));
    }

    /// How long the house takes to draw and then to grow, in real seconds.
    fn takes(percent: u32) -> (f64, f64) {
        let (mut stage, mut clock) = (Stage::new(SPACE), Clock::default());
        clock.set_speed(percent, 5.0);
        let until_still = |stage: &Stage, from: f64| {
            (0..).map(|step| f64::from(step) * 0.001).find(|after| !stage.is_moving(clock.now(from + after))).unwrap()
        };
        for line in HOUSE {
            give(&mut stage, line, clock.now(5.0)).unwrap();
        }
        let drawing = until_still(&stage, 5.0);
        give(&mut stage, "scale house 1.25", clock.now(20.0)).unwrap();
        (drawing, until_still(&stage, 20.0))
    }

    #[test]
    fn everything_follows_the_speed() {
        let (normal, twice, half, at_once) = (takes(100), takes(200), takes(50), takes(0));
        assert!((normal.1 - CHANGE).abs() < 0.002, "{normal:?}");
        for (one, other, factor) in [(normal, twice, 2.0), (half, normal, 2.0)] {
            assert!((one.0 - other.0 * factor).abs() < 0.01 && (one.1 - other.1 * factor).abs() < 0.01, "{one:?} {other:?}");
        }
        assert!(at_once.0 <= 0.001 && at_once.1 <= 0.001, "{at_once:?}");
    }

    #[test]
    fn a_new_speed_goes_on_from_where_it_is() {
        let mut clock = Clock::default();
        clock.set_speed(100, 0.0);
        for (real, percent) in [(10.0, 0), (11.0, 10), (12.0, 1000), (12.5, 100)] {
            let before = clock.now(real);
            clock.set_speed(percent, real);
            assert_eq!(clock.now(real), before);
            assert!(clock.now(real + 0.1) > before);
        }
    }

    #[test]
    fn a_lot_at_once_does_not_take_forever() {
        let mut stage = Stage::new(SPACE);
        for i in 0..60 {
            give(&mut stage, &format!("draw a.{i} line 0,{i} 1900,{i}"), 0.0).unwrap();
        }
        assert!(stage.is_moving(2.0) && !stage.is_moving(6.0));
    }

    #[test]
    fn the_same_name_takes_the_old_ones_place() {
        let (mut stage, now) = stage(&HOUSE);
        give(&mut stage, "draw house.walls oval 800,500 1100,700", now).unwrap();
        let names = stage.marks(now + 2.0).iter().map(|mark| mark.shape.name.clone()).collect::<Vec<_>>();
        assert_eq!(names, ["house.walls", "house.roof", "house.door"]);
    }

    #[test]
    fn goes_around_a_control() {
        let (stage, _) = stage(&[r#"draw a rect around 3 "Save""#, r#"draw b arrow around 3 "Save""#, "draw c circle p50,50 10"]);
        let shapes = stage.there().collect::<Vec<_>>();
        let around = shapes[0].bounds();
        assert!(around.from.x < 100.0 && around.to.x > 200.0 && around.from.y < 100.0 && around.to.y > 140.0);
        assert_eq!(shapes[1].points.last().unwrap().x, 150.0);
        assert_eq!(shapes[2].bounds().middle(), Point { x: 100.0, y: 100.0 }, "the picture is half the size");
    }

    #[test]
    fn long_answers_are_wrapped() {
        assert_eq!(wrap("one two three four", 9), "one two\nthree\nfour");
        assert_eq!(wrap("a\nb", 9), "a\nb");
    }

    #[test]
    fn needs_no_more_room_than_it_takes() {
        let (stage, _) = stage(&HOUSE);
        let reach = stage.reach().unwrap();
        assert!(reach.left < 780 && reach.left > 740 && reach.bottom > 700 && reach.bottom < 740, "{reach:?}");
        assert_eq!(Stage::default().reach(), None);
    }
}
