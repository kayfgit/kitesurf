//! Pictures of a window. Plain GDI: it needs no graphics card memory, and one picture now and then doesn't
//! need more speed.

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

use super::overlay;
use super::windows_list::bounds;
use crate::film::Shot;
use crate::screen::{Picture, Rect};
use crate::watch::light;

/// The size Claude sees well without a picture costing much.
const WIDEST: i32 = 1280;
const TALLEST: i32 = 800;
const QUALITY: u8 = 75;

/// Where a picture comes from.
#[derive(Clone, Debug)]
pub enum Source {
    /// The screen, without Kitesurf's own box.
    Screen(Option<HWND>),
    /// These windows, front to back, as they'd look if nothing covered them.
    Windows(Vec<HWND>),
}

impl Source {
    fn pixels(&self, area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
        match self {
            Self::Screen(ours) => without(*ours, area, width, height),
            Self::Windows(windows) => printed(windows, area, width, height),
        }
    }
}

pub fn take(area: Rect, source: &Source) -> Option<Picture> {
    if area.is_empty() {
        return None;
    }
    let (width, height) = fit(area.width(), area.height(), WIDEST, TALLEST);
    let pixels = source.pixels(area, width, height)?;
    let light = light(&pixels);
    Some(Picture { light, area, ..encode(&Shot { width, height, pixels })? })
}

/// Only as a JPEG, without where it's from.
pub fn encode(shot: &Shot) -> Option<Picture> {
    let (width, height) = (shot.width, shot.height);
    let mut jpeg = Vec::with_capacity(128 * 1024);
    let encoder = jpeg_encoder::Encoder::new(&mut jpeg, QUALITY);
    encoder.encode(&shot.pixels, width as u16, height as u16, jpeg_encoder::ColorType::Bgra).ok()?;
    Some(Picture { jpeg, width, height, ..Picture::default() })
}

/// How bright a picture would be if it were taken now.
pub fn light_now(picture: &Picture, source: &Source) -> Option<Vec<u8>> {
    source.pixels(picture.area, picture.width, picture.height).map(|pixels| light(&pixels))
}

/// Leaves a window out of every picture of the screen, or lets it back in.
pub fn leave_out(window: HWND, out: bool) {
    unsafe { _ = SetWindowDisplayAffinity(window, if out { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }) };
}

/// Part of the screen without Kitesurf's own box and drawings.
fn without(ours: Option<HWND>, area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
    let covers = |window: &HWND| unsafe { IsWindowVisible(*window) }.as_bool() && !bounds(*window).overlap(area).is_empty();
    let in_the_way = ours.into_iter().chain(overlay::windows()).filter(covers).collect::<Vec<_>>();
    for window in &in_the_way {
        leave_out(*window, true);
    }
    if !in_the_way.is_empty() {
        unsafe { _ = DwmFlush() };
    }
    let pixels = pixels(area, width, height);
    for window in in_the_way {
        leave_out(window, false);
    }
    pixels
}

/// Shrinks to fit, and never enlarges.
pub fn fit(width: i32, height: i32, widest: i32, tallest: i32) -> (i32, i32) {
    let shrink = (f64::from(widest) / f64::from(width)).min(f64::from(tallest) / f64::from(height)).min(1.0);
    let scaled = |size: i32| ((f64::from(size) * shrink).round() as i32).max(1);
    (scaled(width), scaled(height))
}

/// Part of the screen at another size, as blue, green, red and an unused byte.
pub fn pixels(area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
    unsafe {
        let screen = GetDC(None);
        let pixels = shrunk(screen, area, width, height);
        ReleaseDC(None, screen);
        pixels
    }
}

/// The same from windows that something else covers. Each app draws its own again for this.
pub fn printed(windows: &[HWND], area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
    /// Also what the graphics card draws, as in browsers.
    const EVERYTHING: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    if area.is_empty() {
        return None;
    }
    let whole = Canvas::new(area.width(), area.height())?;
    for window in windows.iter().rev() {
        let mut rect = RECT::default();
        unsafe { GetWindowRect(*window, &mut rect) }.ok()?;
        let place = Rect::from(rect);
        let one = Canvas::new(place.width(), place.height())?;
        unsafe {
            if PrintWindow(*window, one.0, EVERYTHING).as_bool() {
                let (x, y) = (place.left - area.left, place.top - area.top);
                _ = BitBlt(whole.0, x, y, place.width(), place.height(), Some(one.0), 0, 0, SRCCOPY);
            }
        }
    }
    shrunk(whole.0, Rect { left: 0, top: 0, right: area.width(), bottom: area.height() }, width, height)
}

struct Canvas(HDC, HBITMAP);

impl Canvas {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let screen = GetDC(None);
            let (memory, bitmap) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, width, height));
            ReleaseDC(None, screen);
            let canvas = Self(memory, bitmap);
            SelectObject(memory, bitmap.into());
            (!bitmap.is_invalid()).then_some(canvas)
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            _ = DeleteDC(self.0);
            _ = DeleteObject(self.1.into());
        }
    }
}

fn shrunk(from: HDC, area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative means the top row comes first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let memory = CreateCompatibleDC(Some(from));
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let pixels = bitmap.and_then(|bitmap| {
            let before = SelectObject(memory, bitmap.into());
            // Averages the pixels, so that small text stays readable.
            SetStretchBltMode(memory, HALFTONE);
            _ = SetBrushOrgEx(memory, 0, 0, None);
            let (left, top) = (area.left, area.top);
            let copied =
                StretchBlt(memory, 0, 0, width, height, Some(from), left, top, area.width(), area.height(), SRCCOPY).as_bool();
            _ = GdiFlush();
            let pixels = copied.then(|| std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize).to_vec());
            SelectObject(memory, before);
            _ = DeleteObject(bitmap.into());
            pixels
        });
        _ = DeleteDC(memory);
        pixels
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_shape() {
        let fit = |width, height| fit(width, height, WIDEST, TALLEST);
        assert_eq!(fit(1920, 1080), (1280, 720));
        assert_eq!(fit(800, 600), (800, 600));
        assert_eq!(fit(1000, 2000), (400, 800));
        assert_eq!(fit(5000, 2), (1280, 1));
    }
}
