//! The monitors, and moving windows from one to another.

use std::mem::size_of;
use std::thread::sleep;
use std::time::Duration;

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
