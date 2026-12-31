//! See-through windows: memory that Windows can show, and showing it.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::paint::paint;
use crate::ink::Mark;
use crate::screen::Rect;

/// Paints part of the monitor and shows it in the window, which moves there.
pub fn put(window: HWND, surface: &mut Option<Surface>, marks: &[Mark], part: Rect, space: Rect) {
    let (width, height) = (part.width(), part.height());
    if surface.as_ref().is_none_or(|surface| (surface.width, surface.height) != (width, height)) {
        *surface = None; // Frees the old one first.
        *surface = Surface::new(width, height);
    }
    let Some(surface) = surface else { return };
    paint(marks, part, surface.pixels());
    present(window, surface, POINT { x: space.left + part.left, y: space.top + part.top });
}

fn blend(solid: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: solid,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    }
}

/// Shows what was painted, with the window's corner at `place`.
pub fn present(window: HWND, surface: &Surface, place: POINT) {
    let (size, from, blend) = (SIZE { cx: surface.width, cy: surface.height }, POINT::default(), blend(255));
    unsafe {
        let source = Some(surface.memory);
        _ = UpdateLayeredWindow(
            window,
            None,
            Some(&place),
            Some(&size),
            source,
            Some(&from),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        if !IsWindowVisible(window).as_bool() {
            _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
    }
}

/// Memory that Windows can show.
pub struct Surface {
    memory: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    pub width: i32,
    height: i32,
}

impl Surface {
    pub fn new(width: i32, height: i32) -> Option<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits: *mut c_void = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let memory = CreateCompatibleDC(None);
            SelectObject(memory, bitmap.into());
            Some(Self { memory, bitmap, bits: bits.cast(), width, height })
        }
    }

    pub fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height * 4) as usize) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            _ = DeleteDC(self.memory);
            _ = DeleteObject(self.bitmap.into());
        }
    }
}
