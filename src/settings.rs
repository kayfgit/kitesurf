//! The few things that can be changed, kept in `%APPDATA%\Kitesurf\kitesurf.ini`.

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Opens the box. While Claude is working, it stops everything.
    pub hotkey: String,
    pub model: String,
    /// More programs Claude may never see or touch.
    pub off_limits: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self { hotkey: "alt+w".into(), model: "claude-sonnet-5-6".into(), off_limits: Vec::new() }
    }
}

const HEADER: &str = "; Kitesurf's settings. They count from the next request on.
; hotkey: opens the box, and stops Claude while it's working. Needs Kitesurf closed and opened again
; model: claude-sonnet-5-6, claude-opus-5-6 (slower, draws a little nicer) or claude-haiku-5-5 (uses your plan the least, draws worse)
; off_limits: programs Claude may never see or use, such as bank.exe, notes.exe
";

impl Settings {
    /// Lines that make no sense are skipped, so a typo never stops Kitesurf from starting.
    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.trim_start_matches('\u{FEFF}').lines() {
            let Some((name, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match name.trim() {
                "hotkey" if crate::action::Chord::parse(value).is_some_and(|chord| chord.ctrl || chord.alt || chord.win) => {
                    settings.hotkey = value.into();
                }
                // It ends up on a command line, so only what a model's name can have.
                "model" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._[]".contains(&b)) => {
                    settings.model = value.into();
                }
                "off_limits" => {
                    settings.off_limits =
                        value.split(',').map(|app| app.trim().to_owned()).filter(|app| !app.is_empty()).collect();
                }
                _ => {}
            }
        }
        settings
    }

    pub fn to_text(&self) -> String {
        format!("{HEADER}hotkey = {}\nmodel = {}\noff_limits = {}\n", self.hotkey, self.model, self.off_limits.join(", "))
    }

    /// Writes the file with its explanations the first time.
    pub fn load() -> Self {
        let Some(path) = path() else { return Self::default() };
        if let Ok(text) = std::fs::read_to_string(&path) {
            return Self::parse(&text);
        }
        let settings = Self::default();
        if let Some(folder) = path.parent()
            && std::fs::create_dir_all(folder).is_ok()
        {
            _ = std::fs::write(&path, settings.to_text());
        }
        settings
    }
}

pub fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Kitesurf").join("kitesurf.ini"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let settings = Settings {
            hotkey: "win+shift+k".into(),
            model: "claude-haiku-5-5".into(),
            off_limits: vec!["bank.exe".into(), "notes.exe".into()],
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
        assert_eq!(Settings::parse(&Settings::default().to_text()), Settings::default());
    }

    #[test]
    fn bad_values_fall_back() {
        let text = "\u{FEFF}hotkey = w\nmodel = x --dangerously\nnonsense\noff_limits = , ,\nother = 1";
        assert_eq!(Settings::parse(text), Settings::default());
    }
}
