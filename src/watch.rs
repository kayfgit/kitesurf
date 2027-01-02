//! Notices what changes on the screen, by comparing small pictures of it. Claude can't be shown a live
//! video, so this is what looks at the screen in between the pictures it gets.

use std::collections::VecDeque;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::screen::{Picture, Rect};

/// The size of the pictures that only serve to see whether anything changed. Four bytes for each pixel.
pub const SMALL: (i32, i32) = (64, 36);
/// And of those that show small things too, such as the balls on a table seen from above.
pub const FINE: (i32, i32) = (192, 108);

/// One look at the screen, at both sizes.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub small: Vec<u8>,
    pub fine: Vec<u8>,
}

/// How many shades a pixel of those has to differ. Less is noise, or a blinking cursor.
const FAINT: u8 = 3;
/// How many shades it has to differ to count as something that moves. In 3D games, light and shadow always change a
/// little.
const CLEAR: u8 = 10;
/// The part of a picture that may move without anything happening, such as leaves, or a loading sign.
pub const FEW: f32 = 0.02;
/// Enough for a small ball, if it isn't something that never stops.
pub const LITTLE: f32 = 0.002;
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

/// Whether anything at all is different between two fine pictures.
fn stirs(before: &[u8], now: &[u8]) -> bool {
    let (one, two) = (before.as_chunks::<4>().0, now.as_chunks::<4>().0);
    before.len() != now.len() || one.iter().zip(two).any(|(a, b)| is_apart(a, b, FINE_SHADES))
}

/// Which part of it moved between two small pictures.
pub fn moved(before: &[u8], now: &[u8]) -> f32 {
    if before.len() != now.len() {
        return 1.0;
    }
    let (before, now) = (before.as_chunks::<4>().0, now.as_chunks::<4>().0);
    let count = before.iter().zip(now).filter(|(a, b)| is_apart(a, b, CLEAR)).count();
    count as f32 / now.len().max(1) as f32
}

/// After so many looks, it's clear which places never stop.
const KNOWN_AFTER: u32 = 6;

/// Learns which places never stop moving, such as a leaf in the wind or a loading sign, so that something small that
/// goes somewhere stands out.
#[derive(Default)]
pub struct Restless {
    /// How often each pixel moved, and out of how many times.
    times: Vec<u32>,
    of: u32,
}

impl Restless {
    pub fn learn(&mut self, before: &[u8], now: &[u8]) {
        if self.times.len() != now.len() / 4 || before.len() != now.len() {
            *self = Self { times: vec![0; now.len() / 4], of: 0 };
        }
        self.of += 1;
        for ((a, b), times) in before.as_chunks::<4>().0.iter().zip(now.as_chunks::<4>().0).zip(&mut self.times) {
            *times += u32::from(is_apart(a, b, CLEAR));
        }
    }

    fn has(&self, pixel: usize) -> bool {
        self.of >= KNOWN_AFTER && self.times.get(pixel).is_some_and(|times| times * 3 >= self.of)
    }

    /// Like `moved`, without those places.
    pub fn moved(&self, before: &[u8], now: &[u8]) -> f32 {
        if before.len() != now.len() {
            return 1.0;
        }
        let pixels = before.as_chunks::<4>().0.iter().zip(now.as_chunks::<4>().0).enumerate();
        let count = pixels.filter(|(index, (a, b))| is_apart(a, b, CLEAR) && !self.has(*index)).count();
        count as f32 / (now.len() / 4).max(1) as f32
    }
}

/// How many shades a pixel of a fine picture has to differ, and how many of them make something that moves.
pub const FINE_SHADES: u8 = 20;
const TINY: usize = 3;

/// Notices tiny things that go somewhere. Someone who sways or blinks only comes back to where they've been.
#[derive(Default)]
struct Paths {
    been: Vec<bool>,
    /// How many new places were reached at each of the last looks.
    reached: VecDeque<usize>,
}

