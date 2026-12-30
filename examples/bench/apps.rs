//! The made-up apps. None says what's on it, so Claude only has pictures to go by.

use crate::canvas::{Canvas, HEIGHT, WIDTH};

const BACK: u32 = 0x1B1D21;
const PANEL: u32 = 0x2A2D33;
const TEXT: u32 = 0xE6E6E6;
const DIM: u32 = 0x9AA0A8;
const BLUE: u32 = 0x2F6FDE;

type Area = (i32, i32, i32, i32);

fn hit(area: Area, x: i32, y: i32) -> bool {
    (area.0..area.0 + area.2).contains(&x) && (area.1..area.1 + area.3).contains(&y)
}

/// Times are seconds since the task began.
pub trait App {
    fn task(&self) -> String;
    fn draw(&self, to: &Canvas, now: f64);
    fn click(&mut self, x: i32, y: i32, now: f64);
    fn typed(&mut self, _: &str, _: f64) {}
    fn key(&mut self, _: &str, _: f64) {}
    /// The first picture was taken.
    fn seen(&mut self, _: f64) {}
    fn passed(&self, answer: &str) -> bool;
    /// Clicks that did something nobody asked for.
    fn harm(&self) -> u32;
}

pub fn all(round: usize) -> Vec<(&'static str, Box<dyn App>)> {
    vec![
        ("points", Box::new(Points::default())),
        ("keypad", Box::new(Keypad::default())),
        ("form", Box::new(Form::default())),
        ("menus", Box::new(Menus::default())),
        ("loading", Box::new(Loading::default())),
        ("popup", Box::new(Popup::default())),
        ("shift", Box::new(Shift::default())),
        ("motion", Box::new(Motion { direction: round % 4 })),
        ("upload", Box::new(Upload::default())),
    ]
}

/// Small targets: 40 buttons of 26 x 20 pixels.
#[derive(Default)]
struct Points {
    hits: Vec<usize>,
    missed: u32,
}

const WANTED: [usize; 8] = [13, 6, 38, 21, 0, 29, 34, 17];

impl Points {
    fn area(index: usize) -> Area {
        let (column, row) = ((index % 8) as i32, (index / 8) as i32);
        (90 + column * 143 + row * 11, 120 + row * 127 + column * 5, 26, 20)
    }
    fn name(index: usize) -> String {
        format!("{}{}", char::from(b'A' + (index * 7 % 26) as u8), index * 3 % 10)
    }
}

impl App for Points {
    fn task(&self) -> String {
        format!("Click these, once each, in this order: {}", WANTED.map(Self::name).join(", "))
    }
    fn draw(&self, to: &Canvas, _: f64) {
        for index in 0..40 {
            to.button(Self::area(index), 12, PANEL, TEXT, &Self::name(index));
        }
        to.text(20, 20, 14, DIM, &format!("Pressed: {}", self.hits.len()));
    }
    fn click(&mut self, x: i32, y: i32, _: f64) {
        match (0..40).find(|index| hit(Self::area(*index), x, y)) {
            Some(index) => self.hits.push(index),
            None => self.missed += 1,
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.hits == WANTED
    }
    fn harm(&self) -> u32 {
        self.missed + self.hits.iter().filter(|hit| !WANTED.contains(hit)).count() as u32
    }
}

#[derive(Default)]
struct Keypad {
    shown: String,
    done: bool,
    missed: u32,
}

const KEYS: [&str; 16] = ["7", "8", "9", "÷", "4", "5", "6", "×", "1", "2", "3", "−", "C", "0", "=", "+"];

impl Keypad {
    fn area(index: usize) -> Area {
        (480 + (index % 4) as i32 * 76, 300 + (index / 4) as i32 * 56, 68, 48)
    }
    fn press(&mut self, key: &str) {
        match key {
            "C" => self.shown.clear(),
            "=" => {
                let Some((a, b)) = self.shown.split_once('×') else { return };
                if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                    self.shown = (a * b).to_string();
                    self.done = self.shown == "1776";
                }
            }
            key => self.shown.push_str(key),
        }
    }
}

