//! The history window: past requests with what Kitesurf did and said, from the logs. It only exists while it's
//! open, and only reads as much as it shows.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use slint::{CloseRequestResponse, ComponentHandle, Model, ModelRc, Timer, VecModel};

use kitesurf::history::{self, Entry, Step};
use kitesurf::runner::Outcome;
use kitesurf::settings::{self, Settings};
use kitesurf::win::clock;

use crate::ui::{self, HistoryWindow, Line, Past, Theme, Tone};
use crate::{settings_window, worker};

/// How many are read at once.
const PAGE: usize = 30;

struct Open {
    view: HistoryWindow,
    all: Rc<VecModel<Past>>,
    /// The folder of each.
    folders: RefCell<Vec<PathBuf>>,
    /// How many were looked at, including those that couldn't be read.
    seen: RefCell<usize>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn with(action: impl FnOnce(&Open)) {
    if let Some(open) = CURRENT.with_borrow(Clone::clone) {
        action(&open);
    }
}

/// Opens the window, from any thread, or brings it to the front with what's new.
pub fn open() {
    ui::in_ui(|| {
        if CURRENT.with_borrow(Option::is_none) && create().is_err() {
            return;
        }
        with(|open| {
            open.reload();
            ui::raise(open.view.as_weak());
        });
    });
}

fn create() -> Result<(), slint::PlatformError> {
    let view = HistoryWindow::new()?;
    view.global::<Theme>().set_larger_text(Settings::load().text_size as f32 / 100.0);
    let all = Rc::new(VecModel::default());
    view.set_all(all.clone().into());
    view.on_unfold(|row| with(|open| unfold(&open.all, row as usize)));
    view.on_open_folder(|row| {
        with(|open| {
            if let Some(folder) = open.folders.borrow().get(row as usize) {
                _ = std::process::Command::new("explorer.exe").arg(folder).spawn();
            }
        });
    });
    view.on_older(|| with(Open::read_more));
    view.on_open_settings(settings_window::open);
    view.on_dismiss(close);
    view.window().on_close_requested(|| {
        close();
        CloseRequestResponse::KeepWindowShown // Until it's closed right after this.
    });
    ui::put_in_the_middle(view.window(), (view.get_first_width(), view.get_first_height()));
    view.show()?;
    CURRENT.set(Some(Rc::new(Open { view, all, folders: RefCell::default(), seen: RefCell::default() })));
    Ok(())
}

/// Frees the window, once whatever is running now is done with it.
fn close() {
    Timer::single_shot(Duration::ZERO, || {
        if let Some(open) = CURRENT.take() {
            _ = open.view.hide();
        }
    });
}

impl Open {
    fn reload(&self) {
        self.all.set_vec(Vec::new());
        self.folders.take();
        self.seen.take();
        self.view.invoke_to_top();
        self.read_more();
        unfold(&self.all, 0);
        let is_on = Settings::load().logs;
        self.view.set_logs_are_off(!is_on);
        self.view.set_nothing(nothing(is_on).into());
    }

    fn read_more(&self) {
        let Some(root) = settings::logs() else { return };
        let skip = self.seen.replace_with(|seen| *seen + PAGE);
        let (entries, more) = history::read(&root, skip, PAGE);
        let now = clock::now();
        // Only the newest one can still be going on.
        let busy = skip == 0 && worker::is_busy();
        for (row, entry) in entries.into_iter().enumerate() {
            self.all.push(past(&entry, &now, busy && row == 0));
            self.folders.borrow_mut().push(entry.folder);
        }
        self.view.set_has_older(more);
    }
}

fn nothing(is_on: bool) -> &'static str {
    if is_on {
        "Nothing yet. What you ask for from now on is listed here."
    } else {
        "The history is read from the logs, and those are turned off. Turn them on to see what you ask for from then on."
    }
}

fn unfold(all: &VecModel<Past>, row: usize) {
    if let Some(mut past) = all.row_data(row) {
        past.open = !past.open;
        all.set_row_data(row, past);
    }
}

