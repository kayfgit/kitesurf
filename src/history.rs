//! What was asked for before, and what came of it, read back from the logs. Nothing is written for it, so
//! without logs there's no history.

use std::path::{Path, PathBuf};

use crate::action::{Action, parse_line};
use crate::log;
use crate::runner::{Outcome, summarize};
use crate::screen::Observation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// What Claude said it's doing and why.
    Said(String),
    Did(String),
    /// Something that didn't work or wasn't done.
    Problem(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub folder: PathBuf,
    /// Such as "2026-12-30 14.22.05".
    pub when: String,
    pub request: String,
    pub steps: Vec<Step>,
    /// None if it's still going on, or Kitesurf was closed in the middle.
    pub end: Option<Outcome>,
}

/// Some requests, newest first, after leaving out the first ones. Also says whether there are older ones.
pub fn read(root: &Path, skip: usize, most: usize) -> (Vec<Entry>, bool) {
    let mut folders = log::requests(root);
    folders.reverse();
    let more = folders.len() > skip + most;
    (folders.into_iter().skip(skip).take(most).filter_map(entry).collect(), more)
}

fn entry(folder: PathBuf) -> Option<Entry> {
    let text = std::fs::read(folder.join("log.txt")).ok()?;
    let when = folder.file_name()?.to_str()?.get(..19)?.to_owned();
    let mut entry = Entry { folder, when, request: String::new(), steps: Vec::new(), end: None };
    let mut asked = String::new();
    for (kind, text) in lines(&String::from_utf8_lossy(&text)) {
        match kind.as_str() {
            "request" => entry.request = text,
            "Claude" => entry.steps.extend(told(&text)),
            "did" => entry.steps.push(match text.split_once(": PROBLEM, ") {
                Some((what, problem)) => Step::Problem(format!("{what}: {problem}")),
                None => Step::Did(text.trim_end_matches(": worked").into()),
            }),
            "asks" => asked = text.lines().filter(|line| !line.trim().is_empty()).collect::<Vec<_>>().join("\n"),
            "answer" => {
                let said = if text == "yes" { "You said yes" } else { "You said no" };
                entry.steps.push(Step::Did(format!("Asked you: {}\n{said}", std::mem::take(&mut asked))));
            }
            "paused" => entry.steps.push(Step::Problem("Waited, because you were using the PC".into())),
            "refused" => entry.steps.push(Step::Problem(format!("Not allowed: {text}"))),
            "end" => entry.end = outcome(&text),
            _ => {}
        }
    }
    // The same thing twice in a row says nothing new.
    entry.steps.dedup();
    Some(entry)
}

/// What each line of a log is about, with the lines that belong to it.
fn lines(text: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.starts_with('|') {
            if let Some((_, text)) = all.last_mut() {
                *text += "\n";
                *text += line.get(22..).unwrap_or_default();
            }
        } else if let Some((_, rest)) = line.trim_start().split_once("  ") {
            // The kind takes nine letters, or more if it has more, and "to Claude" has a space in it.
            let end = rest.char_indices().nth(9).map_or(rest.len(), |(at, _)| at);
            all.push((rest[..end].trim_end().into(), rest[end..].trim_start().into()));
        }
    }
    all
}

/// What isn't written down as done: what Claude said, drew, or changed about Kitesurf.
fn told(line: &str) -> Option<Step> {
    if line.ends_with("(skipped)") {
        return None;
    }
    match parse_line(line)?.ok()?.action {
        Action::Say(text) => Some(Step::Said(text)),
        action @ (Action::Draw(_) | Action::Set(..)) => Some(Step::Did(summarize(&action, &Observation::default()))),
        _ => None,
    }
}

