//! What the box says while Claude is working: each line stays long enough to be read, however fast Claude is, and
//! of what comes in the meantime only the last is shown.

use std::time::{Duration, Instant};

/// People read about 20 letters a second, and need a moment to notice that there's something new.
fn reading(line: &str) -> Duration {
    Duration::from_millis(500 + 50 * line.chars().count().min(110) as u64)
}

#[derive(Default)]
pub struct Steady {
    shown: Option<(String, Instant)>,
    next: Option<String>,
}

impl Steady {
    pub fn say(&mut self, line: &str) {
        let is_shown = self.shown.as_ref().is_some_and(|(shown, _)| shown == line);
        self.next = (!is_shown).then(|| line.into());
    }

    /// How long until there's something else to show. None if there's nothing.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        self.next.as_ref()?;
        Some(self.shown.as_ref().map_or(Duration::ZERO, |(line, since)| reading(line).saturating_sub(now.duration_since(*since))))
    }

    /// What to show from now on, once its time has come.
    pub fn take(&mut self, now: Instant) -> Option<String> {
        self.wait(now).filter(Duration::is_zero)?;
        let line = self.next.take()?;
        self.shown = Some((line.clone(), now));
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_can_be_read() {
        let began = Instant::now();
        let at = |ms| began + Duration::from_millis(ms);
        let mut steady = Steady::default();
        steady.say("Thinking");
        assert_eq!(steady.take(at(0)).as_deref(), Some("Thinking"), "the first comes at once");
        steady.say("Opening Notepad");
        steady.say("Typing");
        assert_eq!((steady.take(at(300)), steady.wait(at(300))), (None, Some(Duration::from_millis(600))));
        assert_eq!(steady.take(at(899)), None);
        assert_eq!(steady.take(at(900)).as_deref(), Some("Typing"), "the one in between is over by now");
        steady.say("Typing");
        assert_eq!(steady.wait(at(5000)), None);
        steady.say("Clicking Save");
        steady.say("Typing");
        assert_eq!(steady.wait(at(5000)), None, "back to what's shown");
        steady.say("I'll use the Snipping Tool, because it can record the screen.");
        assert!(steady.take(at(6000)).is_some());
        steady.say("Clicking New");
        assert!(steady.wait(at(6000)).unwrap() > Duration::from_secs(3), "a longer line takes longer to read");
    }
}
