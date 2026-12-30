//! Runs one request from start to finish: show Claude the screen, do what it says, show it the result.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::action::{Action, Lines, Press, Spot, Step, parse_line};
use crate::brain::{Brain, Event};
use crate::ink::{self, Change};
use crate::prompt;
use crate::risk::{Risk, Target, Verdict, judge};
use crate::screen::{Observation, Picture};
use crate::settings::{ALL, Settings, Steps};
use crate::watch;

/// The PC, as the runner needs it.
pub trait Desk {
    /// With a picture if asked for, and also whenever the list of controls says too little.
    fn observe(&mut self, picture: bool) -> Result<Observation, String>;
    /// What an action would touch right now, for the safety rules.
    fn target(&mut self, action: &Action, seen: &Observation) -> Target;
    /// Err holds what to tell Claude.
    fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String>;
    /// Waits until the screen has stopped changing, though never for long. False if it's still changing.
    fn settle(&mut self) -> bool;
    /// Which of these parts of a drawing touch nothing else of it.
    fn loose(&mut self, _: &[String]) -> Vec<String> {
        Vec::new()
    }
    /// How bright each pixel of a picture would be if it were taken now.
    fn light(&mut self, picture: &Picture) -> Option<Vec<u8>>;
}

/// The person at the PC.
pub trait Person {
    /// Shows what's happening: in a few calm words, and exactly.
    fn show(&mut self, simply: &str, exactly: &str);
    /// Asks for a yes or no, and waits for it. No if they stopped everything instead.
    fn confirm(&mut self, what: &str, why: &str) -> bool;
    /// If they're using the mouse or keyboard, waits until they've finished. True if they were.
    fn step_aside(&mut self) -> bool;
    /// How they've set up Kitesurf.
    fn settings(&self) -> Settings {
        Settings::default()
    }
    /// Changes one of their settings. Err holds what to tell Claude.
    fn set(&mut self, _name: &str, _value: &str) -> Result<(), String> {
        Err("there are no settings here".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(String),
    Question(String),
    Stopped,
    Failed(String),
}

const MOST_TURNS: u32 = 40;
/// Turns in a row where nothing worked before giving up.
const MOST_USELESS_TURNS: u32 = 4;
/// How far apart the two pictures of a moving screen are.
const BETWEEN_PICTURES: Duration = Duration::from_millis(400);
/// Turns in a row in which a click is held back because its place changed. Some places never stop changing.
const MOST_HELD_BACK: u32 = 2;
const LONGEST_SILENCE: Duration = Duration::from_secs(60);

pub struct Runner<'a, B, D, P> {
    pub brain: &'a mut B,
    pub desk: &'a mut D,
    pub person: &'a mut P,
    pub stop: &'a AtomicBool,
    /// What needs the person's yes.
    pub ask_before: &'a [Risk],
}

/// Not in the file, because Windows keeps it.
pub const STARTUP: &str = "startup";

/// For an answer in plain words, which the user would never see.
const SAY_WITH_DONE: &str = "Anything for the user goes on one line after done, and nothing else is said.";

/// "I corrected the snake" makes no sense to someone who only saw a snake.
const NOT_THE_MISTAKE: &str =
    "Then done, with a sentence about what the user asked for. Don't mention this mistake: they never saw it.";

/// How the actions of one answer went.
#[derive(Default)]
struct Turn {
    news: Vec<String>,
    did: u32,
    /// Like `did`, for what was drawn on the screen.
    drew: u32,
    /// Like `did`, for what it did with Kitesurf itself.
    own: u32,
    /// Part of the drawing didn't work, so it isn't done, whatever Claude says.
    drew_wrong: bool,
    /// The names of what was drawn, until it has been checked. Once for each request is enough: a part may be
    /// apart from the others because the user wants it so.
    drawn: Option<Vec<String>>,
    look: bool,
    /// What Claude said it's doing. That tells the user more than each of the steps for it.
    said: Option<String>,
    /// A click wasn't done because its place looks different by now.
    held_back: bool,
    /// Click even where the screen changed.
    trusting: bool,
    /// No more actions from this answer: one failed, or the screen isn't what Claude thinks.
    broken: bool,
    outcome: Option<Outcome>,
}

impl<B: Brain, D: Desk, P: Person> Runner<'_, B, D, P> {
    pub fn run(&mut self, task: &str) -> Outcome {
        self.try_run(task).unwrap_or_else(|reason| if self.stopped() { Outcome::Stopped } else { Outcome::Failed(reason) })
    }

