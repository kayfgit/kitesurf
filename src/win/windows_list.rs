//! The windows that are open, and what they are.

use std::ffi::c_void;
use std::mem::size_of;
use std::time::Duration;

use windows::Win32::Foundation::{
    CloseHandle, ERROR_SUCCESS, ERROR_TIMEOUT, GetLastError, HWND, LPARAM, POINT, RECT, SetLastError, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GWL_EXSTYLE, GetClassNameW, GetClientRect, GetDlgItem, GetForegroundWindow,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
    IsWindow, IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SMTO_ABORTIFHUNG,
    SW_RESTORE, SendMessageTimeoutW, SetForegroundWindow, ShowWindow, ShowWindowAsync, WM_NULL, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TRANSPARENT,
};
use windows::core::{BOOL, PWSTR};

use crate::screen::Rect;

pub fn title(window: HWND) -> String {
    let mut text = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

pub fn class(window: HWND) -> String {
    let mut text = [0u16; 128];
    let length = unsafe { GetClassNameW(window, &mut text) };
    String::from_utf16_lossy(&text[..length.max(0) as usize])
}

pub fn process(window: HWND) -> u32 {
    let mut id = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
    id
}

pub fn is_ours(window: HWND) -> bool {
    process(window) == unsafe { GetCurrentProcessId() }
}

/// The Run box of Windows. It's a dialog of the file explorer like many others, but the only one with a list of
/// what was typed before under this number.
pub fn is_run_box(window: HWND) -> bool {
    const HISTORY: i32 = 0x300A;
    class(window) == "#32770"
        && unsafe { GetDlgItem(Some(window), HISTORY) }.is_ok_and(|list| class(list) == "ComboBox")
        && program(window).eq_ignore_ascii_case("explorer.exe")
}

/// The program a window belongs to, such as "chrome.exe".
pub fn program(window: HWND) -> String {
    let mut path = [0u16; 512];
    let mut length = path.len() as u32;
    let found = unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process(window)).is_ok_and(|handle| {
            let found = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length).is_ok();
            _ = CloseHandle(handle);
            found
        })
    };
    if !found {
        return String::new();
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    path.rsplit('\\').next().unwrap_or_default().to_owned()
}

/// Where a window really is, without the invisible edge Windows adds for resizing.
/// The part of a window without its title bar and borders.
pub fn inside(window: HWND) -> Rect {
    let (mut rect, mut corner) = (RECT::default(), POINT::default());
    unsafe {
        _ = GetClientRect(window, &mut rect);
        _ = ClientToScreen(window, &mut corner);
    }
    Rect { left: corner.x, top: corner.y, right: corner.x + rect.right, bottom: corner.y + rect.bottom }
}

pub fn bounds(window: HWND) -> Rect {
    let mut rect = RECT::default();
    let place = (&raw mut rect).cast::<c_void>();
    unsafe {
        if DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, place, size_of::<RECT>() as u32).is_err() {
            _ = GetWindowRect(window, &mut rect);
        }
    }
    Rect::from(rect).overlap(whole_screen())
}

/// All monitors together.
pub fn whole_screen() -> Rect {
    unsafe {
        let (left, top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        Rect { left, top, right: left + GetSystemMetrics(SM_CXVIRTUALSCREEN), bottom: top + GetSystemMetrics(SM_CYVIRTUALSCREEN) }
    }
}

/// On the current desktop and not hidden. Store apps keep hidden ("cloaked") windows around.
fn is_shown(window: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast::<c_void>(), size_of::<u32>() as u32);
        cloaked == 0 && IsWindowVisible(window).as_bool()
    }
}

/// Every visible window, front to back.
pub fn all() -> Vec<HWND> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        if is_shown(window) {
            list.push(window);
        }
        true.into()
    }
    let mut list = Vec::new();
    unsafe { _ = EnumWindows(Some(add), LPARAM((&raw mut list) as isize)) };
    list
}

/// The windows a person would say are open, front to back, as many as Claude is told about.
pub fn open() -> Vec<HWND> {
    let mut windows = every();
    windows.truncate(12);
    windows
}

/// The desktop, and what newer apps show their menus and dialogs in.
const IS_NONE: [&str; 2] = ["Progman", WINDOWS_UI];
/// The class of the parts that Windows UI shows itself in starts with this.
const WINDOWS_UI: &str = "Microsoft.UI.Content.";

/// All of them.
pub fn every() -> Vec<HWND> {
    let is_app = |window: &HWND| unsafe {
        let style = GetWindowLongPtrW(*window, GWL_EXSTYLE) as u32;
        style & WS_EX_TOOLWINDOW.0 == 0
            && !is_ours(*window)
            && !title(*window).is_empty()
            && !IS_NONE.iter().any(|start| class(*window).starts_with(start))
    };
    all().into_iter().filter(is_app).collect()
}

/// Whether it's the desktop, the taskbar, or what the arrow next to the clock shows.
pub fn is_shell(window: HWND) -> bool {
    const SHELL: [&str; 6] = [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
    ];
    SHELL.contains(&class(window).as_str())
}

