//! Pictures of a window. Plain GDI: it needs no graphics card memory, and one picture now and then doesn't
//! need more speed.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindowVisible, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

use super::overlay;
use super::windows_list::{MOMENT, bounds, responds};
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
    pub fn pixels(&self, area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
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

/// Everything there is on a part of the screen, with these parts of it in black. They're asked for twice, because one
/// may come up just then.
pub fn take_around(area: Rect, source: &Source, private: impl Fn() -> Vec<Rect>) -> Option<Picture> {
    let (width, height) = fit(area.width(), area.height(), WIDEST, TALLEST);
    let pixels = around(area, source, (width, height), private)?;
    let light = light(&pixels);
    Some(Picture { light, area, ..encode(&Shot { width, height, pixels })? })
}

/// The pixels of that.
pub fn around(area: Rect, source: &Source, (width, height): (i32, i32), private: impl Fn() -> Vec<Rect>) -> Option<Vec<u8>> {
    if area.is_empty() {
        return None;
    }
    let mut hidden = private();
    let mut pixels = source.pixels(area, width, height)?;
    hidden.extend(private());
    for part in hidden {
        blacken(&mut pixels, area, (width, height), part);
    }
    Some(pixels)
}

fn blacken(pixels: &mut [u8], area: Rect, (width, height): (i32, i32), part: Rect) {
    let part = part.overlap(area);
    if part.is_empty() {
        return;
    }
    // One more on each side, because a pixel there is mixed from both.
    let along = |at: i32, size: i32, whole: i32| (i64::from(at) * i64::from(size) / i64::from(whole)) as i32;
    let left = (along(part.left - area.left, width, area.width()) - 1).max(0);
    let right = (along(part.right - area.left, width, area.width()) + 2).min(width);
    let top = (along(part.top - area.top, height, area.height()) - 1).max(0);
    let bottom = (along(part.bottom - area.top, height, area.height()) + 2).min(height);
    for y in top..bottom {
        pixels[((y * width + left) * 4) as usize..((y * width + right) * 4) as usize].fill(0);
    }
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

/// The part of the screen, and how large its picture is.
type Size = (Rect, i32, i32);

/// Part of the screen at another size, as blue, green, red and an unused byte.
pub fn pixels(area: Rect, width: i32, height: i32) -> Option<Vec<u8>> {
    /// The pictures of one request come in a few sizes.
    const SIZES: usize = 4;
    static REALLY_BLACK: Mutex<VecDeque<(Size, Vec<usize>)>> = Mutex::new(VecDeque::new());
    let really_black = || REALLY_BLACK.lock().unwrap_or_else(PoisonError::into_inner);
    let take = || unsafe {
        let screen = GetDC(None);
        let pixels = shrunk(screen, area, width, height);
        ReleaseDC(None, screen);
        pixels
    };
    let of = (area, width, height);
    let known = really_black().iter().find(|(other, _)| *other == of).map(|(_, rows)| rows.clone()).unwrap_or_default();
    let (pixels, black) = without_gaps(take, width as usize, &known)?;
    if black != known {
        let mut all = really_black();
        all.retain(|(other, _)| *other != of);
        all.push_back((of, black));
        if all.len() > SIZES {
            all.pop_front();
        }
    }
    Some(pixels)
}

/// While a window is left out of pictures, Windows now and then gives one with black rows across it, however long one
/// waits first. Those are seldom there the next time, and what's really black always is. It gives the rows that are
/// really black too, and doesn't look again when those are the ones it already `known`.
fn without_gaps(mut take: impl FnMut() -> Option<Vec<u8>>, width: usize, known: &[usize]) -> Option<(Vec<u8>, Vec<usize>)> {
    const MOST: usize = 4;
    /// So often in the same place is no coincidence.
    const SURE: usize = 3;
    let black = |pixels: &[u8]| {
        let rows = pixels.chunks(width * 4).enumerate();
        let is_black = |row: &[u8]| row.as_chunks::<4>().0.iter().all(|pixel| pixel[..3] == [0; 3]);
        rows.filter(|(_, row)| is_black(row)).map(|(index, _)| index).collect::<Vec<_>>()
    };
    let mut best = take()?;
    let mut fewest = black(&best);
    let mut times = 1;
    for _ in 1..MOST {
        if fewest.is_empty() || fewest == known || times == SURE {
            break;
        }
        let Some(again) = take() else { break };
        let rows = black(&again);
        if rows.len() < fewest.len() {
            (best, fewest, times) = (again, rows, 1);
        } else if rows == fewest {
            times += 1;
        }
    }
    let is_sure = fewest.is_empty() || times == SURE;
    Some((best, if is_sure { fewest } else { known.to_vec() }))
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
            if responds(*window, MOMENT) && PrintWindow(*window, one.0, EVERYTHING).as_bool() {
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

    /// Three pixels wide, with these rows black.
    fn rows(black: &[usize]) -> Vec<u8> {
        (0..6).flat_map(|row| if black.contains(&row) { [0, 0, 0, 255] } else { [9, 90, 0, 255] }.repeat(3)).collect()
    }

    #[test]
    fn a_picture_with_a_gap_is_taken_again() {
        for (takes, known, best, count) in [
            (vec![vec![]], vec![], vec![], 1),
            (vec![vec![0, 1, 2], vec![]], vec![], vec![], 2),
            (vec![vec![0, 1, 2], vec![4, 5], vec![]], vec![], vec![], 3),
            (vec![vec![0, 1, 2], vec![0, 1, 2], vec![]], vec![], vec![], 3),
            // A black bar at the bottom that's really there.
            (vec![vec![5]; 3], vec![], vec![5], 3),
            (vec![vec![5]], vec![5], vec![5], 1),
            (vec![vec![2, 3, 5], vec![5]], vec![5], vec![5], 2),
            (vec![vec![2, 3, 5], vec![5], vec![5], vec![5]], vec![], vec![5], 4),
        ] {
            let mut taken = 0;
            let take = || {
                taken += 1;
                Some(rows(&takes[taken - 1]))
            };
            assert_eq!(without_gaps(take, 3, &known), Some((rows(&best), best)), "{takes:?}");
            assert_eq!(taken, count, "{takes:?}");
        }
        assert_eq!(without_gaps(|| None, 3, &[]), None);
        // It never comes out right, so the best one has to do, and nothing is learned from it.
        let mut takes = [vec![0, 1, 2], vec![4, 5], vec![3], vec![1, 2]].into_iter();
        let take = || Some(rows(&takes.next().expect("four at most")));
        assert_eq!(without_gaps(take, 3, &[5]), Some((rows(&[3]), vec![5])));
    }

    #[test]
    fn private_windows_are_black_in_a_picture_of_everything() {
        let area = Rect { left: 100, top: 0, right: 300, bottom: 100 };
        let mut pixels = vec![200; 100 * 50 * 4];
        blacken(&mut pixels, area, (100, 50), Rect { left: 140, top: -50, right: 200, bottom: 40 });
        let at = |x: usize, y: usize| pixels[(y * 100 + x) * 4];
        assert_eq!([at(20, 0), at(49, 19), at(35, 10)], [0, 0, 0]);
        assert_eq!([at(15, 10), at(55, 10), at(35, 25)], [200, 200, 200]);
        let before = pixels.clone();
        blacken(&mut pixels, area, (100, 50), Rect { left: 400, top: 0, right: 500, bottom: 40 });
        assert_eq!(pixels, before, "one that's on another monitor");
    }

    #[test]
    fn pictures_keep_their_shape() {
        let fit = |width, height| fit(width, height, WIDEST, TALLEST);
        assert_eq!(fit(1920, 1080), (1280, 720));
        assert_eq!(fit(800, 600), (800, 600));
        assert_eq!(fit(1000, 2000), (400, 800));
        assert_eq!(fit(5000, 2), (1280, 1));
    }
}
