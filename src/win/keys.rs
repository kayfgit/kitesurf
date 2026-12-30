//! Finds out which shortcut the user presses, for the settings window. The keys don't reach any other app
//! meanwhile, nor do they do what they usually do.

use std::cell::Cell;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::action::Chord;

const ESCAPE: u16 = 0x1B;

type Heard = fn(Option<Chord>);

thread_local! {
    static HEARD: Cell<Option<Heard>> = const { Cell::new(None) };
}

/// Listens until it's dropped.
pub struct Recorder(HHOOK);

impl Recorder {
    /// `heard` gets each key that comes with Ctrl, Alt or Win, or None for Escape. It runs on this thread,
    /// which needs to read its messages, and has to be quick.
    pub fn start(heard: Heard) -> Option<Self> {
        HEARD.set(Some(heard));
        unsafe {
            let module = GetModuleHandleW(None).ok().map(Into::into);
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0).ok().map(Self)
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        unsafe { _ = UnhookWindowsHookEx(self.0) };
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let key = event.vkCode as u16;
        // Letting go changes nothing, and Shift, Ctrl, Alt and Windows are only looked at along with a key.
        if !event.flags.contains(LLKHF_UP) && !matches!(key, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            let held = |key: i32| unsafe { GetAsyncKeyState(key) } < 0;
            let chord = Chord { ctrl: held(0x11), alt: held(0x12), shift: held(0x10), win: held(0x5B) || held(0x5C), key };
            if let Some(answer) = answer(chord)
                && let Some(heard) = HEARD.get()
            {
                heard(answer);
            }
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// None for keys that can't be a shortcut, Some(None) to give up.
fn answer(chord: Chord) -> Option<Option<Chord>> {
    if chord == (Chord { key: ESCAPE, ..Chord::default() }) {
        return Some(None);
    }
    // One that can't be written down couldn't be kept in the settings.
    let fits = (chord.ctrl || chord.alt || chord.win) && Chord::parse(&chord.name()) == Some(chord);
    fits.then_some(Some(chord))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_shortcuts_count() {
        let chord = |text: &str| Chord::parse(text).unwrap();
        for good in ["alt+w", "ctrl+shift+f5", "win+space", "ctrl+plus"] {
            assert_eq!(answer(chord(good)), Some(Some(chord(good))), "{good}");
        }
        for bad in [chord("w"), chord("shift+w"), Chord { alt: true, key: 0xFF, ..Chord::default() }] {
            assert_eq!(answer(bad), None, "{bad:?}");
        }
        assert_eq!(answer(chord("esc")), Some(None));
    }
}