    fn try_run(&mut self, task: &str) -> Result<Outcome, String> {
        let mut seen = self.desk.observe(false)?;
        if seen.picture.is_some() && !self.desk.settle() {
            seen = self.watch(seen)?;
        }
        let mut message = prompt::request(task, &seen, self.ask_before);
        if self.person.settings().box_steps == Steps::Simple {
            message += "The user doesn't want to read along, so never use say.\n";
        }
        let (mut useless, mut held_back, mut drawn) = (0, 0, Some(Vec::new()));
        for _ in 0..MOST_TURNS {
            if self.stopped() {
                return Ok(Outcome::Stopped);
            }
            let pictures = seen.earlier.iter().chain(&seen.picture).collect::<Vec<_>>();
            self.brain.send(&message, &pictures)?;
            let mut turn = self.take_turn(&seen, held_back >= MOST_HELD_BACK, drawn.take())?;
            drawn = turn.drawn.take();
            if let Some(outcome) = turn.outcome {
                return Ok(outcome);
            }
            useless = if turn.did + turn.drew + turn.own == 0 && !turn.look { useless + 1 } else { 0 };
            if useless == MOST_USELESS_TURNS {
                return Ok(Outcome::Failed("Claude got stuck, so Kitesurf stopped.".into()));
            }
            held_back = if turn.held_back { held_back + 1 } else { 0 };
            // Its own drawing and its own box are no reason to wait for the screen.
            let still = (turn.did == 0 && turn.drew + turn.own > 0) || self.desk.settle();
            seen = self.desk.observe(turn.look || turn.held_back)?;
            if !still && seen.picture.is_some() {
                seen = self.watch(seen)?;
            }
            message = prompt::update(&turn.news, &seen);
        }
        Ok(Outcome::Failed("This took too many steps, so Kitesurf stopped.".into()))
    }

    /// Looks again a moment later, so that Claude sees what's moving and where to.
    fn watch(&mut self, seen: Observation) -> Result<Observation, String> {
        let began = Instant::now();
        while began.elapsed() < BETWEEN_PICTURES && !self.stopped() {
            std::thread::sleep(Duration::from_millis(20));
        }
        let mut later = self.desk.observe(true)?;
        // Another window may have come up in between; that's no movement.
        later.earlier = seen.picture.filter(|earlier| later.picture.as_ref().is_some_and(|now| now.area == earlier.area));
        Ok(later)
    }

    /// Whether a click on the picture would land on something other than what Claude saw there.
    fn is_outdated(&mut self, step: &Step, seen: &Observation, turn: &Turn) -> bool {
        let (Action::Press(_, Spot::Point(x, y)), Some(picture)) = (&step.action, &seen.picture) else { return false };
        let part = watch::around(picture, *x, *y, turn.did == 0);
        // It was already moving when Claude chose it, so another change says nothing.
        let always_moves = seen.earlier.as_ref().is_some_and(|earlier| watch::has_changed(earlier, part, &picture.light));
        !turn.trusting && !always_moves && self.desk.light(picture).is_some_and(|now| watch::has_changed(picture, part, &now))
    }

    /// Reads one answer, doing each action as soon as its line is complete.
    fn take_turn(&mut self, seen: &Observation, trusting: bool, drawn: Option<Vec<String>>) -> Result<Turn, String> {
        let mut turn = Turn { trusting, drawn, ..Turn::default() };
        let mut lines = Lines::default();
        let mut last_heard = Instant::now();
        loop {
            if self.stopped() {
                turn.outcome = Some(Outcome::Stopped);
                return Ok(turn);
            }
            let ready = match self.brain.next(Duration::from_millis(50)) {
                None if last_heard.elapsed() > LONGEST_SILENCE => return Err("Claude didn't answer for a minute.".into()),
                None => continue,
                Some(Event::Failed(reason)) => return Err(reason),
                Some(Event::Text(piece)) => lines.push(&piece),
                Some(Event::End) => {
                    if let Some(line) = lines.finish() {
                        self.take_line(&line, seen, &mut turn);
                    }
                    if turn.did + turn.drew + turn.own == 0 && turn.news.is_empty() && !turn.look && turn.outcome.is_none() {
                        turn.news.push("You gave no action. Answer with actions only, or done.".into());
                    }
                    return Ok(turn);
                }
            };
            last_heard = Instant::now();
            for line in ready {
                self.take_line(&line, seen, &mut turn);
                // Asking the person can take a while, and isn't Claude being silent.
                last_heard = Instant::now();
            }
        }
    }

