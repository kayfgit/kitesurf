//! Does one request from the terminal, without the box: `cargo run --release --example do -- open notepad`.
//! With `--read` it only describes the window in front, and says how long that took. Anything risky gets
//! a no, and Escape stops it.

#[cfg(windows)]
fn main() {
    use std::time::{Duration, Instant};
    use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
    use wingsuit::brain::{ClaudeCode, Launch, find_claude};
    use wingsuit::runner::{Desk, Person, Runner};
    use wingsuit::win::{Com, desk::WinDesk, guard};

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
    let model = std::env::var("WINGSUIT_MODEL").unwrap_or_else(|_| wingsuit::settings::Settings::default().model);
    let launch = Launch { program: find_claude(), model, system: wingsuit::prompt::SYSTEM.into() };
    let mut brain = ClaudeCode::start(&launch).expect("Claude Code starts");
    // In the app it starts when the box opens, so it's ready by the time a request is typed.
    std::thread::sleep(Duration::from_secs(2));
    let _guard = guard::Guard::start().expect("the guard starts");
    let mut person = Terminal(Instant::now());
    let outcome = Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &guard::STOP }.run(&words.join(" "));
    println!("{:6.2} s  {outcome:?}", person.0.elapsed().as_secs_f64());
}

#[cfg(not(windows))]
fn main() {}
