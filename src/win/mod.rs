//! Everything that talks to Windows.

pub mod apps;
mod art;
pub mod clock;
pub mod command;
pub mod desk;
pub mod eyes;
pub mod guard;
pub mod hands;
pub mod keys;
pub mod menu;
pub mod monitors;
pub mod overlay;
pub mod own;
pub mod paint;
pub mod picture;
pub mod reader;
pub mod save;
pub mod shell;
pub mod startup;
mod surface;
mod touch;
pub mod windows_list;

use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

use crate::screen::Rect;

/// Text as Windows wants it: UTF-16 with a zero at the end.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A thread needs one of these before it can use the reader or start apps.
pub struct Com;

impl Com {
    pub fn start() -> Self {
        unsafe { _ = CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

impl From<RECT> for Rect {
    fn from(rect: RECT) -> Self {
        Self { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom }
    }
}