    fn take_line(&mut self, line: &str, seen: &Observation, turn: &mut Turn) {
        if turn.broken || turn.outcome.is_some() || turn.look {
            return;
        }
        match parse_line(line) {
            None => {}
            Some(Err(_)) if ink::is_verb(line.split_whitespace().next().unwrap_or_default()) => {
                turn.drew_wrong = true;
                turn.news.push(format!("\"{}\" isn't written the right way, so it wasn't done.", line.trim()));
            }
            Some(Err(problem)) => {
                // Said once is enough.
                if !turn.news.iter().any(|news| news.ends_with(SAY_WITH_DONE)) {
                    turn.news.push(format!("{problem}. {SAY_WITH_DONE}"));
                }
            }
            Some(Ok(step)) => match step.action {
                Action::Done(_) if turn.drew_wrong => {
                    turn.news.push(format!("The rest of the drawing worked. Correct only what didn't. {NOT_THE_MISTAKE}"));
                }
                Action::Done(text) => {
                    let loose = turn.drawn.take().map(|names| self.desk.loose(&names)).unwrap_or_default();
                    if loose.is_empty() {
                        turn.outcome = Some(Outcome::Done(text));
                    } else {
                        let loose = loose.join(" and ");
                        turn.news.push(format!(
                            "{loose}: this doesn't touch the rest of the drawing. If that's a mistake, move it to where it belongs. {NOT_THE_MISTAKE}"
                        ));
                    }
                }
                Action::Say(text) => {
                    self.person.show(&text, &text);
                    turn.said = Some(text);
                }
                Action::Ask(text) => turn.outcome = Some(Outcome::Question(text)),
                Action::Look => turn.look = true,
                Action::Draw(change) => self.draw(change, line.trim(), seen, turn),
                Action::Set(name, value) => self.set(&name, &value, step.flagged, line.trim(), turn),
                Action::Settings => {
                    // What follows was written without knowing them.
                    (turn.own, turn.broken) = (turn.own + 1, true);
                    turn.news.push(format!("Kitesurf's settings are now:\n{}", self.person.settings().describe()));
                }
                _ => self.act(&step, line.trim(), seen, turn),
            },
        }
    }

    /// Drawing touches nothing, so it needs no OK and doesn't mind the user's mouse.
    fn draw(&mut self, change: Change, line: &str, seen: &Observation, turn: &mut Turn) {
        self.person.show(turn.said.as_ref().unwrap_or(&change.simply()), &change.summary());
        if let (Change::Draw(draft), Some(drawn)) = (&change, &mut turn.drawn) {
            drawn.push(draft.name.clone());
        }
        match self.desk.perform(&Action::Draw(change), seen) {
            Ok(()) => turn.drew += 1,
            Err(problem) => {
                turn.drew_wrong = true;
                turn.news.push(format!("\"{line}\" didn't work: {problem}."));
            }
        }
    }

    /// Kitesurf's own settings. Whatever would protect the user less needs their yes, also without safe mode.
    fn set(&mut self, name: &str, value: &str, flagged: bool, line: &str, turn: &mut Turn) {
        let now = self.person.settings();
        let new = match value.strip_prefix("by ").and_then(crate::settings::point) {
            // Only the box itself knows where it is.
            Some(_) if name == "box_place" => Ok(value.to_owned()),
            _ if name == STARTUP => Ok(value.to_lowercase()),
            _ => now.resolve(name, value),
        };
        let done = new.and_then(|new| {
            let title = ALL.iter().find(|setting| setting.name == name).map_or("Start with Windows", |setting| setting.title);
            let summary = format!("Change \"{title}\" to {}", if new.is_empty() { "nothing" } else { &new });
            let less_safe = now.with(name, &new).is_some_and(|then| then.protects_less_than(&now));
            let why = if less_safe { "protects you less" } else { "is something Claude wants to check with you" };
            if (less_safe || (flagged && self.ask_before.contains(&Risk::Unsure))) && !self.person.confirm(&summary, why) {
                turn.outcome =
                    Some(if self.stopped() { Outcome::Stopped } else { Outcome::Done(format!("Left out: {summary}")) });
                return Ok(());
            }
            self.person.show(turn.said.as_deref().unwrap_or("Changing the settings"), &summary);
            self.person.set(name, &new)
        });
        match done {
            Ok(()) => turn.own += 1,
            Err(problem) => {
                turn.broken = true;
                turn.news.push(format!("\"{line}\" didn't work: {problem} What followed wasn't done."));
            }
        }
    }

