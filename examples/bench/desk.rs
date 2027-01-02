//! Stands in for the PC, with a made-up app on its screen.

use std::thread::sleep;
use std::time::{Duration, Instant};

use kitesurf::action::{Action, Spot};
use kitesurf::film::Shot;
use kitesurf::risk::Target;
use kitesurf::runner::{Check, Desk, Person};
use kitesurf::screen::{Observation, Picture, Rect, tidy};
use kitesurf::settings::Settings;
use kitesurf::watch::{self, Look};

use crate::apps::{App, background};
use crate::canvas::{Canvas, HEIGHT, WIDTH};

const SCREEN: Rect = Rect { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };

pub struct FakeDesk {
    pub app: Box<dyn App>,
    pub pictures: u32,
    canvas: Canvas,
    known: Vec<u8>,
    /// Something was done since `known`, and what the last wait said about it.
    acted: bool,
    frozen: bool,
    began: Instant,
}

impl FakeDesk {
    pub fn new(app: Box<dyn App>) -> Self {
        Self { app, pictures: 0, canvas: Canvas::new(), known: Vec::new(), acted: false, frozen: false, began: Instant::now() }
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    fn draw(&self) -> &[u8] {
        background(&self.canvas);
        self.app.draw(&self.canvas, self.now());
        self.canvas.pixels()
    }

    fn picture(&mut self) -> Picture {
        let mut jpeg = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut jpeg, 75);
        let pixels = self.draw();
        encoder.encode(pixels, WIDTH as u16, HEIGHT as u16, jpeg_encoder::ColorType::Bgra).expect("a picture");
        let picture = Picture { jpeg, light: watch::light(pixels), width: WIDTH, height: HEIGHT, area: SCREEN };
        self.pictures += 1;
        self.app.seen(self.now());
        picture
    }

    fn look(&self) -> Look {
        Shot { width: WIDTH, height: HEIGHT, pixels: self.draw().to_vec() }.look()
    }
}

impl Desk for FakeDesk {
    fn observe(&mut self, picture: bool) -> Result<Observation, String> {
        if let Some(controls) = self.app.controls(self.now()) {
            let controls = tidy(controls, SCREEN);
            let seen = Observation { app: "app.exe".into(), title: "App".into(), controls, ..Observation::default() };
            if !picture && !seen.is_bare() {
                return Ok(seen);
            }
            return Ok(Observation { picture: Some(self.picture()), ..seen });
        }
        Ok(Observation { app: "app.exe".into(), title: "App".into(), picture: Some(self.picture()), ..Observation::default() })
    }

    fn target(&mut self, _: &Action, _: &Observation) -> Target {
        Target::default()
    }

    fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String> {
        let now = self.now();
        match action {
            Action::Press(_, Spot::Point(x, y), _) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                let (x, y) = picture.to_screen(*x, *y).ok_or("that's outside the picture")?;
                self.app.click(x, y, now);
            }
            Action::Press(_, Spot::Control(number), _) => {
                let control = seen.control(*number).ok_or("there's no control with that number")?;
                // As on the real desk, it's pressed where it is now, if it's still there.
                let controls = self.app.controls(now).unwrap_or_default();
                let there = controls.iter().find(|other| other.name == control.name && other.source == control.source);
                let (x, y) = there.ok_or("it's not there anymore")?.rect.center();
                self.app.click(x, y, now);
            }
            Action::Drag(stops, _) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                let place = |stop: &kitesurf::action::Stop| match stop.spot {
                    Spot::Point(x, y) => picture.to_screen(x, y).ok_or("that's outside the picture"),
                    Spot::Control(_) | Spot::Named => Err("there's no control with that number"),
                };
                let points = stops.iter().map(place).collect::<Result<Vec<_>, _>>()?;
                self.app.drag(&points, now);
            }
            Action::Hover(Spot::Point(x, y)) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                let (x, y) = picture.to_screen(*x, *y).ok_or("that's outside the picture")?;
                self.app.hover(x, y);
            }
            Action::Aim(moves, held, ..) => self.app.moved(moves, !held.is_empty()),
            Action::Type(text) => self.app.typed(text, now),
            Action::Key(chord) => self.app.key(&chord.name(), now),
            Action::Wait(seconds) => {
                let patience = self.acted.then(|| Duration::from_secs(Settings::default().wait_still.into()));
                let longest = Duration::from_secs((*seconds).into());
                self.frozen = watch::wait_for_news(&self.known, longest, patience, || self.look(), || false);
                return Ok(());
            }
            Action::Open(name, _) => {
                if !self.app.open(name, now) {
                    return Err("no installed app has that name".into());
                }
                // As on the real desk, it goes on once the window is there.
                let (began, before) = (Instant::now(), self.app.controls(now));
                while self.app.controls(self.now()) == before && began.elapsed() < Duration::from_secs(6) {
                    sleep(Duration::from_millis(30));
                }
            }
            Action::Switch(_) | Action::Place(..) => return Err("there's no window with that number".into()),
            _ => {}
        }
        self.acted = true;
        // As on the real desk.
        sleep(Duration::from_millis(40));
        Ok(())
    }

    fn settle(&mut self) -> bool {
        let mut last = Vec::new();
        let look = || {
            last = self.look().small;
            last.clone()
        };
        let still = watch::settle(look, || false);
        (self.known, self.acted) = (last, false);
        still
    }

    fn is_frozen(&mut self) -> bool {
        std::mem::take(&mut self.frozen)
    }

    fn light(&mut self, _: &Picture) -> Option<Vec<u8>> {
        Some(watch::light(self.draw()))
    }
}

pub struct Agrees;

impl Person for Agrees {
    fn show(&mut self, _: &str, _: &str) {}
    fn confirm(&mut self, _: &Check) -> bool {
        true
    }
    fn step_aside(&mut self, _: kitesurf::runner::Needs) -> bool {
        false
    }
}