impl Paths {
    fn follow(&mut self, before: &[u8], now: &[u8]) {
        const LOOKS: usize = 3;
        if self.been.len() != now.len() / 4 || before.len() != now.len() {
            *self = Self { been: vec![false; now.len() / 4], ..Self::default() };
        }
        let mut count = 0;
        for ((a, b), been) in before.as_chunks::<4>().0.iter().zip(now.as_chunks::<4>().0).zip(&mut self.been) {
            if !*been && is_apart(a, b, FINE_SHADES) {
                *been = true;
                count += 1;
            }
        }
        if self.reached.len() == LOOKS {
            self.reached.pop_front();
        }
        self.reached.push_back(count);
    }

    fn lead_somewhere(&self) -> bool {
        self.reached.iter().sum::<usize>() >= TINY
    }
}

pub fn is_apart(a: &[u8; 4], b: &[u8; 4], shades: u8) -> bool {
    a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > shades)
}

/// Waits until the screen has stopped changing, though never for long. False if it's still changing, as with
/// a video or a progress bar. It doesn't wait for something small that never stops.
pub fn settle(mut look: impl FnMut() -> Vec<u8>, stopped: impl Fn() -> bool) -> bool {
    const LONGEST: Duration = Duration::from_millis(1500);
    /// So many looks apart, hardly anything has moved.
    const APART: usize = 6;
    let began = Instant::now();
    sleep(Duration::from_millis(60));
    let mut looks = VecDeque::from([look()]);
    while began.elapsed() < LONGEST && !stopped() {
        sleep(Duration::from_millis(80));
        let now = look();
        if !differs(looks.back().unwrap_or(&now), &now) {
            return true;
        }
        if looks.len() == APART {
            if looks.iter().all(|before| moved(before, &now) <= FEW) {
                return false;
            }
            looks.pop_front();
        }
        looks.push_back(now);
    }
    false
}

