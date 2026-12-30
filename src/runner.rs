//! Runs one request from start to finish: show Claude the screen, do what it says, show it the result.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::action::{Action, Lines, Press, Spot, Step, parse_line};
use crate::brain::{Brain, Event};
use crate::prompt;
use crate::risk::{Target, Verdict, judge};
use crate::screen::Observation;

/// The PC, as the runner needs it.
pub trait Desk {
    fn observe(&mut self, picture: bool) -> Result<Observation, String>;
    /// What an action would touch right now, for the safety rules.
    fn target(&mut self, action: &Action, seen: &Observation) -> Target;
    /// Err holds what to tell Claude.
    fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String>;
    /// Waits until the screen has stopped changing, though never for long.
    fn settle(&mut self);
}

/// The person at the PC.
pub trait Person {
    /// Shows what's happening.
    fn show(&mut self, line: &str);
    /// Asks for a yes or no, and waits for it. No if they stopped everything instead.
    fn confirm(&mut self, what: &str, why: &str) -> bool;
    /// If they're using the mouse or keyboard, waits until they've finished. True if they were.
    fn step_aside(&mut self) -> bool;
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
const LONGEST_SILENCE: Duration = Duration::from_secs(60);

pub struct Runner<'a, B, D, P> {
    pub brain: &'a mut B,
    pub desk: &'a mut D,
    pub person: &'a mut P,
    pub stop: &'a AtomicBool,
}

/// How the actions of one answer went.
#[derive(Default)]
struct Turn {
    news: Vec<String>,
    did: u32,
    look: bool,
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
        let mut message = prompt::request(task, &seen);
        let mut useless = 0;
        for _ in 0..MOST_TURNS {
            if self.stopped() {
                return Ok(Outcome::Stopped);
            }
            self.brain.send(&message, seen.picture.as_ref())?;
            let turn = self.take_turn(&seen)?;
            if let Some(outcome) = turn.outcome {
                return Ok(outcome);
            }
            useless = if turn.did == 0 && !turn.look { useless + 1 } else { 0 };
            if useless == MOST_USELESS_TURNS {
                return Ok(Outcome::Failed("Claude got stuck, so Kitesurf stopped.".into()));
            }
            self.desk.settle();
            seen = self.desk.observe(turn.look)?;
            message = prompt::update(&turn.news, &seen);
        }
        Ok(Outcome::Failed("This took too many steps, so Kitesurf stopped.".into()))
    }

    /// Reads one answer, doing each action as soon as its line is complete.
    fn take_turn(&mut self, seen: &Observation) -> Result<Turn, String> {
        let mut turn = Turn::default();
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
                    if turn.did == 0 && turn.news.is_empty() && !turn.look && turn.outcome.is_none() {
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
            Some(Err(problem)) => turn.news.push(problem),
            Some(Ok(step)) => match step.action {
                Action::Done(text) => turn.outcome = Some(Outcome::Done(text)),
                Action::Ask(text) => turn.outcome = Some(Outcome::Question(text)),
                Action::Look => turn.look = true,
                _ => self.act(&step, line.trim(), seen, turn),
            },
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
        let summary = summarize(&step.action, seen);
        match judge(&step, &self.desk.target(&step.action, seen)) {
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
            }
        }
        // The stop key may have been pressed while the rules or the person were deciding.
        if self.stopped() {
            turn.outcome = Some(Outcome::Stopped);
            return;
        }
        self.person.show(&summary);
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

/// An action in words, for the person.
pub fn summarize(action: &Action, seen: &Observation) -> String {
    let short = |text: &str| {
        let line = text.replace(['\n', '\t'], " ");
        if line.chars().count() > 48 { format!("{}…", line.chars().take(47).collect::<String>()) } else { line }
    };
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
        Action::Wait => "Wait a moment".into(),
        Action::Look => "Look closer".into(),
        Action::Done(text) | Action::Ask(text) => text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Control, Picture, Rect, Role};
    use std::collections::VecDeque;

    /// Gives prepared answers, a few characters at a time like the real one.
    struct Script {
        answers: VecDeque<&'static str>,
        events: VecDeque<Event>,
        sent: Vec<(String, bool)>,
    }

    impl Script {
        fn new(answers: &[&'static str]) -> Self {
            Self { answers: answers.iter().copied().collect(), events: VecDeque::new(), sent: Vec::new() }
        }
    }

    impl Brain for Script {
        fn send(&mut self, text: &str, picture: Option<&Picture>) -> Result<(), String> {
            self.sent.push((text.into(), picture.is_some()));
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
            Ok(Observation {
                controls: vec![control("Save"), control("Send")],
                picture: picture.then(|| Picture { jpeg: vec![0], width: 10, height: 10, area: Rect::default() }),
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
            self.done.push(action.clone());
            Ok(())
        }

        fn settle(&mut self) {}
    }

    #[derive(Default)]
    struct FakePerson {
        shown: Vec<String>,
        asked: Vec<String>,
        says_yes: bool,
        busy: VecDeque<bool>,
    }

    impl Person for FakePerson {
        fn show(&mut self, line: &str) {
            self.shown.push(line.into());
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
        Runner { brain, desk, person, stop: &AtomicBool::new(false) }.run("test")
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
        assert_eq!(brain.sent.iter().map(|(_, picture)| *picture).collect::<Vec<_>>(), [false, true, false]);
        assert_eq!(desk.done.len(), 1, "the click after look was for a screen Claude hadn't seen");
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
            fn show(&mut self, _: &str) {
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
        let outcome = Runner { brain: &mut brain, desk: &mut desk, person: &mut StopsAfterOne(&stop), stop: &stop }.run("test");
        assert_eq!(outcome, Outcome::Stopped);
        assert_eq!(desk.done.len(), 1);
    }

    #[test]
    fn a_broken_connection_is_reported() {
        let outcome = run(&mut Script::new(&[]), &mut FakeDesk::default(), &mut FakePerson::default());
        assert_eq!(outcome, Outcome::Failed("nothing left to say".into()));
    }
}