/// Whether what's in it is made with the newer controls that Microsoft calls Windows UI.
pub fn is_windows_ui(window: HWND) -> bool {
    unsafe extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let is_one = class(window).starts_with(WINDOWS_UI);
        if is_one {
            unsafe { *(found.0 as *mut bool) = true };
        }
        (!is_one).into()
    }
    let mut found = class(window).starts_with(WINDOWS_UI);
    if !found {
        unsafe { _ = EnumChildWindows(Some(window), Some(look), LPARAM((&raw mut found) as isize)) };
    }
    found
}

/// Menus and other small windows an app shows over its main one.
pub fn popups(main: HWND) -> Vec<HWND> {
    let process = process(main);
    let above = all().into_iter().take_while(|window| *window != main);
    above.filter(|window| self::process(*window) == process && !bounds(*window).is_empty()).take(4).collect()
}

/// What other apps have over a window, without its own menus and Kitesurf's own windows.
fn over(main: HWND) -> impl Iterator<Item = HWND> {
    let process = process(main);
    let above = all().into_iter().take_while(move |window| *window != main);
    above.filter(move |window| self::process(*window) != process && !is_ours(*window))
}

/// Whether a picture of the screen would show something else in its place.
pub fn is_covered(main: HWND) -> bool {
    let area = bounds(main);
    is_minimized(main) || over(main).any(|window| !bounds(window).overlap(area).is_empty())
}

/// Whether nothing at all of it can be seen.
pub fn is_hidden(main: HWND) -> bool {
    const STEPS: i32 = 24;
    let area = bounds(main);
    // Something see-through may lie over everything, as some recorders do.
    let see_through = |window: &HWND| {
        let style = unsafe { GetWindowLongPtrW(*window, GWL_EXSTYLE) } as u32;
        style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0
    };
    let above = over(main).filter(|window| !see_through(window)).map(bounds).collect::<Vec<_>>();
    is_minimized(main)
        || (0..STEPS * STEPS).all(|index| {
            let part = |start: i32, size: i32, step: i32| start + (size * step + size / 2) / STEPS;
            let (x, y) = (part(area.left, area.width(), index % STEPS), part(area.top, area.height(), index / STEPS));
            above.iter().any(|over| (over.left..over.right).contains(&x) && (over.top..over.bottom).contains(&y))
        })
}

/// Whether it's still there.
pub fn is_open(window: HWND) -> bool {
    unsafe { IsWindow(Some(window)) }.as_bool() && is_shown(window)
}

/// The window the user would say they're in. Kitesurf's own box doesn't count.
pub fn front() -> Option<HWND> {
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() || is_ours(front) { first_on_screen() } else { Some(front) }
}

/// The frontmost window that isn't minimized. None if only the desktop is there.
pub fn first_on_screen() -> Option<HWND> {
    open().into_iter().find(|window| !is_minimized(*window))
}

pub fn is_minimized(window: HWND) -> bool {
    unsafe { IsIconic(window) }.as_bool()
}

/// Whether an app still takes what Windows tells it, within this time. Most of what one does with a window waits for
/// that, also forever.
pub fn responds(window: HWND, patience: Duration) -> bool {
    let (patience, nothing) = (patience.as_millis() as u32, (WPARAM(0), LPARAM(0)));
    unsafe {
        if IsHungAppWindow(window).as_bool() {
            return false;
        }
        SetLastError(ERROR_SUCCESS);
        let answer = SendMessageTimeoutW(window, WM_NULL, nothing.0, nothing.1, SMTO_ABORTIFHUNG, patience, None);
        // Those of an administrator don't let anyone ask.
        answer.0 != 0 || GetLastError() != ERROR_TIMEOUT && !IsHungAppWindow(window).as_bool()
    }
}

/// Long enough for an app that's only busy drawing.
pub const MOMENT: Duration = Duration::from_millis(400);

pub fn bring_to_front(window: HWND) -> bool {
    unsafe {
        let frozen = !responds(window, MOMENT);
        if IsIconic(window).as_bool() {
            _ = if frozen { ShowWindowAsync(window, SW_RESTORE) } else { ShowWindow(window, SW_RESTORE) };
        }
        if SetForegroundWindow(window).as_bool() && GetForegroundWindow() == window {
            return true;
        }
        // Joined with one that's frozen, this would freeze too.
        if frozen || !responds(GetForegroundWindow(), MOMENT) {
            return GetForegroundWindow() == window;
        }
        // Windows only lets the program in front hand over, so join its input for a moment.
        let (ours, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(GetForegroundWindow(), None));
        let joined = theirs != 0 && AttachThreadInput(ours, theirs, true).as_bool();
        _ = BringWindowToTop(window);
        _ = SetForegroundWindow(window);
        if joined {
            _ = AttachThreadInput(ours, theirs, false);
        }
        GetForegroundWindow() == window
    }
}
