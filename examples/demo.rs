//! Plays docs/demo.txt, which is something Claude really drew, with Kitesurf's own drawing and box, and writes
//! every frame to the standard output as raw red, green and blue. docs/make-pictures.py turns them into the
//! animation in the README. It never touches the screen.

#[cfg(windows)]
slint::include_modules!();

#[cfg(windows)]
fn main() {
    use std::io::Write;
    use std::rc::Rc;

    use kitesurf::ink::{Change, Stage, parse};
    use kitesurf::screen::Rect;
    use kitesurf::win::paint::paint;
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter, WindowEvent};
    use slint::{ComponentHandle, PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer};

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
    view.set_hotkey("Alt+W".into());
    view.show().expect("nothing to go wrong");
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });

    let mut stage = Stage::new(SPACE);
    let mut out = std::io::stdout().lock();
    let mut now = 0.0;
    let mut frame = |stage: &mut Stage, now: f64| {
        let mut drawn = vec![0u8; WIDE * TALL * 4];
        paint(&stage.marks(now), SPACE, &mut drawn[..WIDE * 1080 * 4]);
        let mut pixels: Vec<[f32; 3]> = drawn
            .as_chunks::<4>()
            .0
            .iter()
            .map(|[b, g, r, solid]| [r, g, b].map(|part| f32::from(*part) + BACK * (1.0 - f32::from(*solid) / 255.0)))
            .collect();
        let area = PhysicalSize::new(1120, (view.get_content_height() * 2.0).round() as u32);
        window.set_size(area);
        slint::platform::update_timers_and_animations();
        let mut picture = SharedPixelBuffer::<Rgb8Pixel>::new(area.width, area.height);
        window.request_redraw();
        window.draw_if_needed(|renderer| _ = renderer.render(picture.make_mut_slice(), area.width as usize));
        // The rounded corners and the thin line around it come from Windows.
        let (left, top, round) = ((WIDE - area.width as usize) / 2, TALL - 40 - area.height as usize, 16.0);
        for (at, pixel) in picture.as_slice().iter().enumerate() {
            let (x, y) = (at % area.width as usize, at / area.width as usize);
            let beyond = |at: usize, size: u32| {
                let half = size as f32 / 2.0;
                ((at as f32 + 0.5 - half).abs() - half + round).max(0.0)
            };
            let inside = round - beyond(x, area.width).hypot(beyond(y, area.height));
            let to = &mut pixels[(top + y) * WIDE + left + x];
            let own = if inside < 2.0 { [51.0; 3] } else { [pixel.r, pixel.g, pixel.b].map(f32::from) };
            let solid = (inside + 0.5).clamp(0.0, 1.0);
            *to = [0, 1, 2].map(|i| own[i] * solid + to[i] * (1.0 - solid));
        }
        let bytes: Vec<u8> = pixels.iter().flatten().map(|part| part.min(255.0) as u8).collect();
        out.write_all(&bytes).expect("someone reads the frames");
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
                frame(&mut stage, now);
                now += FRAME;
            }
        }
        let asked = now;
        view.set_request(request.into());
        view.set_typed("".into());
        view.set_status("Reading the screen".into());
        view.set_mode(Mode::Working);
        for (at, said) in answer {
            while now < asked + at {
                frame(&mut stage, now);
                now += FRAME;
            }
            let (verb, rest) = said.split_once(' ').expect("a verb and more");
            if verb == "done" {
                view.set_status(rest.into());
                view.set_mode(Mode::Finished);
                view.invoke_focus_input();
                continue;
            }
            let change = parse(verb, rest).expect("something to draw");
            view.set_status(change.summary().into());
            match change {
                Change::Draw(draft) => {
                    let shape = stage.place(&draft, |_, _| None, |_, _| Err("no controls".into())).expect("a place");
                    stage.draw(shape, now);
                }
                change => stage.apply(&change, now).expect("it's there"),
            }
        }
        let until = now + AFTER;
        while now < until {
            frame(&mut stage, now);
            now += FRAME;
        }
    }
}

#[cfg(not(windows))]
fn main() {}
