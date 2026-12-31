//! Lets Claude draw on a made-up screen, one request after the other, and saves how it looks after each in
//! `target/draw`: `cargo run --release --example draw -- "make a little house" "make it a little bigger"`.
//! It never touches the real screen. With `KITESURF_PICTURE` set, Claude gets a picture of a window as well.
//! With `KITESURF_TRACE` set it also shows what Claude wrote, and how many seconds after the request.

#[cfg(windows)]
fn main() {
    use kitesurf::action::Action;
    use kitesurf::brain::{Brain, ClaudeCode, Event, Launch, Used, find_claude};
    use kitesurf::ink::{Change, Stage};
    use kitesurf::risk::Target;
    use kitesurf::runner::{Check, Desk, Person, Runner};
    use kitesurf::screen::{Control, Observation, Picture, Rect, Role};
    use kitesurf::settings::Settings;
    use kitesurf::win::paint::paint;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    const SPACE: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };

    struct FakeDesk {
        stage: Stage,
        began: Instant,
        first: Option<f64>,
    }

    impl Desk for FakeDesk {
        fn observe(&mut self, _: bool) -> Result<Observation, String> {
            let rect = Rect { left: 1500, top: 90, right: 1590, bottom: 122 };
            let button = |name: &str, right: i32| Control {
                role: Role::Button,
                name: name.into(),
                rect: Rect { left: rect.left + right, right: rect.right + right, ..rect },
                ..Control::default()
            };
            // A small window that says little about itself, so Claude gets a picture of it too.
            if std::env::var_os("KITESURF_PICTURE").is_some() {
                let area = Rect { left: 60, top: 120, right: 836, bottom: 779 };
                let (width, height) = (area.width(), area.height());
                let mut jpeg = Vec::new();
                let white = vec![0xF4; (width * height * 4) as usize];
                let encoder = jpeg_encoder::Encoder::new(&mut jpeg, 75);
                encoder.encode(&white, width as u16, height as u16, jpeg_encoder::ColorType::Bgra).expect("a picture");
                return Ok(Observation {
                    app: "app.exe".into(),
                    title: "Letter".into(),
                    controls: vec![Control { rect: Rect { left: 318, top: 411, right: 578, bottom: 511 }, ..button("Send", 0) }],
                    drawing: self.stage.describe(),
                    picture: Some(Picture { jpeg, light: Vec::new(), width, height, area }),
                    ..Observation::default()
                });
            }
            let controls = ["Open", "Save", "Print", "Share", "Undo", "Redo"].iter().zip((-300..).step_by(100));
            Ok(Observation {
                app: "app.exe".into(),
                title: "Letter".into(),
                controls: controls.map(|(name, right)| button(name, right)).collect(),
                drawing: self.stage.describe(),
                ..Observation::default()
            })
        }
        fn target(&mut self, _: &Action, _: &Observation) -> Target {
            Target::default()
        }
        fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String> {
            let now = self.began.elapsed().as_secs_f64();
            self.first.get_or_insert(now);
            match action {
                Action::Draw(Change::Draw(draft)) => {
                    let on_picture = |x, y| seen.picture.as_ref()?.to_screen(x, y);
                    let control = |number: usize, name: Option<&str>| {
                        let number = name.map_or(Ok(number), |name| seen.meant(number, name))?;
                        seen.control(number).map(|control| control.rect).ok_or_else(|| "no such control".to_owned())
                    };
                    let shape = self.stage.place(draft, on_picture, control)?;
                    self.stage.draw(shape, now);
                    Ok(())
                }
                Action::Draw(change) => self.stage.apply(change, now),
                _ => Err("this screen can only be drawn on".into()),
            }
        }
        fn loose(&mut self, names: &[String]) -> Vec<String> {
            self.stage.loose(names)
        }
        fn settle(&mut self) -> bool {
            true
        }
        fn light(&mut self, _: &Picture) -> Option<Vec<u8>> {
            None
        }
    }

    /// Has settings of its own, away from the real ones.
    struct Quiet(Settings);
    impl Person for Quiet {
        fn settings(&self) -> Settings {
            self.0.clone()
        }
        fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
            self.0 = self.0.with(name, value).unwrap_or(self.0.clone());
            Ok(())
        }
        fn show(&mut self, _: &str, _: &str) {}
        fn confirm(&mut self, _: &Check) -> bool {
            true
        }
        fn step_aside(&mut self, _: kitesurf::runner::Needs) -> bool {
            false
        }
    }

    struct Traced(ClaudeCode, bool, Instant, String);
    impl Brain for Traced {
        fn send(&mut self, text: &str, pictures: &[&Picture]) -> Result<(), String> {
            self.2 = Instant::now();
            self.0.send(text, pictures)
        }
        fn next(&mut self, wait: Duration) -> Option<Event> {
            let event = self.0.next(wait);
            match &event {
                Some(Event::Text(piece)) if self.1 => {
                    self.3 += piece;
                    while let Some((line, rest)) = self.3.split_once('\n') {
                        println!("{:.2}\t{line}", self.2.elapsed().as_secs_f64());
                        self.3 = rest.to_owned();
                    }
                }
                Some(Event::End) if self.1 => {
                    println!("{:.2}\t{}", self.2.elapsed().as_secs_f64(), std::mem::take(&mut self.3));
                }
                _ => {}
            }
            event
        }
    }

    let mut quiet = Quiet(Settings::default());
    let model = std::env::var("KITESURF_MODEL").unwrap_or_else(|_| Settings::default().model);
    let start =
        || ClaudeCode::start(&Launch { program: find_claude(), model: model.clone(), system: kitesurf::prompt::system() });
    let mut brain =
        Traced(start().expect("Claude Code starts"), std::env::var_os("KITESURF_TRACE").is_some(), Instant::now(), String::new());
    std::thread::sleep(Duration::from_secs(3));
    kitesurf::win::paint::prepare();
    let folder = std::env::var("KITESURF_OUT").unwrap_or_else(|_| "target/draw".into());
    std::fs::create_dir_all(&folder).expect("a folder");
    let mut desk = FakeDesk { stage: Stage::new(SPACE), began: Instant::now(), first: None };
    let mut used = Used::default();
    for (index, request) in std::env::args().skip(1).enumerate() {
        // As when Claude Code was closed in between: only the drawing is still there.
        if request == "--forget" {
            used += brain.0.used();
            brain.0 = start().expect("Claude Code starts");
            std::thread::sleep(Duration::from_secs(3));
            continue;
        }
        desk.first = None;
        let asked = desk.began.elapsed().as_secs_f64();
        let stop = AtomicBool::new(false);
        let outcome =
            Runner { brain: &mut brain, desk: &mut desk, person: &mut quiet, stop: &stop, ask_before: &kitesurf::risk::ALL }
                .run(&request);
        let done = desk.began.elapsed().as_secs_f64();
        let first = desk.first.map_or(0.0, |first| first - asked);
        println!("{index} \"{request}\": first line after {first:.2} s, done after {:.2} s, {outcome:?}", done - asked);
        let (width, height) = (SPACE.width(), SPACE.height());
        let mut pixels = vec![0; (width * height * 4) as usize];
        let began = Instant::now();
        // Late enough that nothing moves anymore.
        paint(&desk.stage.marks(done + 60.0), SPACE, &mut pixels);
        println!("  painted in {:.1} ms", began.elapsed().as_secs_f64() * 1000.0);
        // Half on something dark, half on something light.
        for (at, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let back = if at as i32 % width < width / 2 { 0x24 } else { 0xF0 };
            let solid = u32::from(pixel[3]);
            pixel[..3].iter_mut().for_each(|part| *part = (u32::from(*part) + back * (255 - solid) / 255).min(255) as u8);
        }
        let encoder = jpeg_encoder::Encoder::new_file(format!("{folder}/{index}.jpg"), 85).expect("a file");
        encoder.encode(&pixels, width as u16, height as u16, jpeg_encoder::ColorType::Bgra).expect("a picture");
    }
    used += brain.0.used();
    println!("Everything together, with {model}: {used}");
}

#[cfg(not(windows))]
fn main() {}
