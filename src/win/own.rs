//! Kitesurf's own hand: clicks and types in a window without the user's mouse and keyboard, and without bringing
//! it to the front. Not every app takes that, so whoever uses this has to ask first.

use std::mem::size_of;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC, MapVirtualKeyW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BSTR, Interface};

use super::hands;
use super::windows_list::{bounds, class, popups};
use crate::action::{Chord, Direction, Press};

/// Windows that do what a message says, by the start of their class. Others ignore it, such as games, drawing
/// apps and most apps from the Microsoft Store: they ask Windows where the mouse really is.
const LISTENS: &[&str] = &[
    // Browsers, and the many apps built on one.
    "Chrome_",
    "WindowsForms10.",
    "RichEdit",
    "SysListView32",
    "SysTreeView32",
    "SysTabControl32",
    "ToolbarWindow32",
    "msctls_",
    "Scintilla",
];
const LISTENS_EXACTLY: &[&str] = &["Button", "Edit", "ListBox", "ComboBox", "ComboLBox", "#32770"];

pub fn listens(class: &str) -> bool {
    LISTENS.iter().any(|start| class.starts_with(start)) || LISTENS_EXACTLY.iter().any(|name| class.eq_ignore_ascii_case(name))
}

/// Browsers stop working on a page that nobody can see.
pub fn is_browser(window: HWND) -> bool {
    class(window).starts_with("Chrome_WidgetWin")
}

/// Keys that mean the same without any other key held, as far as the app can tell: whether Ctrl is down is
/// something it asks Windows, not the message.
pub fn is_plain(chord: Chord) -> bool {
    !chord.ctrl && !chord.alt && !chord.shift && !chord.win
}

/// The part of `main`, or of a menu over it, that's at this place on the screen. What other apps have there
/// doesn't matter. None if it wouldn't listen.
pub fn listener(main: HWND, (x, y): (i32, i32)) -> Option<HWND> {
    let has = |window: &HWND| {
        let area = bounds(*window);
        (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
    };
    let mut window = popups(main).into_iter().chain([main]).find(has)?;
    loop {
        let inside = unsafe {
            let mut point = POINT { x, y };
            _ = ScreenToClient(window, &mut point);
            ChildWindowFromPointEx(window, point, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED)
        };
        if inside.is_invalid() || inside == window {
            break;
        }
        window = inside;
    }
    listens(&class(window)).then_some(window)
}

/// The part of a window that gets its keys, if it listens.
pub fn typing_in(main: HWND) -> Option<HWND> {
    /// An app may take that long to notice a click on one of its fields.
    const LONGEST: Duration = Duration::from_millis(200);
    let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let thread = unsafe { GetWindowThreadProcessId(main, None) };
    let began = Instant::now();
    loop {
        unsafe { GetGUIThreadInfo(thread, &mut info) }.ok()?;
        // All of a browser's page is in its main window.
        let is_inside = !info.hwndFocus.is_invalid() && info.hwndFocus != main;
        if is_inside || is_browser(main) || began.elapsed() > LONGEST {
            break;
        }
        sleep(Duration::from_millis(10));
    }
    let window = if info.hwndFocus.is_invalid() { main } else { info.hwndFocus };
    listens(&class(window)).then_some(window)
}

fn post(window: HWND, message: u32, w: usize, l: isize) -> Result<(), String> {
    unsafe { PostMessageW(Some(window), message, WPARAM(w), LPARAM(l)) }.map_err(|_| "Windows didn't let it through".into())
}

fn packed(x: i32, y: i32) -> isize {
    ((y as u32 & 0xFFFF) << 16 | (x as u32 & 0xFFFF)) as i32 as isize
}

fn inside(window: HWND, (x, y): (i32, i32)) -> isize {
    let mut point = POINT { x, y };
    unsafe { _ = ScreenToClient(window, &mut point) };
    packed(point.x, point.y)
}

const LEFT_HELD: usize = 1;
const RIGHT_HELD: usize = 2;
/// Between two messages of a click. Some apps only take one where they've seen the mouse arrive.
const MOMENT: Duration = Duration::from_millis(20);

pub fn press(window: HWND, press: Press, at: (i32, i32)) -> Result<(), String> {
    let at = inside(window, at);
    post(window, WM_MOUSEMOVE, 0, at)?;
    sleep(MOMENT);
    let (down, up, held) = if press == Press::Right {
        (WM_RBUTTONDOWN, WM_RBUTTONUP, RIGHT_HELD)
    } else {
        (WM_LBUTTONDOWN, WM_LBUTTONUP, LEFT_HELD)
    };
    post(window, down, held, at)?;
    sleep(MOMENT);
    post(window, up, 0, at)?;
    if press == Press::Double {
        post(window, WM_LBUTTONDBLCLK, LEFT_HELD, at)?;
        post(window, WM_LBUTTONUP, 0, at)?;
    }
    Ok(())
}

pub fn scroll(window: HWND, (x, y): (i32, i32), direction: Direction, steps: u32) -> Result<(), String> {
    const STEP: i32 = 120;
    let (message, amount) = match direction {
        Direction::Up => (WM_MOUSEWHEEL, STEP),
        Direction::Down => (WM_MOUSEWHEEL, -STEP),
        Direction::Left => (WM_MOUSEHWHEEL, -STEP),
        Direction::Right => (WM_MOUSEHWHEEL, STEP),
    };
    for _ in 0..steps {
        // The only mouse message that counts from the corner of the screen.
        post(window, message, ((amount as u32 & 0xFFFF) << 16) as usize, packed(x, y))?;
        sleep(Duration::from_millis(15));
    }
    Ok(())
}

pub fn type_text(window: HWND, text: &str, go_on: impl Fn() -> bool) -> Result<(), String> {
    if class(window) == hands::SLOW_FIELD {
        return hands::insert(window, text);
    }
    const RETURN: u16 = 0x0D;
    const TAB: u16 = 0x09;
    for (index, c) in text.chars().filter(|c| *c != '\r').enumerate() {
        if !go_on() {
            return Err("it was interrupted partway".into());
        }
        match c {
            '\n' => press_key(window, RETURN)?,
            '\t' => press_key(window, TAB)?,
            _ => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    post(window, WM_CHAR, usize::from(*unit), 1)?;
                }
            }
        }
        if index % 8 == 7 {
            sleep(Duration::from_millis(5));
        }
    }
    Ok(())
}

