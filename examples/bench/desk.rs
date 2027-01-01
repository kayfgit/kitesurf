//! Stands in for the PC, with a made-up app on its screen.

use std::thread::sleep;
use std::time::{Duration, Instant};

use kitesurf::action::{Action, Spot};
use kitesurf::film::Shot;
use kitesurf::risk::Target;
use kitesurf::runner::{Check, Desk, Person};
use kitesurf::screen::{Observation, Picture, Rect};
use kitesurf::watch::{self, Look};

use crate::apps::{App, background};
use crate::canvas::{Canvas, HEIGHT, WIDTH};

const SCREEN: Rect = Rect { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };

pub struct FakeDesk {
    pub app: Box<dyn App>,
    pub pictures: u32,
    canvas: Canvas,
    known: Vec<u8>,
    began: Instant,
}

impl FakeDesk {
    pub fn new(app: Box<dyn App>) -> Self {
        Self { app, pictures: 0, canvas: Canvas::new(), known: Vec::new(), began: Instant::now() }
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    fn draw(&self) -> &[u8] {
        background(&self.canvas);
        self.app.draw(&self.canvas, self.now());
        self.canvas.pixels()
    }

    fn look(&self) -> Look {
        Shot { width: WIDTH, height: HEIGHT, pixels: self.draw().to_vec() }.look()
    }
}

impl Desk for FakeDesk {
    /// Nothing is ever listed here, so there's always a picture.
    fn observe(&mut self, _: bool) -> Result<Observation, String> {
        let mut jpeg = Vec::new();
        let encoder = jpeg_encoder::Encoder::new(&mut jpeg, 75);
        let pixels = self.draw();
        encoder.encode(pixels, WIDTH as u16, HEIGHT as u16, jpeg_encoder::ColorType::Bgra).expect("a picture");
        let picture = Picture { jpeg, light: watch::light(pixels), width: WIDTH, height: HEIGHT, area: SCREEN };
        self.pictures += 1;
        self.app.seen(self.now());
        Ok(Observation { app: "app.exe".into(), title: "App".into(), picture: Some(picture), ..Observation::default() })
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
            Action::Press(..) => return Err("there's no control with that number".into()),
            Action::Drag(stops, _) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                let place = |stop: &kitesurf::action::Stop| match stop.spot {
                    Spot::Point(x, y) => picture.to_screen(x, y).ok_or("that's outside the picture"),
                    Spot::Control(_) => Err("there's no control with that number"),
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
                watch::wait_for_news(&self.known, Duration::from_secs((*seconds).into()), || self.look(), || false);
            }
            Action::Open(..) => return Err("no installed app has that name".into()),
            Action::Switch(_) | Action::Place(..) => return Err("there's no window with that number".into()),
            _ => {}
        }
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
        self.known = last;
        still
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
