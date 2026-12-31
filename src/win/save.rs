//! Changes a setting for good, and right away where Windows has to know about it.

use super::{clock, overlay, shell, startup};
use crate::action::Chord;
use crate::memory;
use crate::runner::STARTUP;
use crate::settings::{self, Settings};

/// Err says what's wrong, and then nothing has changed.
pub fn save(name: &str, value: &str) -> Result<(), String> {
    let saved = try_save(name, value);
    let problem = saved.as_ref().err().map(|problem| format!(", which didn't work: {problem}"));
    clock::event(&format!("{name} = {value}{}", problem.unwrap_or_default()));
    saved
}

fn try_save(name: &str, value: &str) -> Result<(), String> {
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
    settings::change(&path, name, value)?;
    // Not only from the next request on: someone who turns it off wants it gone.
    if name == "memory"
        && !Settings::load().memory
        && let Some(memory) = settings::memory()
    {
        memory::forget(&memory);
    }
    if matches!(name, "own_mouse" | "cursor_stays") && !Settings::load().keeps_cursor() {
        overlay::forget_cursor();
    }
    if name == "drawing_touch" {
        overlay::set_touchable(Settings::load().drawing_touch);
    }
    Ok(())
}
