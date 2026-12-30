//! A made-up screen in memory, drawn with GDI. Nothing here reaches the real one.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

pub const WIDTH: i32 = 1280;
pub const HEIGHT: i32 = 800;

pub struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut c_void,
}

/// 0xRRGGBB, as everywhere but in GDI.
fn color(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | (rgb & 0xFF00) | (rgb >> 16) & 0xFF)
}

impl Canvas {
    pub fn new() -> Self {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: WIDTH,
                biHeight: -HEIGHT,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).expect("a bitmap");
            SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            Self { dc, bitmap, bits }
        }
    }

    pub fn rect(&self, x: i32, y: i32, width: i32, height: i32, rgb: u32) {
        unsafe {
            let brush = CreateSolidBrush(color(rgb));
            FillRect(self.dc, &RECT { left: x, top: y, right: x + width, bottom: y + height }, brush);
            _ = DeleteObject(brush.into());
        }
    }

    pub fn text(&self, x: i32, y: i32, size: i32, rgb: u32, text: &str) {
        self.write(RECT { left: x, top: y, right: WIDTH, bottom: HEIGHT }, size, rgb, text, DT_LEFT | DT_NOPREFIX);
    }

    pub fn button(&self, area: (i32, i32, i32, i32), size: i32, back: u32, front: u32, text: &str) {
        let (x, y, width, height) = area;
        self.rect(x, y, width, height, back);
        let area = RECT { left: x, top: y, right: x + width, bottom: y + height };
        self.write(area, size, front, text, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    }

    fn write(&self, mut area: RECT, size: i32, rgb: u32, text: &str, how: DRAW_TEXT_FORMAT) {
        // An empty list has no real address, and GDI looks at it anyway.
        if text.is_empty() {
            return;
        }
        unsafe {
            let (set, clip, quality) = (DEFAULT_CHARSET, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY);
            let font = CreateFontW(-size, 0, 0, 0, 400, 0, 0, 0, set, OUT_DEFAULT_PRECIS, clip, quality, 0, w!("Segoe UI"));
            let before = SelectObject(self.dc, font.into());
            SetTextColor(self.dc, color(rgb));
            DrawTextW(self.dc, &mut text.encode_utf16().collect::<Vec<_>>(), &mut area, how);
            SelectObject(self.dc, before);
            _ = DeleteObject(font.into());
        }
    }

    pub fn pixels(&self) -> &[u8] {
        unsafe {
            _ = GdiFlush();
            std::slice::from_raw_parts(self.bits.cast(), (WIDTH * HEIGHT * 4) as usize)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            _ = DeleteDC(self.dc);
            _ = DeleteObject(self.bitmap.into());
        }
    }
}
