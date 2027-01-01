//! The thread that does the work, so that the box always answers. Claude Code is only kept running for a
//! short while after it was last needed: it takes far more memory than Kitesurf itself.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::HWND;

use kitesurf::brain::{ClaudeCode, Launch, find_claude};
use kitesurf::log;
use kitesurf::memory::{self, Task};
use kitesurf::note;
use kitesurf::notes;
use kitesurf::prompt;
use kitesurf::runner::{Check, Needs, Outcome, Person, Runner};
use kitesurf::settings::{self, Settings, Steps};
use kitesurf::win::desk::WinDesk;
use kitesurf::win::guard::{self, Guard, Pause, STOP};
use kitesurf::win::save::save;
use kitesurf::win::{Com, clock};

use crate::ui;

/// Messages after which a new conversation starts, so that old screens don't pile up.
const LONGEST_CONVERSATION: u32 = 40;

enum Job {
    /// The box opened: start Claude Code while the user is still typing.
    Prepare,
    Run {
        request: String,
        ours: Option<isize>,
    },
    Quit,
}

static JOBS: Mutex<Option<Sender<Job>>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn is_busy() -> bool {
    BUSY.load(SeqCst)
}

pub fn prepare() {
    send(Job::Prepare);
}

pub fn run(request: String, ours: Option<HWND>) {
    BUSY.store(true, SeqCst);
    STOP.store(false, SeqCst);
    send(Job::Run { request, ours: ours.map(|window| window.0 as isize) });
}

