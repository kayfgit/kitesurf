//! What's held down while something else happens: a button of the mouse, and a few keys.

use crate::action::Chord;

pub const SHIFT: u16 = 0x10;
pub const CTRL: u16 = 0x11;
pub const ALT: u16 = 0x12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub button: Option<Button>,
    /// Windows virtual key codes, and 0 where there's none.
    keys: [u16; 4],
}

impl Held {
    pub const LEFT: Self = Self { button: Some(Button::Left), keys: [0; 4] };

    /// `shift+w`, `leftbutton`, or `ctrl + middle button`. Left and right alone are the arrow keys, unless it's
    /// about the mouse.
    pub fn parse(text: &str, about_mouse: bool) -> Option<Self> {
        let text = text.trim().to_ascii_lowercase().replace(" and ", "+").replace("the ", "");
        let mut held = Self::default();
        for part in text.split('+') {
            let part = part.split_whitespace().collect::<String>();
            let button = ["mousebutton", "button", "mouse"].iter().find_map(|end| part.strip_suffix(end));
            let button = match button.or(about_mouse.then_some(part.as_str())) {
                Some("left") => Some(Button::Left),
                Some("right") => Some(Button::Right),
                Some("middle") => Some(Button::Middle),
                _ => None,
            };
            if button.is_some() {
                if held.button.is_some() {
                    return None;
                }
                held.button = button;
                continue;
            }
            let key = match part.strip_suffix("arrow").unwrap_or(&part) {
                "shift" => SHIFT,
                "ctrl" | "control" => CTRL,
                "alt" => ALT,
                // The Windows key opens menus, and is no use when it's held.
                "win" => return None,
                name => Chord::parse(name).filter(|chord| *chord == Chord { key: chord.key, ..Chord::default() })?.key,
            };
            if held.keys().all(|known| known != key) {
                *held.keys.iter_mut().find(|free| **free == 0)? = key;
            }
        }
        // Shift has to be down before the key it changes.
        held.keys.sort_by_key(|key| if *key == 0 { 2 } else { u8::from(!is_modifier(*key)) });
        Some(held)
    }

    /// With the left button, unless there's another one already.
    pub fn with_a_button(self) -> Self {
        Self { button: self.button.or(Some(Button::Left)), ..self }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn keys(&self) -> impl DoubleEndedIterator<Item = u16> {
        self.keys.into_iter().filter(|key| *key != 0)
    }

    /// Ctrl, Shift and Alt, which only change what something else does.
    pub fn only_modifies(&self) -> bool {
        self.button.is_none() && self.keys().all(is_modifier)
    }

    /// Every key in it that does something by itself, with the modifiers that are down as well.
    pub fn chords(&self) -> impl Iterator<Item = Chord> {
        let has = |key| self.keys.contains(&key);
        let (ctrl, alt, shift) = (has(CTRL), has(ALT), has(SHIFT));
        self.keys().filter(|key| !is_modifier(*key)).map(move |key| Chord { ctrl, alt, shift, win: false, key })
    }

    /// As in "Shift+W" or "the left button".
    pub fn name(&self) -> String {
        let key = |key| match key {
            SHIFT => "Shift".into(),
            CTRL => "Ctrl".into(),
            ALT => "Alt".into(),
            key => Chord { key, ..Chord::default() }.name(),
        };
        let keys = self.keys().map(key).collect::<Vec<_>>().join("+");
        let button = self.button.map(|button| format!("the {} button", format!("{button:?}").to_lowercase()));
        [Some(keys).filter(|keys| !keys.is_empty()), button].into_iter().flatten().collect::<Vec<_>>().join(" and ")
    }
}

fn is_modifier(key: u16) -> bool {
    matches!(key, SHIFT | CTRL | ALT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_buttons_and_keys() {
        let name = |text: &str, about_mouse| Held::parse(text, about_mouse).map(|held| held.name());
        for (text, about_mouse, expected) in [
            ("w", false, "W"),
            ("w+shift", false, "Shift+W"),
            ("W + D", false, "W+D"),
            ("w and space", false, "W+Space"),
            ("leftbutton", false, "the left button"),
            ("shift + middle mouse button", true, "Shift and the middle button"),
            ("left", true, "the left button"),
            ("left", false, "Left"),
            ("left arrow", true, "Left"),
            ("the right button", true, "the right button"),
        ] {
            assert_eq!(name(text, about_mouse).as_deref(), Some(expected), "{text}");
        }
        for nonsense in ["", "banana", "win", "win+r", "a+", "leftbutton+rightbutton", "a+b+c+d+e"] {
            assert_eq!(name(nonsense, true), None, "{nonsense}");
        }
    }

    #[test]
    fn knows_what_the_keys_would_do() {
        let chords = |text| Held::parse(text, true).unwrap().chords().map(|chord| chord.name()).collect::<Vec<_>>();
        assert_eq!(chords("a+ctrl+b"), ["Ctrl+A", "Ctrl+B"]);
        assert!(chords("ctrl+shift+left").is_empty());
        let modifies = |text| Held::parse(text, true).unwrap().only_modifies();
        assert!(modifies("ctrl+shift") && !modifies("ctrl+a") && !modifies("ctrl+left"));
    }
}