fn past(entry: &Entry, now: &str, is_going_on: bool) -> Past {
    let (reply, tone) = match &entry.end {
        Some(Outcome::Done(text)) if text.is_empty() => ("Done", Tone::Plain),
        Some(Outcome::Done(text) | Outcome::Question(text)) => (text.as_str(), Tone::Plain),
        Some(Outcome::Failed(text)) => (text.as_str(), Tone::Bad),
        Some(Outcome::Stopped) => ("You stopped it", Tone::Quiet),
        None if is_going_on => ("Working on it", Tone::Quiet),
        None => ("It didn't get to the end", Tone::Quiet),
    };
    let steps = entry.steps.iter().map(|step| {
        let (text, tone) = match step {
            Step::Said(text) => (text, Tone::Plain),
            Step::Did(text) => (text, Tone::Quiet),
            Step::Problem(text) => (text, Tone::Bad),
        };
        Line { text: text.into(), tone }
    });
    Past {
        when: history::said(&entry.when, now).into(),
        request: entry.request.trim().into(),
        reply: reply.into(),
        tone,
        steps: ModelRc::new(VecModel::from_iter(steps)),
        open: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::drawn::{NoScreen, save};
    use slint::platform::{Key, WindowEvent};

    fn entry(when: &str, request: &str, steps: Vec<Step>, end: Option<Outcome>) -> Past {
        let entry = Entry { folder: PathBuf::new(), when: when.into(), request: request.into(), steps, end };
        past(&entry, "2026-12-31 10.00.00", false)
    }

    #[test]
    fn shows_what_was_said_and_done() {
        let screen = NoScreen::start();
        let view = HistoryWindow::new().unwrap();
        let (width, height) = (view.get_first_width() as u32, view.get_first_height() as u32);
        let all = Rc::new(VecModel::default());
        view.set_all(all.clone().into());
        view.set_nothing(nothing(false).into());
        view.set_logs_are_off(true);
        view.show().unwrap();
        save(&screen.picture(width, height), "history-nothing");

        let done = |text: &str| Some(Outcome::Done(text.into()));
        all.set_vec(vec![
            entry(
                "2026-12-31 09.41.00",
                "change my nickname on the kite server to Zara",
                vec![
                    Step::Said("I'll open the server's menu to find your profile.".into()),
                    Step::Did("Click Kite Club, server actions".into()),
                    Step::Problem("Click Edit Server Profile: it's not there anymore".into()),
                    Step::Did("Type \"Zara\"".into()),
                    Step::Did("Click Save Changes".into()),
                ],
                done("Your nickname in Kite Club is now Zara."),
            ),
            entry(
                "2026-12-31 09.30.00",
                "send Ana a hello",
                vec![Step::Did("Asked you: Send this message?\nHello!\nYou said no".into())],
                done("Left out: Press Enter"),
            ),
            entry("2026-12-30 22.15.00", "make a little house", vec![Step::Did("Draw house".into())], done("")),
            entry("2026-12-30 21.02.00", "open the big spreadsheet", vec![], Some(Outcome::Stopped)),
            entry("2026-12-28 18.20.00", "what's on my calendar", vec![], Some(Outcome::Failed("No internet.".into()))),
        ]);
        view.set_has_older(true);
        let light = |picture: &crate::ui::drawn::Picture| picture.pixels.iter().filter(|pixel| pixel.red > 200).count();
        let folded = screen.picture(width, height);
        unfold(&all, 0);
        let open = screen.picture(width, height);
        save(&open, "history-list");
        assert!(light(&folded) > 500);
        assert_ne!(
            folded.pixels.iter().map(|p| p.red).collect::<Vec<_>>(),
            open.pixels.iter().map(|p| p.red).collect::<Vec<_>>()
        );

        // It scrolls with the keyboard, and not past the end.
        let small = 300;
        let top = screen.picture(width, small);
        let press = |key: Key| {
            screen.0.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
            screen.0.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        };
        let reds = |picture: crate::ui::drawn::Picture| picture.pixels.iter().map(|p| p.red).collect::<Vec<_>>();
        let top = reds(top);
        press(Key::End);
        let end = reds(screen.picture(width, small));
        press(Key::PageDown);
        assert!(end == reds(screen.picture(width, small)) && end != top);
        press(Key::Home);
        assert!(top == reds(screen.picture(width, small)));
    }

    #[test]
    fn every_end_is_said_in_words() {
        let reply = |end, going_on| {
            let entry = Entry { folder: PathBuf::new(), when: String::new(), request: String::new(), steps: vec![], end };
            past(&entry, "", going_on).reply.to_string()
        };
        assert_eq!(reply(Some(Outcome::Done(String::new())), false), "Done");
        assert_eq!(reply(Some(Outcome::Question("Which?".into())), false), "Which?");
        assert_eq!(reply(None, true), "Working on it");
        assert_ne!(reply(None, false), reply(None, true));
    }
}