pub fn press_key(window: HWND, key: u16) -> Result<(), String> {
    let scan = unsafe { MapVirtualKeyW(key.into(), MAPVK_VK_TO_VSC) } as isize;
    // The arrows and the keys above them; without this they'd be the number pad's.
    let extended = if matches!(key, 0x21..=0x28 | 0x2D | 0x2E) { 1 << 24 } else { 0 };
    let down = 1 | scan << 16 | extended;
    // The app itself turns this into a letter, if it is one.
    post(window, WM_KEYDOWN, key.into(), down)?;
    // That letter goes to the end of what's waiting there, so nothing may be sent until the app has made it.
    taken(window);
    post(window, WM_KEYUP, key.into(), down | 3 << 30)
}

/// Waits until the app has most likely handled what it was sent. It only answers between two messages, so while it's
/// busy with one, this takes longer.
fn taken(window: HWND) {
    const PATIENCE: u32 = 1000;
    for _ in 0..3 {
        sleep(Duration::from_millis(6));
        unsafe { _ = SendMessageTimeoutW(window, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, PATIENCE, None) };
    }
}

/// What a control offers to screen readers, which works even where nobody can see it.
#[derive(Clone)]
pub enum Offer {
    Invoke(IUIAutomationInvokePattern),
    Toggle(IUIAutomationTogglePattern),
    Select(IUIAutomationSelectionItemPattern),
    Unfold(IUIAutomationExpandCollapsePattern),
}

impl Offer {
    /// The one that's closest to a click. Choosing an item isn't one for browsers: their pages wait for the click.
    pub fn of(element: &IUIAutomationElement, in_browser: bool) -> Option<Self> {
        Self::get(element, UIA_InvokePatternId)
            .map(Self::Invoke)
            .or_else(|| Self::get(element, UIA_TogglePatternId).map(Self::Toggle))
            .or_else(|| Self::get(element, UIA_SelectionItemPatternId).filter(|_| !in_browser).map(Self::Select))
            .or_else(|| Self::get(element, UIA_ExpandCollapsePatternId).map(Self::Unfold))
    }

    fn get<T: Interface>(element: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> {
        unsafe { element.GetCurrentPattern(id) }.ok()?.cast().ok()
    }

    pub fn take(&self) -> Result<(), String> {
        /// Something that only answers once it's closed, such as a message box, came up.
        const TOOK_TOO_LONG: i32 = 0x8013_1505_u32 as i32;
        let done = unsafe {
            match self {
                Self::Invoke(invoke) => invoke.Invoke(),
                Self::Toggle(toggle) => toggle.Toggle(),
                Self::Select(item) => item.Select(),
                Self::Unfold(part) if part.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded) => part.Collapse(),
                Self::Unfold(part) => part.Expand(),
            }
        };
        match done {
            Err(error) if error.code().0 != TOOK_TOO_LONG => Err(format!("the app refused: {}", error.message())),
            _ => Ok(()),
        }
    }
}

/// A field that takes a whole text at once.
pub fn fillable(element: &IUIAutomationElement) -> Option<IUIAutomationValuePattern> {
    let field: IUIAutomationValuePattern = Offer::get(element, UIA_ValuePatternId)?;
    unsafe { field.CurrentIsReadOnly() }.is_ok_and(|is| !is.as_bool()).then_some(field)
}

/// Adds to what's in the field, as typing at its end would.
pub fn fill(field: &IUIAutomationValuePattern, text: &str) -> Result<(), String> {
    let done =
        unsafe { field.CurrentValue().and_then(|before| field.SetValue(&BSTR::from(String::from_utf16_lossy(&before) + text))) };
    done.map_err(|error| format!("the field refused: {}", error.message()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_which_windows_listen() {
        for class in ["Chrome_RenderWidgetHostHWND", "WindowsForms10.BUTTON.app.0.1", "Edit", "EDIT", "RichEditD2DPT", "#32770"] {
            assert!(listens(class), "{class}");
        }
        // Games, WPF, the Microsoft Store and Paint. All of these were tried.
        for class in
            ["UnrealWindow", "HwndWrapper[a;;b]", "Windows.UI.Core.CoreWindow", "MSPaintApp", "UnityWndClass", "Editor", ""]
        {
            assert!(!listens(class), "{class}");
        }
    }

    #[test]
    fn only_keys_by_themselves_can_be_sent() {
        let plain = |keys: &str| is_plain(Chord::parse(keys).unwrap());
        assert!(plain("enter") && plain("escape") && plain("f5"));
        assert!(!plain("ctrl+s") && !plain("shift+tab") && !plain("alt+f4") && !plain("win+r"));
    }

    #[test]
    fn places_survive_the_packing() {
        for (x, y) in [(0, 0), (1919, 1079), (-300, 40), (12, -8)] {
            let packed = packed(x, y);
            assert_eq!((i32::from(packed as i16), i32::from((packed >> 16) as i16)), (x, y));
        }
    }
}
