//! Notices what changes on the screen, by comparing small pictures of it. Claude can't be shown a live
//! video, so this is what looks at the screen in between the pictures it gets.

use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::screen::{Picture, Rect};

/// The size of the pictures that only serve to see whether anything changed. Four bytes for each pixel.
pub const SMALL: (i32, i32) = (64, 36);

/// How many shades a pixel of those has to differ. Less is noise, or a blinking cursor.
const FAINT: u8 = 3;
/// What's around a spot is compared in squares of this many pixels.
const CELL: usize = 8;
/// How much brighter or darker a square has to get as a whole. A button that lights up changes less.
const NEW_SHADE: i32 = 45;
/// How much what's drawn in a square has to change, whatever its shade.
const NEW_SHAPE: i32 = 14;
/// Fewer changed squares than this are only a blinking cursor.
const FEWEST_CELLS: usize = 5;

/// Whether two small pictures differ.
pub fn differs(before: &[u8], now: &[u8]) -> bool {
    before.len() != now.len() || before.iter().zip(now).any(|(a, b)| a.abs_diff(*b) > FAINT)
}

/// Waits until the screen has stopped changing, though never for long. False if it's still changing, as with
/// a video or a progress bar.
pub fn settle(mut look: impl FnMut() -> Vec<u8>, stopped: impl Fn() -> bool) -> bool {
    const LONGEST: Duration = Duration::from_millis(1500);
    let began = Instant::now();
    sleep(Duration::from_millis(60));
    let mut before = look();
    while began.elapsed() < LONGEST && !stopped() {
        sleep(Duration::from_millis(80));
        let now = look();
        if !differs(&before, &now) {
            return true;
        }
        before = now;
    }
    false
}

/// Waits until the screen is different from `known` and has come to rest, or `longest` has passed.
pub fn wait_for_news(known: &[u8], longest: Duration, mut look: impl FnMut() -> Vec<u8>, stopped: impl Fn() -> bool) {
    const REST: Duration = Duration::from_millis(450);
    let began = Instant::now();
    let mut before = look();
    let mut resting = Instant::now();
    while began.elapsed() < longest && !stopped() {
        sleep(Duration::from_millis(120));
        let now = look();
        if differs(&before, &now) {
            resting = Instant::now();
        } else if resting.elapsed() >= REST && differs(known, &now) {
            return;
        }
        before = now;
    }
}

/// How bright each pixel is, from blue, green, red and an unused byte.
pub fn light(pixels: &[u8]) -> Vec<u8> {
    let bright = |p: &[u8; 4]| ((u32::from(p[0]) * 29 + u32::from(p[1]) * 150 + u32::from(p[2]) * 77) >> 8) as u8;
    pixels.as_chunks::<4>().0.iter().map(bright).collect()
}

/// The part of a picture to compare before clicking a point on it. Nothing has been done yet before the
/// first action of an answer, so whatever changed in the whole row came by itself: a list that moved up looks
/// the same right at the button. Later on, only the spot itself says something.
pub fn around(picture: &Picture, x: i32, y: i32, first: bool) -> Rect {
    let whole = Rect { left: 0, top: 0, right: picture.width, bottom: picture.height };
    let near = Rect { left: x - 48, top: y - 20, right: x + 48, bottom: y + 20 };
    let row = Rect { left: 0, top: y - 28, right: picture.width, bottom: y + 28 };
    let part = if first { row } else { near };
    part.overlap(whole)
}

/// Whether part of a picture looks different by now. `now` is how bright the whole of it is on the screen.
pub fn has_changed(picture: &Picture, part: Rect, now: &[u8]) -> bool {
    if picture.light.len() != (picture.width * picture.height) as usize || now.len() != picture.light.len() || part.is_empty() {
        return false;
    }
    let cut = |light: &[u8]| {
        let rows = (part.top..part.bottom).map(|y| (y * picture.width + part.left) as usize);
        rows.flat_map(|start| light[start..start + part.width() as usize].to_vec()).collect::<Vec<_>>()
    };
    let (then, now) = (cut(&picture.light), cut(now));
    changed_cells(&then, &now, part.width() as usize) >= FEWEST_CELLS
}

/// A square of brightness, row after row, and its average.
struct Cell {
    mean: i32,
    shades: Vec<i32>,
}

impl Cell {
    fn differs(&self, other: &Self) -> bool {
        let drawn = |cell: &Self| cell.shades.iter().map(|shade| shade - cell.mean).collect::<Vec<_>>();
        let shape = drawn(self).iter().zip(drawn(other)).map(|(a, b)| (a - b).abs()).sum::<i32>() / self.shades.len() as i32;
        (self.mean - other.mean).abs() > NEW_SHADE || shape > NEW_SHAPE
    }
}

