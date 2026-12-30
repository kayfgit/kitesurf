//! The date and time, and what's running on what, for the logs.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

use super::windows_list::whole_screen;
use crate::log;
use crate::settings::{self, Settings};

/// Such as "2026-12-30 14.22.05", which can be part of a file's name.
pub fn now() -> String {
    written(unsafe { GetLocalTime() })
}

fn written(time: SYSTEMTIME) -> String {
    let SYSTEMTIME { wYear, wMonth, wDay, wHour, wMinute, wSecond, .. } = time;
    format!("{wYear:04}-{wMonth:02}-{wDay:02} {wHour:02}.{wMinute:02}.{wSecond:02}")
}

/// When Kitesurf's own exe was made, which says more than its version while it's being worked on.
fn made() -> Option<String> {
    use std::os::windows::fs::MetadataExt;
    let time = std::fs::metadata(std::env::current_exe().ok()?).ok()?.last_write_time();
    let file = FILETIME { dwLowDateTime: time as u32, dwHighDateTime: (time >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(written(local))
}

pub fn about() -> String {
    let screen = whole_screen();
    format!(
        "{}, built {}, on {}, screen {}x{}",
        env!("CARGO_PKG_VERSION"),
        made().as_deref().unwrap_or("some time"),
        now(),
        screen.width(),
        screen.height()
    )
}

/// Writes down something that isn't part of a request, if the user keeps logs.
pub fn event(text: &str) {
    if let Some(logs) = settings::logs().filter(|_| Settings::load().logs) {
        log::event(&logs, &now(), text);
    }
}
