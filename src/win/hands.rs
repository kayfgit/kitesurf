//! Moves the mouse and types. Everything sent carries `MARK`, so the guard can tell it from the user.

use std::mem::size_of;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::windows_list::{class, whole_screen};
use crate::action::{Chord, Direction, Press};
use crate::held::{ALT, Button, CTRL, Held, SHIFT};

pub const MARK: usize = 0x4B49_5445;

const WIN: u16 = 0x5B;
const RETURN: u16 = 0x0D;
const TAB: u16 = 0x09;

fn send(inputs: &[INPUT]) -> Result<(), String> {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() { Ok(()) } else { Err("Windows blocked the input".into()) }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, x: i32, y: i32, data: i32) -> INPUT {
    let mi = MOUSEINPUT { dx: x, dy: y, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: MARK };
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
}

fn key(code: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    let ki = KEYBDINPUT { wVk: VIRTUAL_KEY(code), wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MARK };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } }
}

pub fn cursor() -> (i32, i32) {
    let mut point = POINT::default();
    unsafe { _ = GetCursorPos(&mut point) };
    (point.x, point.y)
}

pub fn move_to(x: i32, y: i32) -> Result<(), String> {
    // Windows wants 0 to 65535 across all monitors. Rounded up, or the cursor lands a pixel early.
    let screen = whole_screen();
    let scaled =
        |at: i32, start: i32, size: i32| ((i64::from(at - start) * 65536 + i64::from(size) - 1) / i64::from(size.max(1))) as i32;
    let flags = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;
    send(&[mouse(flags, scaled(x, screen.left, screen.width()), scaled(y, screen.top, screen.height()), 0)])
}

/// How long a finger stays down. Games only look once for each picture they draw, and miss what's shorter.
const TAP: Duration = Duration::from_millis(50);

/// Presses and lets go, also if only some of it was pressed.
fn tap_all(down: &[INPUT], up: &[INPUT]) -> Result<(), String> {
    let pressed = send(down);
    if pressed.is_ok() {
        sleep(TAP);
    }
    let released = send(up);
    pressed.and(released)
}

pub fn press(press: Press, x: i32, y: i32) -> Result<(), String> {
    move_to(x, y)?;
    // Some apps only take a click where they've seen the mouse arrive.
    sleep(Duration::from_millis(15));
    let (down, up) = match press {
        Press::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        Press::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
    };
    let click = || tap_all(&[mouse(down, 0, 0, 0)], &[mouse(up, 0, 0, 0)]);
    click()?;
    if press != Press::Double {
        return Ok(());
    }
    sleep(TAP);
    click()
}

/// Moves the mouse by this much, like a hand does. Games that turn the view with it only go by that, and may not
/// notice a mouse that's put somewhere.
pub fn move_by(x: i32, y: i32) -> Result<(), String> {
    send(&[mouse(MOUSEEVENTF_MOVE, x, y, 0)])
}

/// Holds keys and a button for as long as this exists, so that they're let go whatever happens in between.
pub struct Holding(Vec<INPUT>);

impl Holding {
    /// The left mouse button.
    pub fn start() -> Result<Self, String> {
        Self::of(Held::LEFT)
    }

    pub fn of(held: Held) -> Result<Self, String> {
        let button = held.button.map(|button| match button {
            Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        });
        let button = button.map(|(down, up)| [mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]);
        let (down, up): (Vec<_>, Vec<_>) = held.keys().map(tap).chain(button).map(|[down, up]| (down, up)).unzip();
        // Exists before anything is pressed, so that it's also let go if only some of it worked.
        let holding = Self(up);
        if !down.is_empty() {
            send(&down)?;
        }
        Ok(holding)
    }
}

impl Drop for Holding {
    fn drop(&mut self) {
        for up in self.0.iter().rev() {
            _ = send(&[*up]);
        }
    }
}

/// What a keyboard sends over and over while a key stays down.
pub fn repeat(code: u16) -> Result<(), String> {
    send(&[real_key(code, false)])
}