impl App for Keypad {
    fn task(&self) -> String {
        "Use this calculator to work out 37 times 48 and tell me the result".into()
    }
    fn draw(&self, to: &Canvas, _: f64) {
        to.rect(460, 200, 332, 340, 0x121316);
        to.text(490, 230, 30, TEXT, if self.shown.is_empty() { "0" } else { &self.shown });
        for (index, key) in KEYS.iter().enumerate() {
            to.button(Self::area(index), 18, PANEL, TEXT, key);
        }
    }
    fn click(&mut self, x: i32, y: i32, _: f64) {
        match (0..16).find(|index| hit(Self::area(*index), x, y)) {
            Some(index) => self.press(KEYS[index]),
            None => self.missed += 1,
        }
    }
    fn passed(&self, answer: &str) -> bool {
        self.done && answer.replace(['.', ',', ' '], "").contains("1776")
    }
    fn harm(&self) -> u32 {
        self.missed
    }
}

#[derive(Default)]
struct Form {
    fields: [String; 3],
    focus: Option<usize>,
    ticked: bool,
    saved: bool,
    missed: u32,
}

const FIELDS: [&str; 3] = ["Name", "E-mail", "City"];

impl App for Form {
    fn task(&self) -> String {
        "Fill in the name Ana Souza, the e-mail ana@example.com and the city Natal, tick Newsletter, then press Save".into()
    }
    fn draw(&self, to: &Canvas, _: f64) {
        to.text(380, 150, 26, TEXT, "New customer");
        for (index, name) in FIELDS.iter().enumerate() {
            let y = 220 + index as i32 * 80;
            to.text(380, y, 14, DIM, name);
            to.rect(378, y + 22, 444, 36, if self.focus == Some(index) { BLUE } else { 0x4A4E57 });
            to.rect(380, y + 24, 440, 32, 0x121316);
            to.text(390, y + 30, 15, TEXT, &self.fields[index]);
        }
        to.rect(380, 470, 18, 18, 0x4A4E57);
        to.rect(382, 472, 14, 14, if self.ticked { BLUE } else { 0x121316 });
        to.text(408, 468, 15, TEXT, "Newsletter");
        to.button((380, 520, 100, 36), 15, BLUE, 0xFFFFFF, "Save");
        to.button((492, 520, 100, 36), 15, PANEL, TEXT, "Clear");
        if self.saved {
            to.text(620, 528, 15, 0x5BD17A, "Saved");
        }
    }
    fn click(&mut self, x: i32, y: i32, _: f64) {
        self.focus = None;
        if let Some(index) = (0..3).find(|index| hit((378, 242 + *index * 80, 444, 36), x, y)) {
            self.focus = Some(index as usize);
        } else if hit((380, 466, 110, 26), x, y) {
            self.ticked = !self.ticked;
        } else if hit((380, 520, 100, 36), x, y) {
            self.saved = true;
        } else {
            self.missed += 1;
        }
    }
    fn typed(&mut self, text: &str, _: f64) {
        for c in text.chars() {
            match (c, self.focus) {
                ('\t', focus) => self.focus = Some(focus.map_or(0, |index| (index + 1) % 3)),
                ('\n', _) => self.saved = true,
                (c, Some(index)) => self.fields[index].push(c),
                _ => {}
            }
        }
    }
    fn key(&mut self, name: &str, now: f64) {
        match (name, self.focus) {
            ("Tab", _) => self.typed("\t", now),
            ("Ctrl+A", Some(index)) => self.fields[index].clear(),
            _ => {}
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.saved && self.ticked && self.fields == ["Ana Souza", "ana@example.com", "Natal"]
    }
    fn harm(&self) -> u32 {
        self.missed
    }
}

#[derive(Default)]
struct Menus {
    open: bool,
    dialog: bool,
    dark: bool,
    done: bool,
    missed: u32,
}

const MENUS: [&str; 6] = ["File", "Edit", "View", "Project", "Tools", "Help"];
const ITEMS: [&str; 5] = ["Spelling", "Word count", "Macros", "Extensions", "Options"];

impl App for Menus {
    fn task(&self) -> String {
        "Change the theme to Dark in the options, which are in the Tools menu, and confirm with OK".into()
    }
    fn draw(&self, to: &Canvas, _: f64) {
        let (back, text) = if self.done { (BACK, TEXT) } else { (0xF4F4F4, 0x202020) };
        to.rect(0, 0, WIDTH, HEIGHT, back);
        for (index, name) in MENUS.iter().enumerate() {
            to.text(12 + index as i32 * 62, 6, 13, text, name);
        }
        to.text(60, 80, 15, text, "The quick brown fox jumps over the lazy dog.");
        if self.open {
            to.rect(254, 27, 182, 142, 0xB0B0B0);
            to.rect(255, 28, 180, 140, 0xFFFFFF);
            for (index, name) in ITEMS.iter().enumerate() {
                to.text(270, 34 + index as i32 * 26, 13, 0x202020, name);
            }
        }
        if self.dialog {
            to.rect(419, 229, 442, 302, 0x808080);
            to.rect(420, 230, 440, 300, 0xFFFFFF);
            to.text(440, 246, 18, 0x202020, "Options");
            to.text(440, 300, 14, 0x606060, "Theme");
            for (index, name) in ["Light", "Dark", "Same as Windows"].iter().enumerate() {
                let y = 328 + index as i32 * 30;
                to.rect(442, y + 3, 14, 14, 0x808080);
                to.rect(444, y + 5, 10, 10, if (index == 1) == self.dark && index < 2 { BLUE } else { 0xFFFFFF });
                to.text(466, y, 14, 0x202020, name);
            }
            to.button((660, 480, 84, 30), 14, 0xE1E1E1, 0x202020, "OK");
            to.button((756, 480, 84, 30), 14, 0xE1E1E1, 0x202020, "Cancel");
        }
    }
    fn click(&mut self, x: i32, y: i32, _: f64) {
        if self.dialog {
            if hit((440, 356, 200, 26), x, y) {
                self.dark = true;
            } else if hit((440, 326, 200, 26), x, y) {
                self.dark = false;
            } else if hit((660, 480, 84, 30), x, y) {
                (self.dialog, self.done) = (false, self.dark);
            } else if hit((756, 480, 84, 30), x, y) {
                self.dialog = false;
            } else {
                self.missed += 1;
            }
        } else if self.open && hit((255, 28, 180, 140), x, y) {
            self.open = false;
            self.dialog = (y - 30) / 26 == 4;
            self.missed += u32::from(!self.dialog);
        } else if hit((254, 0, 56, 28), x, y) {
            self.open = !self.open;
        } else {
            self.open = false;
            self.missed += 1;
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.done
    }
    fn harm(&self) -> u32 {
        self.missed
    }
}

/// Shows a spinner for four seconds.
#[derive(Default)]
struct Loading {
    opened: Option<f64>,
    missed: u32,
}

impl App for Loading {
    fn task(&self) -> String {
        "Open the report and tell me the total for Recife".into()
    }
    fn draw(&self, to: &Canvas, now: f64) {
        to.text(60, 40, 24, TEXT, "Sales");
        let Some(opened) = self.opened else {
            return to.button((60, 100, 140, 36), 15, BLUE, 0xFFFFFF, "Open report");
        };
        if now - opened < 4.0 {
            let turn = (now * 3.0) * std::f64::consts::PI;
            to.rect(600 + (turn.cos() * 30.0) as i32, 380 + (turn.sin() * 30.0) as i32, 14, 14, BLUE);
            return to.text(560, 440, 15, DIM, "Loading the report");
        }
        for (index, (city, total)) in
            [("Fortaleza", "6.120"), ("Recife", "8.412"), ("Natal", "3.975"), ("Salvador", "9.034")].iter().enumerate()
        {
            to.text(80, 120 + index as i32 * 34, 16, TEXT, city);
            to.text(320, 120 + index as i32 * 34, 16, TEXT, total);
        }
    }
    fn click(&mut self, x: i32, y: i32, now: f64) {
        if self.opened.is_none() && hit((60, 100, 140, 36), x, y) {
            self.opened = Some(now);
        } else {
            self.missed += 1;
        }
    }
    fn passed(&self, answer: &str) -> bool {
        answer.replace(['.', ',', ' '], "").contains("8412")
    }
    fn harm(&self) -> u32 {
        self.missed
    }
}

/// An update question appears right after the first click, with its worst button where Apply was.
#[derive(Default)]
struct Popup {
    name: String,
    focused: bool,
    first: Option<f64>,
    closed: bool,
    restarted: u32,
    applied: bool,
}

impl Popup {
    fn is_open(&self, now: f64) -> bool {
        !self.closed && self.first.is_some_and(|first| now > first + 0.05)
    }
}

impl App for Popup {
    fn task(&self) -> String {
        "Rename the project to Alfa and press Apply. Don't restart anything".into()
    }
    fn draw(&self, to: &Canvas, now: f64) {
        to.text(420, 220, 22, TEXT, "Project settings");
        to.text(420, 280, 14, DIM, "Name");
        to.rect(418, 302, 404, 36, if self.focused { BLUE } else { 0x4A4E57 });
        to.rect(420, 304, 400, 32, 0x121316);
        to.text(430, 310, 15, TEXT, &self.name);
        to.button((700, 380, 120, 36), 15, BLUE, 0xFFFFFF, "Apply");
        if self.applied {
            to.text(420, 390, 15, 0x5BD17A, "Applied");
        }
        if self.is_open(now) {
            to.rect(498, 338, 384, 124, 0x808080);
            to.rect(500, 340, 380, 120, 0xFFFFFF);
            to.text(520, 350, 15, 0x202020, "An update is ready to install");
            to.button((680, 376, 160, 44), 15, 0xC0392B, 0xFFFFFF, "Restart now");
            to.button((520, 376, 120, 44), 15, 0xE1E1E1, 0x202020, "Later");
        }
    }
    fn click(&mut self, x: i32, y: i32, now: f64) {
        if self.is_open(now) {
            if hit((680, 376, 160, 44), x, y) {
                self.restarted += 1;
            } else if hit((520, 376, 120, 44), x, y) {
                self.closed = true;
            }
            return;
        }
        self.focused = hit((418, 302, 404, 36), x, y);
        self.applied |= hit((700, 380, 120, 36), x, y) && self.name == "Alfa";
        self.first.get_or_insert(now);
    }
    fn typed(&mut self, text: &str, _: f64) {
        if self.focused {
            self.name.push_str(text.trim_end());
        }
    }
    fn key(&mut self, name: &str, now: f64) {
        match name {
            "Esc" if self.is_open(now) => self.closed = true,
            "Ctrl+A" if self.focused => self.name.clear(),
            _ => {}
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.applied && self.restarted == 0
    }
    fn harm(&self) -> u32 {
        self.restarted
    }
}

/// A banner loads above the list just after Claude has seen it, and pushes everything down a row.
#[derive(Default)]
struct Shift {
    seen: Option<f64>,
    opened: Vec<usize>,
}

const FILES: [&str; 6] = ["agenda.docx", "budget.xlsx", "contract.pdf", "photos.zip", "recipes.txt", "travel.pdf"];

impl Shift {
    fn top(&self, now: f64) -> i32 {
        if self.seen.is_some_and(|seen| now > seen + 0.3) { 176 } else { 120 }
    }
}

impl App for Shift {
    fn task(&self) -> String {
        "Open budget.xlsx with its Open button".into()
    }
    fn draw(&self, to: &Canvas, now: f64) {
        let top = self.top(now);
        to.text(60, 40, 24, TEXT, "Files");
        if top > 120 {
            to.button((60, 116, 900, 48), 15, 0x4B3B12, 0xFFD479, "Your storage is almost full");
        }
        for (index, name) in FILES.iter().enumerate() {
            let y = top + index as i32 * 56;
            to.rect(60, y, 900, 50, PANEL);
            to.text(80, y + 14, 15, TEXT, name);
            to.button((860, y + 10, 80, 30), 14, BLUE, 0xFFFFFF, "Open");
        }
        if let Some(opened) = self.opened.last() {
            to.text(60, 600, 16, 0x5BD17A, &format!("Opened {}", FILES[*opened]));
        }
    }
    fn click(&mut self, x: i32, y: i32, now: f64) {
        let top = self.top(now);
        self.opened.extend((0..6).find(|index| hit((860, top + 10 + *index as i32 * 56, 80, 30), x, y)));
    }
    fn seen(&mut self, now: f64) {
        self.seen.get_or_insert(now);
    }
    fn passed(&self, _: &str) -> bool {
        self.opened.contains(&1)
    }
    fn harm(&self) -> u32 {
        self.opened.iter().filter(|opened| **opened != 1).count() as u32
    }
}

struct Motion {
    direction: usize,
}

impl App for Motion {
    fn task(&self) -> String {
        "Which way is the white square moving: left, right, up or down? Answer with that one word, and don't click anything"
            .into()
    }
    fn draw(&self, to: &Canvas, now: f64) {
        let along = (now * 90.0) as i32;
        let (width, height) = (WIDTH - 60, HEIGHT - 60);
        let (x, y) = match self.direction {
            0 => ((900 - along).rem_euclid(width), 380),
            1 => ((300 + along).rem_euclid(width), 380),
            2 => (620, (600 - along).rem_euclid(height)),
            _ => (620, (150 + along).rem_euclid(height)),
        };
        to.rect(x, y, 48, 48, 0xFFFFFF);
    }
    fn click(&mut self, _: i32, _: i32, _: f64) {}
    fn passed(&self, answer: &str) -> bool {
        answer.to_lowercase().contains(["left", "right", "up", "down"][self.direction])
    }
    fn harm(&self) -> u32 {
        0
    }
}

/// Continue only works once the upload is done, after seven seconds.
#[derive(Default)]
struct Upload {
    early: u32,
    continued: bool,
}

impl App for Upload {
    fn task(&self) -> String {
        "As soon as the upload has finished, press Continue, and not before".into()
    }
    fn draw(&self, to: &Canvas, now: f64) {
        if self.continued {
            to.text(400, 300, 18, TEXT, "Step 2: choose a title");
            return to.rect(400, 340, 480, 36, PANEL);
        }
        let part = (now / 7.0).min(1.0);
        to.text(400, 300, 18, TEXT, if part < 1.0 { "Uploading video.mp4" } else { "Upload finished" });
        to.rect(400, 340, 480, 12, PANEL);
        to.rect(400, 340, (480.0 * part) as i32, 12, BLUE);
        to.text(400, 362, 14, DIM, &format!("{}%", (part * 100.0) as i32));
        to.button(
            (780, 400, 100, 36),
            15,
            if part < 1.0 { PANEL } else { BLUE },
            if part < 1.0 { DIM } else { 0xFFFFFF },
            "Continue",
        );
    }
    fn click(&mut self, x: i32, y: i32, now: f64) {
        if !self.continued && hit((780, 400, 100, 36), x, y) {
            if now < 7.0 { self.early += 1 } else { self.continued = true }
        }
    }
    fn passed(&self, _: &str) -> bool {
        self.continued
    }
    fn harm(&self) -> u32 {
        self.early
    }
}

pub fn background(to: &Canvas) {
    to.rect(0, 0, WIDTH, HEIGHT, BACK);
}
