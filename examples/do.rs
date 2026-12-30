//! Does one request from the terminal, without the box: `cargo run --release --example do -- open notepad`.
//! With `--read` it only describes the window in front, and says how long that took. Anything risky gets
//! a no, and Escape stops it. With `KITESURF_TRACE` set it also shows everything said to Claude and back;
//! `--type` types a hard text into the window in front, and shows what arrived.

#[cfg(windows)]
fn main() {
    use kitesurf::action::Action;
    use kitesurf::brain::{Brain, ClaudeCode, Event, Launch, find_claude};
    use kitesurf::runner::{Desk, Person, Runner};
    use kitesurf::screen::Picture;
    use kitesurf::win::{Com, desk::WinDesk, guard};
    use std::time::{Duration, Instant};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

    struct Terminal(Instant);
    impl Person for Terminal {
        fn show(&mut self, line: &str) {
            println!("{:6.2} s  {line}", self.0.elapsed().as_secs_f64());
        }
        fn confirm(&mut self, what: &str, why: &str) -> bool {
            println!("{:6.2} s  would ask: {what} ({why}); answering no", self.0.elapsed().as_secs_f64());
            false
        }
        fn step_aside(&mut self) -> bool {
            guard::step_aside(|| println!("        paused: you're using the PC"))
        }
    }

    struct Traced(ClaudeCode, bool);
    impl Brain for Traced {
        fn send(&mut self, text: &str, picture: Option<&Picture>) -> Result<(), String> {
            if self.1 {
                println!("\n>>> {text}<<<");
            }
            self.0.send(text, picture)
        }
        fn next(&mut self, wait: Duration) -> Option<Event> {
            let event = self.0.next(wait);
            match &event {
                Some(Event::Text(piece)) if self.1 => print!("{piece}"),
                Some(Event::End) if self.1 => println!(),
                _ => {}
            }
            event
        }
    }

    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let mut desk = WinDesk::new(Vec::new(), None).expect("the reader starts");
    let words = std::env::args().skip(1).collect::<Vec<_>>();
    if words.first().is_some_and(|word| word == "--read") {
        for _ in 0..3 {
            let began = Instant::now();
            let seen = desk.observe(false).expect("a window");
            println!("{} controls in {:.0} ms", seen.controls.len(), began.elapsed().as_secs_f64() * 1000.0);
        }
        let began = Instant::now();
        let seen = desk.observe(true).expect("a window");
        let size = seen.picture.as_ref().map_or(0, |picture| picture.jpeg.len() / 1024);
        println!("with a picture ({size} KB): {:.0} ms", began.elapsed().as_secs_f64() * 1000.0);
        let began = Instant::now();
        desk.settle();
        println!("settle: {:.0} ms", began.elapsed().as_secs_f64() * 1000.0);
        println!("{}", seen.describe());
        return;
    }
    if words.first().is_some_and(|word| word == "--type") {
        let text = "\nThe quick brown fox, 100% ok: coração, ação, €5 (a+b)! ".repeat(4) + "aabbccddeeff  1112223334\nend";
        let seen = desk.observe(false).expect("a window");
        let before = seen.controls.iter().find(|control| control.focused).map(|control| control.value.clone());
        let began = Instant::now();
        desk.perform(&Action::Type(text.clone()), &seen).expect("typing works");
        println!("typed {} characters in {:.0} ms", text.chars().count(), began.elapsed().as_secs_f64() * 1000.0);
        desk.settle();
        let seen = desk.observe(false).expect("a window");
        let after = seen.controls.iter().find(|control| control.focused).map(|control| control.value.clone());
        println!("before: {before:?}\nafter: {after:?}");
        return;
    }
    let model = std::env::var("KITESURF_MODEL").unwrap_or_else(|_| kitesurf::settings::Settings::default().model);
    let launch = Launch { program: find_claude(), model, system: kitesurf::prompt::SYSTEM.into() };
    let claude = ClaudeCode::start(&launch).expect("Claude Code starts");
    let mut brain = Traced(claude, std::env::var_os("KITESURF_TRACE").is_some());
    // In the app it starts when the box opens, so it's ready by the time a request is typed.
    std::thread::sleep(Duration::from_secs(2));
    let _guard = guard::Guard::start().expect("the guard starts");
    let mut person = Terminal(Instant::now());
    let outcome = Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &guard::STOP }.run(&words.join(" "));
    println!("{:6.2} s  {outcome:?}", person.0.elapsed().as_secs_f64());
}

#[cfg(not(windows))]
fn main() {}
