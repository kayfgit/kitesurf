//! Plays docs/demo.txt, which is something Claude really drew, with Kitesurf's own drawing and box, and writes
//! every frame to the standard output as raw red, green and blue. docs/make-pictures.py turns them into the
//! animation in the README. It never touches the screen.

#[cfg(windows)]
slint::include_modules!();
#[cfg(windows)]
#[path = "../src/ui/look.rs"]
mod look;

#[cfg(windows)]
fn main() {
    use std::io::Write;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use kitesurf::action::{Action, parse_line};
    use kitesurf::ink::{Change, Stage};
    use kitesurf::screen::Rect;
    use kitesurf::settings::{Settings, point};
    use kitesurf::steady::Steady;
    use kitesurf::win::paint::paint;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter, WindowEvent};
    use slint::{ComponentHandle, PhysicalSize, PlatformError};

    const WIDE: usize = 1920;
    /// More than a screen, so that the box is below the drawing.
    const TALL: usize = 1200;
    const SPACE: Rect = Rect { left: 0, top: 0, right: WIDE as i32, bottom: 1080 };
    const FRAME: f64 = 0.05;
    const LETTER: f64 = 0.045;
    /// To read what was typed, and what came out.
    const BEFORE: f64 = 0.3;
    const AFTER: f64 = 1.3;
    const BACK: f32 = 18.0;

    struct NoScreen(Rc<MinimalSoftwareWindow>);
    impl Platform for NoScreen {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    let recording = std::fs::read_to_string("docs/demo.txt").expect("the recording");
    let mut requests: Vec<(&str, Vec<(f64, &str)>)> = Vec::new();
    for line in recording.lines() {
        if let Some(request) = line.strip_prefix("> ") {
            requests.push((request, Vec::new()));
        } else if let Some((at, said)) = line.split_once('\t') {
            requests.last_mut().expect("a request first").1.push((at.parse().expect("seconds"), said));
        }
    }

    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(NoScreen(window.clone()))).expect("the only one");
    let view = KitesurfBox::new().expect("the box");
    view.show().expect("nothing to go wrong");
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });

    let mut stage = Stage::new(SPACE);
    let mut settings = Settings::default();
    let mut steady = Steady::default();
    let began = Instant::now();
    let mut out = std::io::stdout().lock();
    let mut now = 0.0;
    // Where the middle of the box's lower edge is.
    let mut place = (WIDE as i32 / 2, TALL as i32 - 40);
    // One picture, FRAME after the one before.
    let mut frame = |stage: &mut Stage, steady: &mut Steady, settings: &Settings, place: (i32, i32), now: &mut f64| {
        if let Some(line) = steady.take(began + Duration::from_secs_f64(*now)) {
            view.set_status(line.into());
        }
        look::dress(&view, settings);
        view.set_box_width(settings.box_width as f32);
        let mut drawn = vec![0u8; WIDE * TALL * 4];
        paint(&stage.marks(*now), SPACE, &mut drawn[..WIDE * 1080 * 4]);
        let mut pixels: Vec<[f32; 3]> = drawn
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[b, g, r, solid]| [r, g, b].map(|part| f32::from(*part) + BACK * (1.0 - f32::from(*solid) / 255.0)))
            .collect();
        let mut picture = Vec::new();
        let mut area = PhysicalSize::default();
        // Twice, because the height is only known after what's in it was drawn.
        for _ in 0..2 {
            area = PhysicalSize::new(settings.box_width * 2, (view.get_content_height() * 2.0).round() as u32);
            window.set_size(area);
            slint::platform::update_timers_and_animations();
            picture = vec![PremultipliedRgbaColor::default(); (area.width * area.height) as usize];
            window.request_redraw();
            window.draw_if_needed(|renderer| _ = renderer.render(&mut picture, area.width as usize));
        }
        let (left, top) = (place.0 as usize - area.width as usize / 2, place.1 as usize - area.height as usize);
        for (at, pixel) in picture.iter().enumerate() {
            let (x, y) = (at % area.width as usize, at / area.width as usize);
            let to = &mut pixels[(top + y) * WIDE + left + x];
            let see_through = 1.0 - f32::from(pixel.alpha) / 255.0;
            let own = [pixel.red, pixel.green, pixel.blue].map(f32::from);
            *to = [0, 1, 2].map(|i| own[i] + to[i] * see_through);
        }
        let bytes: Vec<u8> = pixels.iter().flatten().map(|part| part.min(255.0) as u8).collect();
        out.write_all(&bytes).expect("someone reads the frames");
        *now += FRAME;
    };

    for (request, answer) in requests {
        for end in 0..=request.len() {
            // With the keyboard, so that the cursor goes along.
            if let Some(letter) = end.checked_sub(1).map(|start| &request[start..end]) {
                window.dispatch_event(WindowEvent::KeyPressed { text: letter.into() });
                window.dispatch_event(WindowEvent::KeyReleased { text: letter.into() });
            }
            let until = now + if end == request.len() { BEFORE } else { LETTER };
            while now < until {
                frame(&mut stage, &mut steady, &settings, place, &mut now);
            }
        }
        let asked = now;
        view.set_typed("".into());
        view.set_mode(Mode::Working);
        steady = Steady::default();
        steady.say("Thinking");
        for (at, said) in answer {
            while now < asked + at {
                frame(&mut stage, &mut steady, &settings, place, &mut now);
            }
            match parse_line(said).expect("something").expect("an action").action {
                Action::Done(text) => {
                    steady = Steady::default();
                    view.set_status(text.into());
                    view.set_mode(Mode::Finished);
                    view.invoke_focus_input();
                }
                Action::Set(name, value) => {
                    if let Some((x, y)) = value.strip_prefix("by ").and_then(point) {
                        place = (place.0 + x, place.1 + y);
                    } else {
                        let value = settings.resolve(&name, &value).expect("a setting");
                        settings = settings.with(&name, &value).expect("a setting");
                    }
                }
                Action::Draw(change) => {
                    steady.say(&change.simply());
                    match change {
                        Change::Draw(draft) => {
                            let shape = stage.place(&draft, |_, _| None, |_, _| Err("no controls".into())).expect("a place");
                            stage.draw(shape, now);
                        }
                        change => stage.apply(&change, now).expect("it's there"),
                    }
                }
                other => panic!("nothing to show for {other:?}"),
            }
        }
        let until = now + AFTER;
        while now < until {
            frame(&mut stage, &mut steady, &settings, place, &mut now);
        }
    }
}

#[cfg(not(windows))]
fn main() {}