/// Ends Claude Code too, and waits for that.
pub fn quit() {
    STOP.store(true, SeqCst);
    let sender = JOBS.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(sender) = sender
        && sender.send(Job::Quit).is_ok()
    {
        // The other end is dropped once the thread is done.
        for _ in 0..100 {
            if sender.send(Job::Quit).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn send(job: Job) {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let sender = jobs.get_or_insert_with(|| {
        let (sender, receiver) = channel();
        _ = thread::Builder::new().name("worker".into()).spawn(move || work(&receiver));
        sender
    });
    _ = sender.send(job);
}

/// Claude Code with the model it was started with.
struct Running {
    brain: ClaudeCode,
    model: String,
    messages: u32,
}

fn start(model: &str) -> Result<Running, String> {
    let launch = Launch { program: find_claude(), model: model.into(), system: prompt::system() };
    Ok(Running { brain: ClaudeCode::start(&launch)?, model: model.into(), messages: 0 })
}

fn work(jobs: &Receiver<Job>) {
    let _com = Com::start();
    let mut running: Option<Running> = None;
    let mut talk = prompt::Talk::default();
    let mut keep = Duration::from_secs(Settings::load().keep_ready.into());
    loop {
        let job =
            if running.is_some() { jobs.recv_timeout(keep) } else { jobs.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match job {
            Ok(Job::Prepare) => {
                let settings = Settings::load();
                if running.is_none() {
                    // If it can't start, the request will say why.
                    running = start(&settings.model).ok();
                }
                if let Ok(mut desk) = WinDesk::new(&settings, None) {
                    desk.wake();
                }
            }
            Ok(Job::Run { request, ours }) => {
                let settings = Settings::load();
                keep = Duration::from_secs(settings.keep_ready.into());
                let ours = ours.map(|window| HWND(window as *mut _));
                let logs = settings::logs().filter(|_| settings.logs);
                let logging = logs.as_ref().map(|logs| log::begin(logs, &clock::now(), &request, settings.logs_pictures));
                note!("Kitesurf", "{}", clock::about());
                note!("request", "{request}");
                note!("settings", "{}{}", settings.model, prefixed(&settings.changes()));
                let mut noted = Noted::default();
                let outcome = do_request(&talk.say(&request), &settings, ours, &mut running, &mut noted);
                drop(logging);
                talk.heard(&outcome);
                if noted.forgot {
                    // This one still knows.
                    running = None;
                } else if let Some(path) = settings::memory() {
                    let task = Task { when: memory::now(), request, did: noted.did, end: outcome.clone() };
                    // Read again, because the request may have been to turn it off.
                    memory::keep(&path, task, &Settings::load());
                }
                // Stopped or failed in the middle of an answer; the rest of it must not end up in the next one.
                if !matches!(outcome, Outcome::Done(_) | Outcome::Question(_)) {
                    running = None;
                }
                BUSY.store(false, SeqCst);
                ui::finish(outcome);
                if let Some(logs) = logs {
                    log::clean(&logs, u64::from(settings.logs_size) * 1024 * 1024);
                }
            }
            Err(RecvTimeoutError::Timeout) => running = None,
            Ok(Job::Quit) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// On lines of their own, if there are any.
fn prefixed(changes: &str) -> String {
    if changes.is_empty() { String::new() } else { format!(", and changed from normal:\n{changes}") }
}

/// What there is to remember about a request.
#[derive(Default)]
struct Noted {
    did: Vec<String>,
    forgot: bool,
}

fn do_request(
    request: &str,
    settings: &Settings,
    ours: Option<HWND>,
    running: &mut Option<Running>,
    noted: &mut Noted,
) -> Outcome {
    let stale = |running: &mut Running| {
        running.model != settings.model || running.messages > LONGEST_CONVERSATION || !running.brain.is_ready()
    };
    if running.as_mut().is_some_and(stale) {
        *running = None;
    }
    note!("start", "Claude Code {}", if running.is_some() { "was ready" } else { "has to start first" });
    let running = match running {
        Some(running) => running,
        None => match start(&settings.model) {
            Ok(started) => running.insert(started),
            Err(reason) => return Outcome::Failed(reason),
        },
    };
    // Starts before anything is touched. If it's missing, so is Escape.
    let Some(_guard) = Guard::start() else {
        return Outcome::Failed("Windows didn't let Kitesurf watch for Escape, so nothing was done.".into());
    };
    let mut desk = match WinDesk::new(settings, ours) {
        Ok(desk) => desk,
        Err(reason) => return Outcome::Failed(reason),
    };
    // One that has been told something already knows the rest too.
    let path = settings::memory().filter(|_| running.messages == 0);
    let earlier = path.map(|path| memory::load(&path, settings, memory::now())).unwrap_or_default();
    let request = memory::with_earlier(request, &earlier, memory::now());
    let (brain, ask_before) = (&mut running.brain, settings.asks());
    let mut person = Box { pause: settings.pause(), window: ours, noted };
    let outcome = Runner { brain, desk: &mut desk, person: &mut person, stop: &STOP, ask_before }.run(&request);
    running.messages += running.brain.take_count();
    note!("used", "in this conversation so far: {}", running.brain.used_so_far());
    if matches!(outcome, Outcome::Failed(_)) {
        note!("problem", "Claude Code's own words: {}", running.brain.complaints());
    }
    outcome
}

/// The user, through the box.
struct Box<'a> {
    pause: Pause,
    window: Option<HWND>,
    noted: &'a mut Noted,
}

impl Person for Box<'_> {
    fn show(&mut self, simply: &str, exactly: &str) {
        note!("box", "{simply}");
        let every = Settings::load().box_steps == Steps::Every;
        ui::working(if every { exactly } else { simply }.into(), every);
    }

    fn confirm(&mut self, check: &Check) -> bool {
        ui::ask(check.clone());
        let yes = guard::ask();
        ui::working(if yes { "Going on" } else { "Leaving that out" }.into(), true);
        yes
    }

    fn step_aside(&mut self, needs: Needs) -> bool {
        let pause = match needs {
            Needs::Nothing => return false,
            Needs::Window => Pause { moving: false, ..self.pause },
            Needs::Hands | Needs::Moment => self.pause,
        };
        let was_used = guard::step_aside(pause, || ui::working("Paused while you use the PC".into(), true));
        if needs == Needs::Moment {
            guard::forget();
            return false;
        }
        was_used
    }

    fn settings(&self) -> Settings {
        Settings::load()
    }

    fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
        let moved = value.strip_prefix("by ").and_then(settings::point).filter(|_| name == "box_place");
        let place = moved.and_then(|by| self.window.and_then(|window| ui::moved(window, by)));
        save(name, place.as_deref().unwrap_or(value))?;
        ui::refresh();
        Ok(())
    }

    fn changed(&mut self, what: String) {
        self.noted.did.push(what);
    }

    fn forget(&mut self) {
        if let Some(path) = settings::memory() {
            memory::forget(&path);
        }
        self.noted.forgot = true;
    }

    fn notes(&self, app: &str) -> Vec<String> {
        let settings = Settings::load();
        let path = settings::notes().filter(|_| settings.notes);
        path.map(|path| notes::about(&path, app, settings.notes_most)).unwrap_or_default()
    }

    fn note(&mut self, app: &str, note: &str) -> Result<(), String> {
        let settings = Settings::load();
        let path = settings::notes().filter(|_| settings.notes).ok_or("the user has turned notes off")?;
        notes::add(&path, app, note, settings.notes_most)
    }

    fn unnote(&mut self, app: &str, number: Option<usize>) -> Result<(), String> {
        notes::remove(&settings::notes().ok_or("there are no notes")?, app, number)
    }
}