fn cells(light: &[u8], width: usize) -> Vec<Cell> {
    let mut cells = Vec::new();
    for rows in light.chunks(width * CELL) {
        for left in (0..width).step_by(CELL) {
            let part = rows.chunks(width).flat_map(|row| &row[left..(left + CELL).min(width)]);
            let shades = part.map(|shade| i32::from(*shade)).collect::<Vec<_>>();
            cells.push(Cell { mean: shades.iter().sum::<i32>() / shades.len() as i32, shades });
        }
    }
    cells
}

fn changed_cells(then: &[u8], now: &[u8], width: usize) -> usize {
    cells(then, width).iter().zip(cells(now, width)).filter(|(then, now)| then.differs(now)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: i32 = 1280;
    const HEIGHT: i32 = 200;

    /// Draws boxes of (left, top, right, bottom, brightness) on a dark screen.
    fn screen(boxes: &[(i32, i32, i32, i32, u8)]) -> Picture {
        let mut light = vec![30; (WIDTH * HEIGHT) as usize];
        for (left, top, right, bottom, shade) in boxes {
            for y in *top..*bottom {
                for x in *left..*right {
                    light[(y * WIDTH + x) as usize] = *shade;
                }
            }
        }
        Picture { width: WIDTH, height: HEIGHT, light, ..Picture::default() }
    }

    /// Whether clicking at 1100, 100 would be held back.
    fn changed(before: &Picture, now: &Picture, first: bool) -> bool {
        has_changed(before, around(before, 1100, 100, first), &now.light)
    }

    const BUTTON: (i32, i32, i32, i32, u8) = (1070, 88, 1130, 112, 110);
    const LABEL: (i32, i32, i32, i32, u8) = (1088, 96, 1112, 104, 250);
    const NAME: (i32, i32, i32, i32, u8) = (80, 94, 130, 106, 230);

    #[test]
    fn a_still_screen_is_the_same() {
        let screen = screen(&[NAME, BUTTON, LABEL]);
        assert!(!changed(&screen, &screen, true) && !changed(&screen, &screen, false));
    }

    #[test]
    fn something_over_the_button_is_a_change() {
        let before = screen(&[BUTTON, LABEL]);
        let covered = screen(&[(1000, 60, 1200, 160, 255), (1020, 92, 1080, 108, 40)]);
        assert!(changed(&before, &covered, true) && changed(&before, &covered, false));
    }

    /// The button looks the same, but it's another row's by now.
    #[test]
    fn a_row_that_moved_is_a_change_before_anything_was_done() {
        let before = screen(&[NAME, BUTTON, LABEL]);
        let moved = screen(&[(80, 94, 100, 106, 230), (112, 94, 160, 106, 230), BUTTON, LABEL]);
        assert!(changed(&before, &moved, true));
        assert!(!changed(&before, &moved, false), "by then it may be what Claude typed itself");
    }

    #[test]
    fn a_highlight_or_a_blinking_cursor_is_not_a_change() {
        let before = screen(&[BUTTON, LABEL]);
        let lit = screen(&[(1070, 88, 1130, 112, 135), LABEL]);
        assert!(!changed(&before, &lit, true) && !changed(&before, &lit, false));
        let cursor = screen(&[BUTTON, LABEL, (900, 92, 902, 108, 255)]);
        assert!(!changed(&before, &cursor, true));
    }

    #[test]
    fn spots_at_the_edge_are_fine() {
        let screen = screen(&[]);
        for (x, y) in [(0, 0), (WIDTH - 1, HEIGHT - 1)] {
            assert!(!has_changed(&screen, around(&screen, x, y, true), &screen.light));
        }
    }

    /// Gives one small picture after another, and stays at the last.
    fn film(frames: &[u8]) -> impl FnMut() -> Vec<u8> {
        let mut frames = frames.iter().copied();
        let mut last = 0;
        move || {
            last = frames.next().unwrap_or(last);
            vec![last; 8]
        }
    }

    #[test]
    fn knows_a_still_screen_from_a_moving_one() {
        assert!(settle(film(&[10, 60, 90, 90]), || false));
        assert!(!settle(film(&(0..40).map(|n| n * 6).collect::<Vec<_>>()), || false));
    }

    #[test]
    fn waits_for_something_new_that_has_come_to_rest() {
        let time = |known: u8, frames: &[u8], longest: u64| {
            let began = Instant::now();
            wait_for_news(&[known; 8], Duration::from_millis(longest), film(frames), || false);
            began.elapsed().as_millis()
        };
        let loading = time(0, &[0, 0, 0, 20, 40, 60, 80, 100], 5000);
        assert!((1200..2500).contains(&loading), "{loading} ms");
        let nothing_new = time(0, &[0], 900);
        assert!((880..1500).contains(&nothing_new), "{nothing_new} ms");
        let already_there = time(0, &[50], 5000);
        assert!((440..1000).contains(&already_there), "{already_there} ms");
        assert!(time(0, &[0], 0) < 200);
    }
}