/// An outcome as `{:?}` writes it.
fn outcome(text: &str) -> Option<Outcome> {
    let inside = |name: &str| text.strip_prefix(name)?.strip_prefix("(\"")?.strip_suffix("\")").map(unescaped);
    inside("Done")
        .map(Outcome::Done)
        .or_else(|| inside("Question").map(Outcome::Question))
        .or_else(|| inside("Failed").map(Outcome::Failed))
        .or_else(|| (text == "Stopped").then_some(Outcome::Stopped))
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match rest.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => {}
            // As in \u{200b}: a letter that can't be seen.
            Some('u') => {
                let code = rest.by_ref().skip(1).take_while(|c| *c != '}').collect::<String>();
                out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// "2026-12-30 14.22.05" as people say it. `now` looks the same.
pub fn said(when: &str, now: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let parts = |text: &str| {
        let mut numbers = text.split(['-', ' ', '.']).map(|part| part.parse::<i64>().ok());
        Some([numbers.next()??, numbers.next()??, numbers.next()??, numbers.next()??, numbers.next()??])
    };
    let (Some([year, month, day, hour, minute]), Some([this_year, this_month, today, ..])) = (parts(when), parts(now)) else {
        return when.into();
    };
    let ago = days(this_year, this_month, today) - days(year, month, day);
    let name = usize::try_from(month - 1).ok().and_then(|month| MONTHS.get(month)).unwrap_or(&"");
    let date = match ago {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ if year == this_year => format!("{day} {name}"),
        _ => format!("{day} {name} {year}"),
    };
    format!("{date}, {hour:02}:{minute:02}")
}

/// Counted from some day long ago. A year starts in March here, so that the odd day comes last.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = if month < 3 { (year - 1, month + 9) } else { (year, month - 3) };
    365 * year + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::note;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("kitesurf-history-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Written by the real log, so that a change there can't break this unnoticed.
    #[test]
    fn reads_what_the_log_wrote() {
        let root = folder("reads");
        let end = Outcome::Done("Não consegui: \"mira\"\nC:\\a\tb".into());
        {
            let _log = log::begin(&root, "2026-12-30 23.56.01", "play\n\nthis: game", true);
            note!("Kitesurf", "0.1.0");
            note!("request", "play\n\nthis: game");
            note!("to Claude", "The user's request: play\nsay not this");
            note!("Claude", "say Vou tacar a bola 14.");
            note!("box", "Vou tacar a bola 14.");
            note!("did", "Drag on the window: worked");
            note!("did", "Click Save: PROBLEM, it's gone");
            note!("Claude", "draw sun circle 100,100 50 yellow");
            note!("Claude", "set box_width 700");
            note!("Claude", "say never seen   (skipped)");
            note!("asks", "Send this message?\nHi all\nIn \"general\".");
            note!("answer", "no");
            note!("paused", "the user used the PC, so this wasn't done");
            note!("refused", "it's a password");
            note!("Claude", "(has finished this answer)");
            note!("end", "{end:?}");
        }
        let (all, more) = read(&root, 0, 10);
        assert!(!more);
        let [Entry { when, request, steps, end: ended, .. }] = &all[..] else { panic!("{all:?}") };
        assert_eq!((when.as_str(), request.as_str()), ("2026-12-30 23.56.01", "play\n\nthis: game"));
        assert_eq!(ended.as_ref(), Some(&end));
        assert_eq!(
            steps[..3],
            [
                Step::Said("Vou tacar a bola 14.".into()),
                Step::Did("Drag on the window".into()),
                Step::Problem("Click Save: it's gone".into()),
            ]
        );
        assert!(matches!(&steps[3], Step::Did(text) if text.contains("sun")), "{:?}", steps[3]);
        assert_eq!(
            steps[4..],
            [
                Step::Did("Change box width to 700".into()),
                Step::Did("Asked you: Send this message?\nHi all\nIn \"general\".\nYou said no".into()),
                Step::Problem("Waited, because you were using the PC".into()),
                Step::Problem("Not allowed: it's a password".into()),
            ]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn every_end_is_understood() {
        for end in [
            Outcome::Done(String::new()),
            Outcome::Question("Which \u{200b}one?".into()),
            Outcome::Stopped,
            Outcome::Failed("It's \\ off".into()),
        ] {
            assert_eq!(outcome(&format!("{end:?}")), Some(end));
        }
        assert_eq!(outcome("Something(new)"), None);
    }

    #[test]
    fn the_newest_come_first_and_the_rest_when_asked() {
        let root = folder("newest");
        for day in 1..=5 {
            let _log = log::begin(&root, &format!("2026-01-0{day} 10.00.00"), "same", false);
            note!("request", "day {day}");
        }
        std::fs::create_dir_all(root.join("2026-01-09 10.00.00 no log in it")).unwrap();
        std::fs::create_dir_all(root.join("holiday photos")).unwrap();
        let days = |skip, most| {
            let (all, more) = read(&root, skip, most);
            (all.into_iter().map(|entry| entry.request).collect::<Vec<_>>().join(", "), more)
        };
        assert_eq!(days(0, 3), ("day 5, day 4".into(), true), "a broken one is left out");
        assert_eq!(days(3, 3), ("day 3, day 2, day 1".into(), false));
        assert_eq!(read(&root, 0, 1).0.len(), 0);
        assert_eq!(read(&root, 5, 1).0[0].end, None);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(read(&root, 0, 3), (Vec::new(), false), "no logs at all");
    }

    #[test]
    fn times_are_said_the_way_people_do() {
        for (when, now, expected) in [
            ("2026-12-31 09.05.59", "2026-12-31 23.00.00", "Today, 09:05"),
            ("2026-12-31 23.59.00", "2027-01-01 00.01.00", "Yesterday, 23:59"),
            ("2028-02-28 10.00.00", "2028-03-01 10.00.00", "28 Feb, 10:00"),
            ("2028-02-29 10.00.00", "2028-03-01 10.00.00", "Yesterday, 10:00"),
            ("2025-12-31 10.00.00", "2026-12-31 10.00.00", "31 Dec 2025, 10:00"),
            ("nonsense", "2026-12-31 10.00.00", "nonsense"),
        ] {
            assert_eq!(said(when, now), expected);
        }
    }
}
