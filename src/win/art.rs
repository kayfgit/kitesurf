//! Real pictures to put on the screen: from a file, from the clipboard, or from pixels.

use std::ptr::null_mut;
use std::sync::Arc;

use windows::Win32::Graphics::Gdi::{HBITMAP, HPALETTE};
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::Ole::CF_BITMAP;
use windows::core::HSTRING;

use super::paint::{FORMAT, start};
use super::picture::fit;
use crate::ink::Image;

/// Larger than this, more of it than a screen shows would only cost memory.
const LARGEST: (i32, i32) = (1920, 1200);
/// More than any camera has. Opening it would take all the memory there is.
const MOST_PIXELS: u64 = 120_000_000;

/// From a file on this PC. Only from there: a path to another computer would sign the user in on it.
pub fn load(path: &str) -> Result<Image, String> {
    let path = local(path, |name| std::env::var(name).ok())?;
    if !std::path::Path::new(&path).is_file() {
        return Err(format!("there's no file {path}"));
    }
    with_plus(|image| unsafe { GdipLoadImageFromFile(&HSTRING::from(path.as_str()), image) })
        .ok_or_else(|| format!("Windows can't open {path} as a picture"))
}

/// Whatever picture was copied last.
pub fn copied() -> Result<Image, String> {
    const NOTHING: &str = "no picture is on the clipboard";
    unsafe {
        OpenClipboard(None).map_err(|_| "another app is using the clipboard")?;
        let found = GetClipboardData(u32::from(CF_BITMAP.0)).ok().and_then(|bitmap| {
            with_plus(|image| GdipCreateBitmapFromHBITMAP(HBITMAP(bitmap.0), HPALETTE::default(), image.cast()))
        });
        _ = CloseClipboard();
        found.ok_or_else(|| NOTHING.into())
    }
}

/// From pixels that say nothing about how solid they are, as those of the screen.
pub fn solid(width: i32, height: i32, mut pixels: Vec<u8>) -> Image {
    pixels.iter_mut().skip(3).step_by(4).for_each(|solid| *solid = 255);
    Image { width, height, pixels: Arc::new(pixels) }
}

/// A full path on a drive of this PC, with names such as %USERPROFILE% filled in.
fn local(path: &str, known: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut out = String::new();
    for (index, part) in path.trim().split('%').enumerate() {
        out += &if index % 2 == 1 { known(part).ok_or(format!("there's no %{part}% here"))? } else { part.to_owned() };
    }
    let out = out.replace('\\', "/");
    match out.as_bytes() {
        [drive, b':', b'/', ..] if drive.is_ascii_alphabetic() && !out[2..].contains(':') => Result::Ok(out),
        _ => Err("a picture needs a full path on this PC, such as %USERPROFILE%/Pictures/NAME".into()),
    }
}

/// Opens a picture, turns it the way it was taken, and makes it small enough.
fn with_plus(open: impl FnOnce(*mut *mut GpImage) -> Status) -> Option<Image> {
    if !start() {
        return None;
    }
    let mut image = null_mut();
    if open(&mut image) != Ok || image.is_null() {
        return None;
    }
    let done = unsafe { upright(image).and_then(|()| shrunk(image)) };
    unsafe { GdipDisposeImage(image) };
    done
}

/// Phones keep a photo as the camera lay, and only note how it was held.
unsafe fn upright(image: *mut GpImage) -> Option<()> {
    const HELD: u32 = 0x0112;
    let (mut wide, mut tall, mut size) = (0, 0, 0);
    unsafe {
        GdipGetImageWidth(image, &mut wide);
        GdipGetImageHeight(image, &mut tall);
        if wide == 0 || tall == 0 || u64::from(wide) * u64::from(tall) > MOST_PIXELS {
            return None;
        }
        if GdipGetPropertyItemSize(image, HELD, &mut size) != Ok || size as usize <= size_of::<PropertyItem>() || size > 256 {
            return Some(());
        }
        // Its value is in the same place, right after it.
        let mut item = [0u64; 32];
        let item = item.as_mut_ptr().cast::<PropertyItem>();
        if GdipGetPropertyItem(image, HELD, size, item) == Ok && !(*item).value.is_null() {
            let turn = match *(*item).value.cast::<u16>() {
                2 => RotateNoneFlipX,
                3 => Rotate180FlipNone,
                4 => Rotate180FlipX,
                5 => Rotate90FlipX,
                6 => Rotate90FlipNone,
                7 => Rotate270FlipX,
                8 => Rotate270FlipNone,
                _ => return Some(()),
            };
            GdipImageRotateFlip(image, turn);
        }
    }
    Some(())
}

unsafe fn shrunk(image: *mut GpImage) -> Option<Image> {
    let (mut wide, mut tall) = (0, 0);
    unsafe {
        GdipGetImageWidth(image, &mut wide);
        GdipGetImageHeight(image, &mut tall);
        let (width, height) = fit(wide as i32, tall as i32, LARGEST.0, LARGEST.1);
        let pixels = vec![0u8; (width * height * 4) as usize];
        let (mut bitmap, mut graphics) = (null_mut(), null_mut());
        GdipCreateBitmapFromScan0(width, height, width * 4, FORMAT, Some(pixels.as_ptr()), &mut bitmap);
        if bitmap.is_null() {
            return None;
        }
        GdipGetImageGraphicsContext(bitmap.cast(), &mut graphics);
        let mut done = Status(1);
        if !graphics.is_null() {
            GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf);
            done = GdipDrawImageRect(graphics, image, 0.0, 0.0, width as f32, height as f32);
            GdipFlush(graphics, FlushIntentionSync);
            GdipDeleteGraphics(graphics);
        }
        GdipDisposeImage(bitmap.cast());
        (done == Ok).then(|| Image { width, height, pixels: Arc::new(pixels) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_on_this_pc_are_opened() {
        let known = |name: &str| (name == "USERPROFILE").then(|| r"C:\Users\me".to_owned());
        assert_eq!(local("%USERPROFILE%/Pictures/a b.png", known).unwrap(), "C:/Users/me/Pictures/a b.png");
        assert_eq!(local(r"D:\x.jpg", known).unwrap(), "D:/x.jpg");
        for no in
            ["//server/share/x.png", r"\\server\x.png", "x.png", "https://a.b/x.png", "C:x.png", "%NO%/x.png", "C:/x.png:y", ""]
        {
            assert!(local(no, known).is_err(), "{no}");
        }
    }

    #[test]
    fn opens_a_picture_and_keeps_its_colors() {
        // Two pixels side by side, red and blue, as a file without any packing.
        let mut file = b"BM".to_vec();
        for number in [62u32, 0, 54, 40, 2, 1, 0x0018_0001, 0, 8, 0, 0, 0, 0] {
            file.extend(number.to_le_bytes());
        }
        file.extend([0, 0, 255, 255, 0, 0, 0, 0]);
        let path = std::env::temp_dir().join(format!("kitesurf-{}.bmp", std::process::id()));
        std::fs::write(&path, file).unwrap();
        let image = load(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        let image = image.unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.pixels[..], [0, 0, 255, 255, 255, 0, 0, 255]);
        assert!(load(path.to_str().unwrap()).unwrap_err().contains("no file"));
    }
}
