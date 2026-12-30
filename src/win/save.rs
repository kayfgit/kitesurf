//! Changes a setting for good, and right away where Windows has to know about it.

use super::{shell, startup};
use crate::action::Chord;
use crate::runner::STARTUP;
use crate::settings;

/// Err says what's wrong, and then nothing has changed.
pub fn save(name: &str, value: &str) -> Result<(), String> {
    if name == STARTUP {
        let on = match value {
            "on" | "normal" => value == "on",
            "off" => false,
            _ => return Err("It's on or off.".into()),
        };
        startup::set(on);
        return Ok(());
    }
    let path = settings::path().ok_or("Windows didn't say where settings go.")?;
    if name == "hotkey"
        && let Some(chord) = Chord::parse(value)
        && !shell::rebind(chord)
    {
        return Err(format!("Another app uses {}.", chord.name()));
    }
    settings::change(&path, name, value)
}