/// Waits until something has happened, or `longest` has passed. That's when the screen is different from `known` and
/// has come to rest, when what was moving has stopped even though something else never does, or when something new
/// stays there.
///
/// With `patience`, it also ends if nothing at all has changed for so long. True if that's why.
pub fn wait_for_news(
    known: &[u8],
    longest: Duration,
    patience: Option<Duration>,
    mut look: impl FnMut() -> Look,
    stopped: impl Fn() -> bool,
) -> bool {
    const REST: Duration = Duration::from_millis(450);
    /// Longer than a ball that turns, or a player who thinks for a moment.
    const CALM: Duration = Duration::from_millis(1200);
    /// For something new next to what never stops. A bar that slowly fills up is no news each time it grows.
    const STAYS: Duration = Duration::from_millis(2500);
    /// Where new things never stop coming, it's over after this long without anything large.
    const UNSURE: Duration = Duration::from_millis(8000);
    const NEW: usize = 8;
    /// Enough to tell a ball that ended up elsewhere from a loading sign.
    const LEAST_NEW: usize = 3;
    const NEW_SHADES: u8 = 20;
    /// Movement is measured over this many looks, or something slow would seem to stand still.
    const APART: usize = 3;
    let began = Instant::now();
    let first = look();
    let mut looks = VecDeque::from([first.clone()]);
    let Look { small: first, fine: fine_first } = first;
    let mut is_frozen = !differs(known, &first);
    let mut paths = Paths::default();
    let (mut resting, mut calm, mut quiet, mut grew) = (began, began, began, began);
    let (mut has_moved, mut little_moved, mut most_new) = (false, false, 0);
    let mut restless = Restless::default();
    while began.elapsed() < longest && !stopped() {
        sleep(Duration::from_millis(120));
        let Look { small: now, fine } = look();
        let Look { small: before, fine: fine_before } = &looks[0];
        is_frozen &= !differs(known, &now) && !stirs(&fine_first, &fine);
        if is_frozen && patience.is_some_and(|patience| began.elapsed() >= patience) {
            return true;
        }
        let is_far = moved(before, &now) > FEW;
        if is_far {
            // The whole view is another, so nothing has been anywhere in it yet.
            paths = Paths::default();
        } else {
            paths.follow(fine_before, &fine);
        }
        if looks.back().is_none_or(|before| differs(&before.small, &now)) {
            resting = Instant::now();
        } else if resting.elapsed() >= REST && differs(known, &now) && !paths.lead_somewhere() {
            return false;
        }
        restless.learn(before, &now);
        if is_far {
            (has_moved, calm) = (true, Instant::now());
        }
        if restless.moved(before, &now) > LITTLE {
            quiet = Instant::now();
            little_moved |= restless.of > KNOWN_AFTER;
        }
        if paths.lead_somewhere() {
            quiet = Instant::now();
        }
        // Until then, anything could have been a leaf. What went somewhere meanwhile isn't where it was.
        little_moved |= restless.of == KNOWN_AFTER && restless.moved(&first, &now) > LITTLE;
        // Where much always moves a little, it takes longer to be sure.
        let is_over = quiet.elapsed() >= CALM || calm.elapsed() >= UNSURE;
        let mut new = 0;
        if known.len() == now.len() && before.len() == now.len() {
            let pixels = known.as_chunks::<4>().0.iter().zip(before.as_chunks::<4>().0).zip(now.as_chunks::<4>().0);
            let stays =
                |((known, before), now): ((&_, &_), &_)| is_apart(known, now, NEW_SHADES) && !is_apart(before, now, CLEAR);
            new = pixels.enumerate().filter(|(index, pixel)| stays(*pixel) && !restless.has(*index)).count();
            if new > most_new {
                (most_new, grew) = (new, Instant::now());
            }
            if new >= NEW && grew.elapsed() >= STAYS && calm.elapsed() >= CALM && (is_over || !has_moved) {
                return false;
            }
        }
        if has_moved && calm.elapsed() >= CALM && is_over {
            return false;
        }
        if little_moved && new >= LEAST_NEW && quiet.elapsed() >= CALM {
            return false;
        }
        if looks.len() == APART {
            looks.pop_front();
        }
        looks.push_back(Look { small: now, fine });
    }
    false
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

/// Leaves out a part of it, and what's right around that, when the picture is compared with how bright it is `now`.
pub fn keep(picture: &Picture, part: Rect, now: &mut [u8]) {
    const AROUND: i32 = 14;
    let whole = Rect { left: 0, top: 0, right: picture.width, bottom: picture.height };
    let Rect { left, top, right, bottom } = part;
    let part = Rect { left: left - AROUND, top: top - AROUND, right: right + AROUND, bottom: bottom + AROUND }.overlap(whole);
    if part.is_empty() || now.len() != picture.light.len() {
        return;
    }
    for y in part.top..part.bottom {
        let row = (y * picture.width + part.left) as usize..(y * picture.width + part.right) as usize;
        if let Some(before) = picture.light.get(row.clone()) {
            now[row].copy_from_slice(before);
        }
    }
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
    use crate::film::Shot;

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
            let mut film = film(frames);
            let look = || Look { small: film(), ..Look::default() };
            wait_for_news(&[known; 8], Duration::from_millis(longest), None, look, || false);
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

    #[test]
    fn gives_up_on_a_screen_where_nothing_happens() {
        let time = |frames: &[u8], fine: &[u8]| {
            let (began, mut small, mut fine) = (Instant::now(), film(frames), film(fine));
            let look = || Look { small: small(), fine: fine() };
            let patience = Some(Duration::from_millis(600));
            let is_frozen = wait_for_news(&[0; 8], Duration::from_millis(1500), patience, look, || false);
            (is_frozen, began.elapsed().as_millis())
        };
        let (is_frozen, took) = time(&[0], &[0]);
        assert!(is_frozen && (600..1100).contains(&took), "{took} ms");
        // Something loads, blinks or moves, however small, so something may still come of it.
        assert!(!time(&[0, 0, 40, 0], &[0]).0);
        assert!(!time(&[0], &[0, 0, 90, 0]).0);
    }

    /// A dark screen of the usual small size where `box_size` pixels are bright from `at` on, and a leaf in the wind.
    fn scene(at: usize, box_size: usize, leaf: usize) -> Vec<u8> {
        let mut pixels = vec![30; (SMALL.0 * SMALL.1 * 4) as usize];
        pixels[at * 4..(at + box_size) * 4].fill(200);
        pixels[(2000 + leaf % 7) * 4..(2010 + leaf % 7) * 4].fill(90);
        pixels
    }

    /// How long a wait of eight seconds takes for what's drawn at each look.
    fn waits(mut draw: impl FnMut(usize) -> Vec<u8>) -> u128 {
        let (began, mut look) = (Instant::now(), 0);
        let known = draw(0);
        let look = || {
            look += 1;
            Look { small: draw(look), ..Look::default() }
        };
        wait_for_news(&known, Duration::from_secs(8), None, look, || false);
        began.elapsed().as_millis()
    }

    #[test]
    fn wakes_up_when_what_moved_has_stopped() {
        let (rolls, small_ball, loads, idles, comes_up, fills_up) = std::thread::scope(|scope| {
            // It rolls for two seconds, and the leaf never stops.
            let rolls = scope.spawn(|| waits(|look| scene(look.min(16) * 40, 60, look)));
            let small_ball = scope.spawn(|| waits(|look| scene(500 + look.min(16) * 20, 6, look)));
            // Something turns in one place, and what it's for doesn't come.
            let loads = scope.spawn(|| waits(|look| scene(700 + look % 4 * 9, 9, look)));
            let idles = scope.spawn(|| waits(|look| scene(0, 60, look)));
            let comes_up = scope.spawn(|| {
                waits(|look| {
                    let mut now = scene(0, 60, look);
                    if look > 8 {
                        now[1000 * 4..1015 * 4].fill(240);
                    }
                    now
                })
            });
            let fills_up = scope.spawn(|| waits(|look| scene(0, 60 + look / 6, look)));
            let time = |waited: std::thread::ScopedJoinHandle<'_, u128>| waited.join().unwrap();
            (time(rolls), time(small_ball), time(loads), time(idles), time(comes_up), time(fills_up))
        });
        assert!((2900..4600).contains(&rolls), "{rolls} ms");
        assert!((2900..4600).contains(&small_ball), "{small_ball} ms");
        assert!(loads >= 8000, "{loads} ms");
        assert!(idles >= 8000, "nothing happened: {idles} ms");
        assert!((2200..4000).contains(&comes_up), "{comes_up} ms");
        assert!(fills_up >= 8000, "{fills_up} ms");
    }

    /// As in a game of pool: the view goes up over the table, where the balls are tiny, and comes back down at the end.
    /// Someone at the side always sways. `rolls` is for how many looks the ball does.
    fn pool(look: usize, rolls: usize) -> Shot {
        const UP: usize = 8;
        let (width, height) = (384_usize, 216);
        let mut pixels = vec![60; width * height * 4];
        let mut fill = |left: usize, top: usize, size: usize, shade: u8| {
            for y in top..top + size {
                pixels[(y * width + left) * 4..(y * width + left + size) * 4].fill(shade);
            }
        };
        if look < UP || look > UP + rolls + 6 {
            let turned = look.min(UP) * 9 + if look < UP { 0 } else { 60 };
            fill(20 + turned, 20, 150, 200);
        } else {
            fill(100, 120, 60, 20);
            fill(40 + (look - UP).min(rolls) * 4, 60, 4, 250);
        }
        fill(330 + [0, 1, 2, 3, 2, 1][look % 6], 150, 14, 130);
        Shot { width: width as i32, height: height as i32, pixels }
    }

    #[test]
    fn tiny_balls_are_waited_for() {
        let began = Instant::now();
        let mut look = 0;
        let known = pool(0, 30).look().small;
        let draw = || {
            look += 1;
            pool(look, 30).look()
        };
        wait_for_news(&known, Duration::from_secs(20), None, draw, || false);
        // It rolls until look 38, and the view is back at 45.
        assert!(look > 45, "woken up at look {look}, after {:?}", began.elapsed());
        assert!(look < 70, "{look}");
    }

    #[test]
    fn something_small_that_never_stops_is_not_waited_for() {
        let mut look = 0;
        let began = Instant::now();
        let leaf = || {
            look += 1;
            scene(0, 60, look)
        };
        assert!(!settle(leaf, || false), "it still says that something moves");
        assert!(began.elapsed() < Duration::from_millis(1100), "{:?}", began.elapsed());
    }
}
