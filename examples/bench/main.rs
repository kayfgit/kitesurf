//! Measures Kitesurf on made-up apps that only exist in memory. Most give no list of controls, so everything
//! depends on pictures. It uses the real Claude and the real task loop, but never the screen, the mouse or
//! the keyboard: `cargo run --release --example bench -- [rounds] [part of an app's name]`.
//! `-- draw` only saves what the apps look like, in `target/bench`.

#[cfg(windows)]
mod apps;
#[cfg(windows)]
mod canvas;
#[cfg(windows)]
mod desk;
#[cfg(windows)]
mod listed;

#[cfg(windows)]
fn main() {
    use kitesurf::brain::{Brain, ClaudeCode, Event, Launch, Used, find_claude, grouped};
    use kitesurf::runner::{Outcome, Runner};
    use kitesurf::screen::Picture;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// Keeps what was said, to show it in one piece: two apps are tried at once.
    struct Traced(ClaudeCode, String);
    impl Brain for Traced {
        fn send(&mut self, text: &str, pictures: &[&Picture]) -> Result<(), String> {
            self.1.push_str(&format!("\n>>> {} pictures; {text}", pictures.len()));
            self.0.send(text, pictures)
        }
        fn next(&mut self, wait: Duration) -> Option<Event> {
            let event = self.0.next(wait);
            if let Some(Event::Text(piece)) = &event {
                self.1.push_str(piece);
            }
            event
        }
    }

    const LONGEST: Duration = Duration::from_secs(45);
    /// Each needs a Claude Code of its own, at about 200 MB.
    const AT_ONCE: usize = 2;

    if std::env::args().nth(1).is_some_and(|arg| arg == "draw") {
        std::fs::create_dir_all("target/bench").expect("a folder");
        for (name, app) in apps::all(0) {
            let seen = kitesurf::runner::Desk::observe(&mut desk::FakeDesk::new(app), true).expect("a screen");
            std::fs::write(format!("target/bench/{name}.jpg"), seen.picture.expect("a picture").jpeg).expect("a file");
        }
        return;
    }
    let rounds = std::env::args().nth(1).and_then(|rounds| rounds.parse().ok()).unwrap_or(3);
    let only = std::env::args().nth(2).unwrap_or_default();
    let trace = std::env::var_os("KITESURF_TRACE").is_some();
    let model = std::env::var("KITESURF_MODEL").unwrap_or_else(|_| kitesurf::settings::Settings::default().model);
    let names = apps::all(0).iter().map(|(name, _)| *name).filter(|name| name.contains(&only)).collect::<Vec<_>>();
    let jobs = (0..rounds).flat_map(|round| names.iter().map(move |name| (round, *name))).collect::<Vec<_>>();
    let (next, results) = (AtomicUsize::new(0), Mutex::new(Vec::new()));

    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE.min(jobs.len()) {
            scope.spawn(|| {
                while let Some((round, name)) = jobs.get(next.fetch_add(1, SeqCst)) {
                    let app = apps::all(*round).into_iter().find(|(other, _)| other == name).expect("the app").1;
                    let launch = Launch { program: find_claude(), model: model.clone(), system: kitesurf::prompt::system() };
                    let mut brain = Traced(ClaudeCode::start(&launch).expect("Claude Code starts"), String::new());
                    // As in the real app, where it starts while the request is being typed.
                    std::thread::sleep(Duration::from_secs(3));
                    let stop = Arc::new(AtomicBool::new(false));
                    let late = stop.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(LONGEST);
                        late.store(true, SeqCst);
                    });
                    let task = app.task();
                    let (began, mut desk) = (Instant::now(), desk::FakeDesk::new(app));
                    let mut person = desk::Agrees;
                    let outcome = Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &stop, ask_before: &kitesurf::risk::ALL }.run(&task);
                    let seconds = began.elapsed().as_secs_f64();
                    let answer = match &outcome {
                        Outcome::Done(text) => text.as_str(),
                        _ => "",
                    };
                    let (passed, turns) = (desk.app.passed(answer), brain.0.take_count());
                    let used = brain.0.used();
                    let said = if trace { brain.1.as_str() } else { "" };
                    println!(
                        "{name:8} {round}  {}  {seconds:5.1} s  {turns:2} turns  {:2} pictures  {} bad clicks  {:>7} tokens  {outcome:?}{said}",
                        if passed { "ok  " } else { "FAIL" },
                        desk.pictures,
                        desk.app.harm(),
                        grouped(used.tokens())
                    );
                    results.lock().unwrap().push((*name, passed, seconds, turns, desk.pictures, desk.app.harm(), used));
                }
            });
        }
    });

    let results = results.into_inner().unwrap();
    println!("\n| App | Passed | Seconds | Turns | Pictures | Bad clicks | Tokens | API price |\n{}", "| --- ".repeat(8) + "|");
    let line = |label: &str, runs: &[&(&str, bool, f64, u32, u32, u32, Used)]| -> Used {
        let count = runs.len().max(1) as f64;
        let mut seconds = runs.iter().map(|run| run.2).collect::<Vec<_>>();
        seconds.sort_by(f64::total_cmp);
        let mut used = Used::default();
        runs.iter().for_each(|run| used += run.6);
        println!(
            "| {label} | {}/{} | {:.1} | {:.1} | {:.1} | {} | {} | ${:.4} |",
            runs.iter().filter(|run| run.1).count(),
            runs.len(),
            seconds.get(seconds.len() / 2).copied().unwrap_or_default(),
            runs.iter().map(|run| f64::from(run.3)).sum::<f64>() / count,
            runs.iter().map(|run| f64::from(run.4)).sum::<f64>() / count,
            runs.iter().map(|run| run.5).sum::<u32>(),
            grouped(used.tokens() / runs.len().max(1) as u64),
            used.dollars / count,
        );
        used
    };
    for name in &names {
        line(name, &results.iter().filter(|run| run.0 == *name).collect::<Vec<_>>());
    }
    let used = line("all", &results.iter().collect::<Vec<_>>());
    println!("\nTokens and price are for one try. Everything together, with {model}: {used}");
}

#[cfg(not(windows))]
fn main() {}