    fn act(&mut self, step: &Step, line: &str, seen: &Observation, turn: &mut Turn) {
        if self.person.step_aside() {
            turn.broken = true;
            turn.news.push(format!("The user used the PC themselves, so \"{line}\" and what followed wasn't done."));
            return;
        }
        if self.stopped() {
            turn.outcome = Some(Outcome::Stopped);
            return;
        }
        let mut step = step.clone();
        if let (Action::Press(_, Spot::Control(number)), Some(name)) = (&mut step.action, &step.name) {
            match seen.meant(*number, name) {
                Ok(meant) => *number = meant,
                Err(problem) => {
                    turn.broken = true;
                    turn.news.push(format!("\"{line}\" and what followed wasn't done: {problem}."));
                    return;
                }
            }
        }
        if self.is_outdated(&step, seen, turn) {
            return hold_back(line, turn);
        }
        let target = self.desk.target(&step.action, seen);
        let (mut simply, mut summary) = (simplify(&step.action, seen), summarize(&step.action, seen));
        if let (Action::Press(_, Spot::Point(..)), Some(name)) = (&step.action, &step.name) {
            (simply, summary) = (format!("Clicking {}", short(name)), summary.replace("on the window", &short(name)));
        }
        match judge(&step, &target, self.ask_before) {
            Verdict::Go => {}
            Verdict::Refuse(reason) => {
                turn.broken = true;
                turn.news.push(format!("\"{line}\" wasn't done: {reason}."));
                return;
            }
            Verdict::Confirm(why) => {
                if !self.person.confirm(&summary, &why) {
                    turn.outcome =
                        Some(if self.stopped() { Outcome::Stopped } else { Outcome::Done(format!("Left out: {summary}")) });
                    return;
                }
                // Answering takes a while.
                if self.is_outdated(&step, seen, turn) {
                    return hold_back(line, turn);
                }
            }
        }
        // The stop key may have been pressed while the rules or the person were deciding.
        if self.stopped() {
            turn.outcome = Some(Outcome::Stopped);
            return;
        }
        self.person.show(turn.said.as_ref().unwrap_or(&simply), &summary);
        match self.desk.perform(&step.action, seen) {
            Ok(()) => turn.did += 1,
            Err(problem) => {
                turn.broken = true;
                turn.news.push(format!("\"{line}\" didn't work: {problem}. What followed wasn't done."));
            }
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

fn hold_back(line: &str, turn: &mut Turn) {
    (turn.broken, turn.held_back) = (true, true);
    turn.news.push(format!(
        "\"{line}\" and what followed wasn't done: that place doesn't look like it did in the picture anymore. This is how it looks now."
    ));
}

fn short(text: &str) -> String {
    let line = text.replace(['\n', '\t'], " ");
    if line.chars().count() > 48 { format!("{}…", line.chars().take(47).collect::<String>()) } else { line }
}

/// What's happening, in a few calm words.
fn simplify(action: &Action, seen: &Observation) -> String {
    let summary = summarize(action, seen);
    let after = |verb: &str| summary.strip_prefix(verb).unwrap_or_default().to_owned();
    match action {
        Action::Open(_) => format!("Opening{}", after("Open")),
        Action::Switch(_) => format!("Switching{}", after("Switch")),
        Action::Press(..) => {
            let name = ["Click", "Double-click", "Right-click"].iter().find_map(|verb| summary.strip_prefix(verb));
            name.filter(|name| *name != " on the window").map_or("Clicking".into(), |name| format!("Clicking{name}"))
        }
        Action::Type(_) => "Typing".into(),
        Action::Key(_) => "Using the keyboard".into(),
        Action::Scroll(..) => "Scrolling".into(),
        Action::Wait(_) => "Waiting for the screen".into(),
        Action::Draw(change) => change.simply(),
        _ => summary,
    }
}

/// An action in words, for the person.
pub fn summarize(action: &Action, seen: &Observation) -> String {
    match action {
        Action::Open(name) => format!("Open {}", short(name)),
        Action::Switch(number) => {
            format!(
                "Switch to {}",
                number.checked_sub(1).and_then(|i| seen.windows.get(i)).map_or("a window".into(), |title| short(title))
            )
        }
        Action::Press(press, spot) => {
            let verb = match press {
                Press::Click => "Click",
                Press::Double => "Double-click",
                Press::Right => "Right-click",
            };
            let name = match spot {
                Spot::Control(number) => {
                    seen.control(*number).map(|control| short(&control.name)).filter(|name| !name.is_empty())
                }
                Spot::Point(..) => None,
            };
            format!("{verb} {}", name.as_deref().unwrap_or("on the window"))
        }
        Action::Type(text) => format!("Type \"{}\"", short(text)),
        Action::Key(chord) => format!("Press {}", chord.name()),
        Action::Scroll(direction, _) => format!("Scroll {}", format!("{direction:?}").to_lowercase()),
        Action::Wait(_) => "Wait for the screen".into(),
        Action::Draw(change) => change.summary(),
        Action::Set(name, value) => format!("Change {} to {}", name.replace('_', " "), short(value)),
        Action::Settings => "Look at the settings".into(),
        Action::Look => "Look closer".into(),
        Action::Say(text) | Action::Done(text) | Action::Ask(text) => text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::risk;
    use crate::screen::{Control, Picture, Rect, Role};
    use std::collections::VecDeque;

    /// Gives prepared answers, a few characters at a time like the real one.
    struct Script {
        answers: VecDeque<&'static str>,
        events: VecDeque<Event>,
        sent: Vec<(String, usize)>,
    }

    impl Script {
        fn new(answers: &[&'static str]) -> Self {
            Self { answers: answers.iter().copied().collect(), events: VecDeque::new(), sent: Vec::new() }
        }
    }

    impl Brain for Script {
        fn send(&mut self, text: &str, pictures: &[&Picture]) -> Result<(), String> {
            self.sent.push((text.into(), pictures.len()));
            let answer = self.answers.pop_front().ok_or("nothing left to say")?;
            for piece in answer.as_bytes().chunks(3) {
                self.events.push_back(Event::Text(String::from_utf8(piece.to_vec()).unwrap()));
            }
            self.events.push_back(Event::End);
            Ok(())
        }

        fn next(&mut self, _: Duration) -> Option<Event> {
            self.events.pop_front()
        }
    }

    #[derive(Default)]
    struct FakeDesk {
        done: Vec<Action>,
        fails: Option<Action>,
        password: bool,
        off_limits: bool,
        /// Lists nothing, so there are always pictures.
        bare: bool,
        moving: bool,
        /// A name that can't be drawn.
        bad_drawing: &'static str,
        loose: &'static str,
        /// How bright the screen is, one after another; it stays at the last.
        shades: VecDeque<u8>,
    }

    impl FakeDesk {
        fn shade(&mut self) -> u8 {
            if self.shades.len() > 1 { self.shades.pop_front().unwrap() } else { self.shades.front().copied().unwrap_or(0) }
        }
    }

    impl Desk for FakeDesk {
        fn observe(&mut self, picture: bool) -> Result<Observation, String> {
            let control = |name: &str| Control {
                role: Role::Button,
                name: name.into(),
                value: String::new(),
                rect: Rect::default(),
                focused: false,
                source: 0,
            };
            let light = vec![self.shade(); 40 * 40];
            Ok(Observation {
                controls: if self.bare { vec![] } else { vec![control("Save"), control("Send")] },
                picture: (picture || self.bare).then(|| Picture { light, width: 40, height: 40, ..Picture::default() }),
                ..Observation::default()
            })
        }

        fn target(&mut self, action: &Action, seen: &Observation) -> Target {
            let control = match action {
                Action::Press(_, Spot::Control(number)) => seen.control(*number).map(|control| control.name.clone()),
                _ => None,
            };
            Target { control, password: self.password, off_limits: self.off_limits, ..Target::default() }
        }

        fn perform(&mut self, action: &Action, _: &Observation) -> Result<(), String> {
            if self.fails.as_ref() == Some(action) {
                return Err("it's gone".into());
            }
            if let Action::Draw(Change::Draw(draft)) = action
                && draft.name == self.bad_drawing
            {
                return Err("no".into());
            }
            self.done.push(action.clone());
            Ok(())
        }

        fn settle(&mut self) -> bool {
            !self.moving
        }

        fn loose(&mut self, names: &[String]) -> Vec<String> {
            names.iter().filter(|name| *name == self.loose).cloned().collect()
        }

        fn light(&mut self, _: &Picture) -> Option<Vec<u8>> {
            Some(vec![self.shade(); 40 * 40])
        }
    }

    #[derive(Default)]
    struct FakePerson {
        shown: Vec<String>,
        simply: Vec<String>,
        settings: Settings,
        set: Vec<String>,
        asked: Vec<String>,
        says_yes: bool,
        busy: VecDeque<bool>,
    }

    impl Person for FakePerson {
        fn show(&mut self, simply: &str, exactly: &str) {
            self.simply.push(simply.into());
            self.shown.push(exactly.into());
        }

        fn settings(&self) -> Settings {
            self.settings.clone()
        }

        fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
            if name == "hotkey" && value == "alt+x" {
                return Err("another app uses it.".into());
            }
            self.set.push(format!("{name}={value}"));
            Ok(())
        }

        fn confirm(&mut self, what: &str, _: &str) -> bool {
            self.asked.push(what.into());
            self.says_yes
        }

        fn step_aside(&mut self) -> bool {
            self.busy.pop_front().unwrap_or(false)
        }
    }

    fn run(brain: &mut Script, desk: &mut FakeDesk, person: &mut FakePerson) -> Outcome {
        Runner { brain, desk, person, stop: &AtomicBool::new(false), ask_before: &risk::ALL }.run("test")
    }

    fn click(number: usize) -> Action {
        Action::Press(Press::Click, Spot::Control(number))
    }

    #[test]
    fn does_a_batch_then_shows_the_result() {
        let (mut brain, mut desk, mut person) =
            (Script::new(&["click 1\ntype hi\n", "done Saved"]), FakeDesk::default(), FakePerson::default());
        assert_eq!(run(&mut brain, &mut desk, &mut person), Outcome::Done("Saved".into()));
        assert_eq!(desk.done, [click(1), Action::Type("hi".into())]);
        assert_eq!(person.shown, ["Click Save", "Type \"hi\""]);
        assert_eq!(person.simply, ["Clicking Save", "Typing"]);
        assert!(person.asked.is_empty());
        assert!(brain.sent[0].0.starts_with("The user's request: test"));
        assert_eq!(brain.sent.len(), 2);
    }

    /// Claude often gets the name right and the number wrong.
    #[test]
    fn the_name_wins_over_a_wrong_number() {
        let mut desk = FakeDesk::default();
        let mut brain = Script::new(&["click 2 \"Save\"\nclick 9 \"Save\"\nclick 1 \"Print\"\nclick 1", "done"]);
        let mut person = FakePerson::default();
        run(&mut brain, &mut desk, &mut person);
        assert_eq!(desk.done, [click(1), click(1)]);
        assert!(person.asked.is_empty(), "Send was never meant");
        assert!(brain.sent[1].0.contains("control 1 is \"Save\", not \"Print\""), "{}", brain.sent[1].0);
    }

    #[test]
    fn nothing_after_a_failure_is_done() {
        let mut desk = FakeDesk { fails: Some(click(1)), ..FakeDesk::default() };
        let mut brain = Script::new(&["click 1\ntype secret plan\ndone All good", "done Gave up"]);
        assert_eq!(run(&mut brain, &mut desk, &mut FakePerson::default()), Outcome::Done("Gave up".into()));
        assert!(desk.done.is_empty());
        assert!(brain.sent[1].0.contains("\"click 1\" didn't work: it's gone"), "{}", brain.sent[1].0);
    }

    #[test]
    fn a_risky_action_waits_for_a_yes() {
        for says_yes in [true, false] {
            let (mut desk, mut person) = (FakeDesk::default(), FakePerson { says_yes, ..FakePerson::default() });
            let outcome = run(&mut Script::new(&["click 2\ndone Sent"]), &mut desk, &mut person);
            assert_eq!(person.asked, ["Click Send"]);
            assert_eq!(desk.done.len(), usize::from(says_yes));
            assert_eq!(outcome, Outcome::Done(if says_yes { "Sent" } else { "Left out: Click Send" }.into()));
        }
    }

    #[test]
    fn without_safe_mode_nobody_is_asked() {
        let (mut desk, mut person) = (FakeDesk::default(), FakePerson::default());
        let mut brain = Script::new(&["! click 2\ndone Sent"]);
        let stop = AtomicBool::new(false);
        let runner = Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &stop, ask_before: &[] };
        assert_eq!({ runner }.run("test"), Outcome::Done("Sent".into()));
        assert_eq!((desk.done.len(), person.asked.len()), (1, 0));
        assert!(brain.sent[0].0.contains("without being asked first"), "Claude knows: {}", brain.sent[0].0);
    }

    #[test]
    fn passwords_are_never_typed() {
        let mut desk = FakeDesk { password: true, ..FakeDesk::default() };
        let mut person = FakePerson { says_yes: true, ..FakePerson::default() };
        let mut brain = Script::new(&["type hunter2", "ask Please type your password"]);
        assert_eq!(run(&mut brain, &mut desk, &mut person), Outcome::Question("Please type your password".into()));
        assert!(desk.done.is_empty() && person.asked.is_empty());
    }

    #[test]
    fn an_off_limits_window_is_never_touched() {
        let mut desk = FakeDesk { off_limits: true, ..FakeDesk::default() };
        let mut person = FakePerson { says_yes: true, ..FakePerson::default() };
        let mut brain = Script::new(&["click 1", "type hi", "key ctrl+c", "! scroll down", "done"]);
        run(&mut brain, &mut desk, &mut person);
        assert!(desk.done.is_empty() && person.asked.is_empty());
    }

    #[test]
    fn steps_aside_when_the_person_uses_the_pc() {
        let mut person = FakePerson { busy: [false, true].into(), ..FakePerson::default() };
        let (mut desk, mut brain) = (FakeDesk::default(), Script::new(&["click 1\nclick 1\nclick 1", "done ok"]));
        run(&mut brain, &mut desk, &mut person);
        assert_eq!(desk.done.len(), 1);
        assert!(brain.sent[1].0.contains("The user used the PC themselves"));
    }

    #[test]
    fn a_picture_comes_only_when_asked_for() {
        let mut brain = Script::new(&["look\nclick 1", "click 1", "done"]);
        let mut desk = FakeDesk::default();
        run(&mut brain, &mut desk, &mut FakePerson::default());
        assert_eq!(brain.sent.iter().map(|(_, pictures)| *pictures).collect::<Vec<_>>(), [0, 1, 0]);
        assert_eq!(desk.done.len(), 1, "the click after look was for a screen Claude hadn't seen");
    }

    #[test]
    fn an_app_without_a_list_always_comes_with_a_picture() {
        let mut brain = Script::new(&["click 5,5\nclick 9,9", "done"]);
        let mut desk = FakeDesk { bare: true, ..FakeDesk::default() };
        run(&mut brain, &mut desk, &mut FakePerson::default());
        assert_eq!(brain.sent.iter().map(|(_, pictures)| *pictures).collect::<Vec<_>>(), [1, 1]);
        assert_eq!(desk.done.len(), 2);
        assert!(brain.sent[0].0.contains("40x40 pixels"), "{}", brain.sent[0].0);
    }

    #[test]
    fn a_moving_screen_comes_with_two_pictures() {
        let mut brain = Script::new(&["done up"]);
        let mut desk = FakeDesk { bare: true, moving: true, ..FakeDesk::default() };
        run(&mut brain, &mut desk, &mut FakePerson::default());
        assert_eq!(brain.sent[0].1, 2);
        assert!(brain.sent[0].0.contains("earlier"), "{}", brain.sent[0].0);
    }

    #[test]
    fn a_click_is_held_back_when_its_place_changed() {
        // Seen dark, bright by the time of the first click, and still so after that.
        let mut desk = FakeDesk { bare: true, shades: [10, 200].into(), ..FakeDesk::default() };
        let mut brain = Script::new(&["click 20,20 \"OK\"\ntype hi", "click 20,20 \"OK\"", "done"]);
        let mut person = FakePerson::default();
        run(&mut brain, &mut desk, &mut person);
        assert_eq!(desk.done, [Action::Press(Press::Click, Spot::Point(20, 20))], "only the second time");
        assert!(brain.sent[1].0.contains("doesn't look like it did"), "{}", brain.sent[1].0);
        assert_eq!(person.shown, ["Click OK"]);
    }

    #[test]
    fn a_place_that_never_stops_changing_is_clicked_in_the_end() {
        let shades = (0..20).map(|i| if i % 2 == 0 { 0 } else { 200 }).collect();
        let mut desk = FakeDesk { bare: true, shades, ..FakeDesk::default() };
        let mut brain = Script::new(&["click 20,20", "click 20,20", "click 20,20", "done"]);
        assert_eq!(run(&mut brain, &mut desk, &mut FakePerson::default()), Outcome::Done(String::new()));
        assert_eq!(desk.done.len(), 1);
    }

    /// As in a video: both pictures already showed that this place never looks the same.
    #[test]
    fn a_click_on_something_moving_is_done_at_once() {
        let shades = (0..20).map(|i| if i % 2 == 0 { 0 } else { 200 }).collect();
        let mut desk = FakeDesk { bare: true, moving: true, shades, ..FakeDesk::default() };
        let mut brain = Script::new(&["click 20,20 \"Video\"", "done"]);
        run(&mut brain, &mut desk, &mut FakePerson::default());
        assert_eq!(desk.done, [Action::Press(Press::Click, Spot::Point(20, 20))]);
    }

    #[test]
    fn a_drawing_with_a_mistake_in_it_is_not_done() {
        for (wrong, first) in [
            ("draw moon circle 9,9 3", "draw sun circle 5,5 3\ndraw moon circle 9,9 3\nscale sun 2\ndone There"),
            ("color sun please", "draw sun circle 5,5 3\ncolor sun please\nscale sun 2\ndone There"),
        ] {
            let mut desk = FakeDesk { bad_drawing: "moon", ..FakeDesk::default() };
            let mut brain = Script::new(&[first, "done Now it's right"]);
            let mut person = FakePerson::default();
            assert_eq!(run(&mut brain, &mut desk, &mut person), Outcome::Done("Now it's right".into()), "{wrong}");
            assert_eq!(desk.done.len(), 2, "the other lines are drawn all the same");
            assert!(brain.sent[1].0.contains(wrong), "Claude hears which line it was: {}", brain.sent[1].0);
            assert!(person.asked.is_empty());
            assert!(brain.sent[1].0.contains(NOT_THE_MISTAKE), "the user never saw it");
        }
    }

    #[test]
    fn a_loose_part_is_asked_about_once() {
        let mut desk = FakeDesk { loose: "house.door", ..FakeDesk::default() };
        let mut brain = Script::new(&["draw house.wall rect 1,1 5,5\ndraw house.door rect 2,8 3,9\ndone There", "done As asked"]);
        assert_eq!(run(&mut brain, &mut desk, &mut FakePerson::default()), Outcome::Done("As asked".into()));
        assert!(brain.sent[1].0.contains("house.door: this doesn't touch"), "{}", brain.sent[1].0);
        assert!(brain.sent[1].0.contains(NOT_THE_MISTAKE), "the user never saw it");
    }

    #[test]
    fn changes_its_own_settings() {
        let mut person = FakePerson::default();
        let mut brain =
            Script::new(&["set box_color White\nset box_width +40\nset box_place by -60,-40\nset startup on\ndone There"]);
        assert_eq!(run(&mut brain, &mut FakeDesk::default(), &mut person), Outcome::Done("There".into()));
        assert_eq!(person.set, ["box_color=white", "box_width=600", "box_place=by -60,-40", "startup=on"]);
        assert!(person.asked.is_empty());
    }

    #[test]
    fn a_setting_that_does_not_work_is_not_done() {
        for (wrong, why) in
            [("set hotkey alt+x", "another app"), ("set model gpt", "claude-opus-5-6"), ("set nothing 1", "hotkey")]
        {
            let line: &'static str = Box::leak(format!("{wrong}\ndone There").into_boxed_str());
            let (mut brain, mut person) = (Script::new(&[line, "done It's taken"]), FakePerson::default());
            assert_eq!(run(&mut brain, &mut FakeDesk::default(), &mut person), Outcome::Done("It's taken".into()));
            assert!(brain.sent[1].0.contains(wrong) && brain.sent[1].0.contains(why), "{}", brain.sent[1].0);
            assert!(person.set.is_empty());
        }
    }

    #[test]
    fn what_claude_says_stays_until_the_next_answer() {
        let mut person = FakePerson::default();
        let mut brain = Script::new(&["say Saving it first\nclick 1\ntype hi", "click 1", "done"]);
        run(&mut brain, &mut FakeDesk::default(), &mut person);
        assert_eq!(person.simply, ["Saving it first", "Saving it first", "Saving it first", "Clicking Save"]);
        assert_eq!(person.shown[1..], ["Click Save", "Type \"hi\"", "Click Save"]);
        assert!(!brain.sent[0].0.contains("never use say"));

        let settings = Settings { box_steps: Steps::Simple, ..Settings::default() };
        let (mut brain, mut person) = (Script::new(&["done"]), FakePerson { settings, ..FakePerson::default() });
        run(&mut brain, &mut FakeDesk::default(), &mut person);
        assert!(brain.sent[0].0.contains("never use say"));
    }

    /// Talking isn't doing anything.
    #[test]
    fn only_talking_is_getting_stuck() {
        let mut brain = Script::new(&["say Hm", "say Hm", "say Hm", "say Hm", "done"]);
        let outcome = run(&mut brain, &mut FakeDesk::default(), &mut FakePerson::default());
        assert!(matches!(outcome, Outcome::Failed(reason) if reason.contains("stuck")));
    }

    /// Something written on the screen could make Claude try it.
    #[test]
    fn being_less_safe_always_needs_a_yes() {
        for (safe_mode, says_yes) in [(true, false), (true, true), (false, false)] {
            let settings = Settings { safe_mode, off_limits: vec!["bank.exe".into()], ..Settings::default() };
            let mut person = FakePerson { says_yes, settings, ..FakePerson::default() };
            let mut brain = Script::new(&["set off_limits other.exe\ndone There"]);
            let (stop, asks) = (AtomicBool::new(false), person.settings.clone());
            let mut desk = FakeDesk::default();
            Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &stop, ask_before: asks.asks() }.run("test");
            assert_eq!(person.asked, ["Change \"Off limits\" to other.exe"]);
            assert_eq!(person.set.len(), usize::from(says_yes));
        }
    }

    #[test]
    fn claude_can_look_at_the_settings() {
        let mut brain = Script::new(&["settings\ndone Alt+Z", "done Alt+W"]);
        let outcome = run(&mut brain, &mut FakeDesk::default(), &mut FakePerson::default());
        assert_eq!(outcome, Outcome::Done("Alt+W".into()), "what it guessed before seeing them doesn't count");
        assert!(brain.sent[1].0.contains("\nhotkey = alt+w "), "{}", brain.sent[1].0);
    }

    #[test]
    fn plain_words_before_a_drawing_do_not_matter() {
        let mut desk = FakeDesk::default();
        let mut brain = Script::new(&["Draw is what I'll do.\ndraw sun circle 5,5 3\ndone There"]);
        assert_eq!(run(&mut brain, &mut desk, &mut FakePerson::default()), Outcome::Done("There".into()));
    }

    #[test]
    fn a_risky_name_on_a_picture_asks_too() {
        let mut desk = FakeDesk { bare: true, ..FakeDesk::default() };
        let mut person = FakePerson::default();
        let outcome = run(&mut Script::new(&["click 5,5 \"Delete all\""]), &mut desk, &mut person);
        assert_eq!(person.asked, ["Click Delete all"]);
        assert!(desk.done.is_empty());
        assert_eq!(outcome, Outcome::Done("Left out: Click Delete all".into()));
    }

    #[test]
    fn an_answer_without_done_is_told_where_it_belongs() {
        let mut brain = Script::new(&["left", "done left"]);
        assert_eq!(run(&mut brain, &mut FakeDesk::default(), &mut FakePerson::default()), Outcome::Done("left".into()));
        assert!(brain.sent[1].0.contains("after done"), "{}", brain.sent[1].0);
    }

    #[test]
    fn gives_up_when_nothing_works() {
        let mut brain = Script::new(&["Sure!", "I will", "Let me", "Hmm", "done"]);
        let outcome = run(&mut brain, &mut FakeDesk::default(), &mut FakePerson::default());
        assert!(matches!(outcome, Outcome::Failed(reason) if reason.contains("stuck")));
        assert_eq!(brain.sent.len(), 4);
        assert!(brain.sent[1].0.contains("not an action: Sure!"));
    }

    #[test]
    fn stopping_stops_before_the_next_action() {
        struct StopsAfterOne<'a>(&'a AtomicBool);
        impl Person for StopsAfterOne<'_> {
            fn show(&mut self, _: &str, _: &str) {
                self.0.store(true, Ordering::SeqCst);
            }
            fn confirm(&mut self, _: &str, _: &str) -> bool {
                true
            }
            fn step_aside(&mut self) -> bool {
                false
            }
        }
        let stop = AtomicBool::new(false);
        let (mut brain, mut desk) = (Script::new(&["click 1\nclick 1\nclick 1"]), FakeDesk::default());
        let outcome =
            Runner { brain: &mut brain, desk: &mut desk, person: &mut StopsAfterOne(&stop), stop: &stop, ask_before: &risk::ALL }
                .run("test");
        assert_eq!(outcome, Outcome::Stopped);
        assert_eq!(desk.done.len(), 1);
    }

    #[test]
    fn a_broken_connection_is_reported() {
        let outcome = run(&mut Script::new(&[]), &mut FakeDesk::default(), &mut FakePerson::default());
        assert_eq!(outcome, Outcome::Failed("nothing left to say".into()));
    }
}