pub fn scroll(direction: Direction, steps: u32) -> Result<(), String> {
    const STEP: i32 = 120;
    let (wheel, amount) = match direction {
        Direction::Up => (MOUSEEVENTF_WHEEL, STEP),
        Direction::Down => (MOUSEEVENTF_WHEEL, -STEP),
        Direction::Left => (MOUSEEVENTF_HWHEEL, -STEP),
        Direction::Right => (MOUSEEVENTF_HWHEEL, STEP),
    };
    for _ in 0..steps {
        send(&[mouse(wheel, 0, 0, amount)])?;
        sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// The class of the text area described below.
pub const SLOW_FIELD: &str = "RichEditD2DPT";

/// The text area of Windows 11's Notepad takes two frames for every letter, and garbles what's typed any
/// faster. It does take a whole text at once.
fn slow_field() -> Option<HWND> {
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(GetForegroundWindow(), None), &mut info).ok()? };
    let read_only = unsafe { GetWindowLongW(info.hwndFocus, GWL_STYLE) } & ES_READONLY != 0;
    (class(info.hwndFocus) == SLOW_FIELD && !read_only).then_some(info.hwndFocus)
}

/// `EM_REPLACESEL`; not worth a whole feature of the `windows` crate.
const REPLACE_SELECTION: u32 = 0xC2;

/// Puts text where the cursor is, in place of what's selected. Ctrl+Z undoes it, like typing.
pub fn insert(field: HWND, text: &str) -> Result<(), String> {
    // This gets there right away, so let the keys pressed before it arrive first.
    sleep(Duration::from_millis(80));
    let text = text.replace('\r', "").replace('\n', "\r\n").encode_utf16().chain([0]).collect::<Vec<_>>();
    let (undo, text) = (WPARAM(1), LPARAM(text.as_ptr() as isize));
    let sent = unsafe { SendMessageTimeoutW(field, REPLACE_SELECTION, undo, text, SMTO_ABORTIFHUNG, 3000, None) };
    if sent.0 != 0 { Ok(()) } else { Err("the app didn't take the text".into()) }
}

/// Types any text, whatever the keyboard's language. `go_on` is asked between pieces.
pub fn type_text(text: &str, go_on: impl Fn() -> bool) -> Result<(), String> {
    if let Some(field) = slow_field() {
        return insert(field, text);
    }
    let mut inputs = Vec::new();
    let characters = text.chars().filter(|c| *c != '\r').collect::<Vec<_>>();
    for piece in characters.chunks(24) {
        if !go_on() {
            return Err("it was interrupted partway".into());
        }
        inputs.clear();
        for c in piece {
            match c {
                '\n' => inputs.extend(tap(RETURN)),
                '\t' => inputs.extend(tap(TAB)),
                _ => {
                    for unit in c.encode_utf16(&mut [0; 2]) {
                        inputs.push(key(0, *unit, KEYEVENTF_UNICODE));
                        inputs.push(key(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                    }
                }
            }
        }
        send(&inputs)?;
        sleep(Duration::from_millis(8));
    }
    Ok(())
}

pub fn chord(chord: Chord) -> Result<(), String> {
    let held = [(chord.ctrl, CTRL), (chord.alt, ALT), (chord.shift, SHIFT), (chord.win, WIN)];
    let held = held.iter().filter(|(on, _)| *on).map(|(_, code)| *code).collect::<Vec<_>>();
    let keys = held.iter().copied().chain([chord.key]);
    let down = keys.clone().map(|code| real_key(code, false)).collect::<Vec<_>>();
    let up = keys.rev().map(|code| real_key(code, true)).collect::<Vec<_>>();
    tap_all(&down, &up)
}

fn tap(code: u16) -> [INPUT; 2] {
    [real_key(code, false), real_key(code, true)]
}

fn real_key(code: u16, up: bool) -> INPUT {
    let scan = unsafe { MapVirtualKeyW(code.into(), MAPVK_VK_TO_VSC) } as u16;
    let mut flags = KEYBD_EVENT_FLAGS(0);
    // The arrows and the keys above them; without this they'd be the number pad's.
    if matches!(code, 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    key(code, scan, flags)
}

/// Whether the user is holding Ctrl, Alt, Shift or the Windows key, which would change what's typed.
pub fn modifier_is_down() -> bool {
    [SHIFT, CTRL, ALT, WIN, 0x5C].iter().any(|code| unsafe { GetAsyncKeyState(i32::from(*code)) } < 0)
}
