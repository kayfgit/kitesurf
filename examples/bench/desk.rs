//! Stands in for the PC, with a made-up app on its screen.

use std::thread::sleep;
use std::time::{Duration, Instant};

use kitesurf::action::{Action, Spot};
use kitesurf::risk::Target;
use kitesurf::runner::{Desk, Person};
use kitesurf::screen::{Observation, Picture, Rect};

use crate::apps::{App, background};
use crate::canvas::{Canvas, HEIGHT, WIDTH};

const SCREEN: Rect = Rect { left: 0, top: 0, right: WIDTH, bottom: HEIGHT };

pub struct FakeDesk {
    pub app: Box<dyn App>,
    pub pictures: u32,
    canvas: Canvas,
    began: Instant,
}

impl FakeDesk {
    pub fn new(app: Box<dyn App>) -> Self {
        Self { app, pictures: 0, canvas: Canvas::new(), began: Instant::now() }
    }

    fn now(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    fn draw(&self) -> &[u8] {
        background(&self.canvas);
        self.app.draw(&self.canvas, self.now());
        self.canvas.pixels()
    }

    /// The screen at 64 x 36, as in `WinDesk`.
    fn small(&self) -> Vec<u32> {
        let mut cells = vec![0; 64 * 36 * 3];
        for (index, pixel) in self.draw().as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index as i32 % WIDTH, index as i32 / WIDTH);
            let cell = ((y * 36 / HEIGHT) * 64 + x * 64 / WIDTH) as usize;
            for part in 0..3 {
                cells[cell * 3 + part] += u32::from(pixel[part]);
            }
        }
        cells.iter().map(|sum| sum / 440).collect()
    }
}

impl Desk for FakeDesk {
    fn observe(&mut self, picture: bool) -> Result<Observation, String> {
        let mut seen = Observation { app: "app.exe".into(), title: "App".into(), ..Observation::default() };
        if picture {
            let mut jpeg = Vec::new();
            let encoder = jpeg_encoder::Encoder::new(&mut jpeg, 75);
            encoder.encode(self.draw(), WIDTH as u16, HEIGHT as u16, jpeg_encoder::ColorType::Bgra).expect("a picture");
            seen.picture = Some(Picture { jpeg, width: WIDTH, height: HEIGHT, area: SCREEN });
            self.pictures += 1;
            self.app.seen(self.now());
        }
        Ok(seen)
    }

    fn target(&mut self, _: &Action, _: &Observation) -> Target {
        Target::default()
    }

    fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String> {
        let now = self.now();
        match action {
            Action::Press(_, Spot::Point(x, y)) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                let (x, y) = picture.to_screen(*x, *y).ok_or("that's outside the picture")?;
                self.app.click(x, y, now);
            }
            Action::Press(..) => return Err("there's no control with that number".into()),
            Action::Type(text) => self.app.typed(text, now),
            Action::Key(chord) => self.app.key(&chord.name(), now),
            Action::Wait => sleep(Duration::from_secs(1)),
            Action::Open(_) => return Err("no installed app has that name".into()),
            Action::Switch(_) => return Err("there's no window with that number".into()),
            _ => {}
        }
        // As on the real desk.
        sleep(Duration::from_millis(40));
        Ok(())
    }

    fn settle(&mut self) {
        let began = Instant::now();
        sleep(Duration::from_millis(60));
        let mut before = self.small();
        while began.elapsed() < Duration::from_millis(1500) {
            sleep(Duration::from_millis(80));
            let now = self.small();
            if now == before {
                return;
            }
            before = now;
        }
    }
}

pub struct Agrees(pub Instant, pub bool);

impl Person for Agrees {
    fn show(&mut self, line: &str) {
        if self.1 {
            println!("    {:5.2} s  {line}", self.0.elapsed().as_secs_f64());
        }
    }
    fn confirm(&mut self, _: &str, _: &str) -> bool {
        true
    }
    fn step_aside(&mut self) -> bool {
        false
    }
}
