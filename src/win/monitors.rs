//! The monitors, and moving windows from one to another.

use std::mem::size_of;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

use super::windows_list::{bounds, is_minimized};
use crate::screen::{Monitor, Rect};

const MAIN: u32 = 1;

fn look_up(monitor: HMONITOR) -> Monitor {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut same) = (96, 96);
    unsafe {
        _ = GetMonitorInfoW(monitor, &mut info);
        _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    let percent = dpi as i32 * 100 / 96;
    Monitor { area: info.rcMonitor.into(), room: info.rcWork.into(), is_main: info.dwFlags & MAIN != 0, percent }
}

/// All of them: the main one first, and the others from left to right.
pub fn all() -> Vec<Monitor> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        unsafe { &mut *(list.0 as *mut Vec<Monitor>) }.push(look_up(monitor));
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    unsafe { _ = EnumDisplayMonitors(None, None, Some(add), LPARAM((&raw mut list) as isize)) };
    list.sort_by_key(|monitor| (!monitor.is_main, monitor.area.left, monitor.area.top));
    list
}

/// The one at this point, or the nearest.
pub fn at((x, y): (i32, i32)) -> Monitor {
    look_up(unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) })
}

/// The one that most of a window is on. A minimized one counts where it would come back.
pub fn of(window: HWND) -> Monitor {
    let place = placement(window).filter(|_| is_minimized(window)).map(|place| Rect::from(place.rcNormalPosition));
    at(place.unwrap_or_else(|| bounds(window)).center())
}

fn placement(window: HWND) -> Option<WINDOWPLACEMENT> {
    let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(window, &mut place) }.ok()?;
    Some(place)
}

fn is_maximized(window: HWND) -> bool {
    placement(window).is_some_and(|place| place.showCmd == SW_SHOWMAXIMIZED.0 as u32)
}

/// Puts a window there with the size of that place, over the others but without the keyboard. `room` is what it has to
/// stay in if it can't get that small.
pub fn arrange(window: HWND, goal: Rect, room: Rect) -> Result<(), String> {
    const LONGEST: Duration = Duration::from_millis(600);
    const NEARLY: i32 = 3;
    if goal.width() < 50 || goal.height() < 50 {
        return Err("that place is too small for a window, or not on the monitor".into());
    }
    if is_minimized(window) || is_maximized(window) {
        let mut place = placement(window).ok_or("that window is gone")?;
        place.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        unsafe { _ = SetWindowPlacement(window, &place) };
        sleep(Duration::from_millis(50));
    }
    let near = |a: Rect, b: Rect| {
        let sides = [a.left - b.left, a.top - b.top, a.right - b.right, a.bottom - b.bottom];
        sides.iter().all(|by| by.abs() <= NEARLY)
    };
    let (before, mut goal) = (bounds(window), goal);
    // Once more where things are shown larger, or for one that doesn't get that small.
    for _ in 0..3 {
        // Windows counts an edge of it that nobody can see.
        let (mut whole, seen) = (RECT::default(), bounds(window));
        unsafe { _ = GetWindowRect(window, &mut whole) };
        let (left, top) = (goal.left - (seen.left - whole.left), goal.top - (seen.top - whole.top));
        let (right, bottom) = (goal.right + (whole.right - seen.right), goal.bottom + (whole.bottom - seen.bottom));
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        unsafe { _ = SetWindowPos(window, None, left, top, right - left, bottom - top, flags) };
        let began = Instant::now();
        while !near(bounds(window), goal) && began.elapsed() < LONGEST {
            sleep(Duration::from_millis(20));
        }
        let now = bounds(window);
        if near(now, goal) {
            break;
        }
        // As near as it fits.
        let inside = |at: i32, size: i32, from: i32, to: i32| at.min(to - size).max(from);
        goal.left = inside(goal.left, now.width(), room.left, room.right);
        goal.top = inside(goal.top, now.height(), room.top, room.bottom);
        (goal.right, goal.bottom) = (goal.left + now.width(), goal.top + now.height());
    }
    raise(window);
    let now = bounds(window);
    if near(now, before) && !near(now, goal) {
        Err("it stayed where it was, so it may not let itself be moved".into())
    } else {
        Ok(())
    }
}

/// Makes it as large as the monitor.
pub fn fill(window: HWND, on: &Monitor) -> Result<(), String> {
    if of(window) != *on {
        put(window, on)?;
    }
    unsafe { _ = ShowWindowAsync(window, SW_MAXIMIZE) };
    let began = Instant::now();
    while !is_maximized(window) {
        if began.elapsed() > Duration::from_secs(1) {
            return Err("it doesn't let itself be maximized".into());
        }
        sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub fn put_away(window: HWND) -> Result<(), String> {
    unsafe { _ = ShowWindowAsync(window, SW_SHOWMINNOACTIVE) };
    let began = Instant::now();
    while !is_minimized(window) {
        if began.elapsed() > Duration::from_secs(1) {
            return Err("it doesn't let itself be minimized".into());
        }
        sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// Over all the others, without giving it the keyboard.
fn raise(window: HWND) {
    unsafe {
        let stays = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        let to =
            |place| SetWindowPos(window, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        // Windows only lets another app's window come up this way.
        _ = to(HWND_TOPMOST);
        if !stays {
            _ = to(HWND_NOTOPMOST);
        }
    }
}

/// Moves a window to the same place on another monitor. It doesn't give it the keyboard, except that Windows does
/// that by itself for one that fills the screen.
pub fn put(window: HWND, to: &Monitor) -> Result<(), String> {
    let from = of(window);
    if from == *to {
        return Ok(());
    }
    let mut place = placement(window).ok_or("that window is gone")?;
    let fills = place.showCmd == SW_SHOWMAXIMIZED.0 as u32;
    if fills || is_minimized(window) {
        // This is where it goes when it's no longer that large, or that small.
        let normal = to.moved(place.rcNormalPosition.into(), &from);
        place.rcNormalPosition = RECT { left: normal.left, top: normal.top, right: normal.right, bottom: normal.bottom };
        place.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        unsafe { _ = SetWindowPlacement(window, &place) };
        if fills {
            unsafe { _ = ShowWindow(window, SW_MAXIMIZE) };
        }
    } else {
        let mut now = RECT::default();
        unsafe { _ = GetWindowRect(window, &mut now) };
        let goal = to.moved(now.into(), &from);
        // Where things are shown larger, many windows change their size after the first one.
        for _ in 0..2 {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe { _ = SetWindowPos(window, None, goal.left, goal.top, goal.width(), goal.height(), flags) };
            sleep(Duration::from_millis(30));
        }
    }
    if of(window) == *to { Ok(()) } else { Err("the window didn't go to that monitor".into()) }
}
