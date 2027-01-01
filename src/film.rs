//! Remembers the last seconds of the screen in small pictures, so that Claude can be shown what happened while it
//! wasn't looking.

use std::time::{Duration, Instant};

use crate::screen::{Picture, Rect};
use crate::watch::{FEW, FINE, Look, Restless, SMALL, moved};

/// The size of its pictures. Three of them next to each other are as wide as a normal one.
pub const WIDEST: i32 = 424;
pub const TALLEST: i32 = 240;
const COLUMNS: usize = 3;
/// Between the pictures, in pixels.
const LINE: i32 = 4;

/// How far apart they are at least.
const GAP: Duration = Duration::from_millis(180);
const MOST_FRAMES: usize = 20;
/// The part of a fine picture that has to move for a picture of the film: about five pixels.
const TINY: f32 = 0.000_22;
/// How long after each other two looks are compared to see whether something moves.
const COMPARED: Duration = Duration::from_millis(300);
/// What's over sooner is only a menu or a page coming up, and no reason for a film.
const SHORTEST: Duration = Duration::from_millis(1000);
/// Without a look for this long, nobody knows whether anything moves.
const BLIND: Duration = Duration::from_millis(900);

/// One look at the screen, as blue, green, red and an unused byte.
#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

impl Shot {
    /// Shrunk to the sizes at which looks are compared.
    pub fn look(&self) -> Look {
        let fine = self.shrunk(FINE);
        let whole = Shot { width: FINE.0, height: FINE.1, pixels: fine };
        Look { small: whole.shrunk(SMALL), fine: whole.pixels }
    }

    fn shrunk(&self, size: (i32, i32)) -> Vec<u8> {
        let (width, height) = (self.width.max(0) as usize, self.height.max(0) as usize);
        let pixels = self.pixels.as_chunks::<4>().0;
        if width == 0 || height == 0 || pixels.len() != width * height {
            return Vec::new();
        }
        let (across, down) = (size.0 as usize, size.1 as usize);
        let part = |index: usize, of: usize, size: usize| {
            let start = index * size / of;
            start..((index + 1) * size / of).max(start + 1)
        };
        let columns = (0..across).map(|x| part(x, across, width)).collect::<Vec<_>>();
        let mut out = Vec::with_capacity(across * down * 4);
        for y in 0..down {
            let rows = part(y, down, height).map(|row| &pixels[row * width..][..width]).collect::<Vec<_>>();
            for column in &columns {
                let (mut blue, mut green, mut red) = (0, 0, 0);
                for row in &rows {
                    for pixel in &row[column.clone()] {
                        blue += u32::from(pixel[0]);
                        green += u32::from(pixel[1]);
                        red += u32::from(pixel[2]);
                    }
                }
                let count = (rows.len() * column.len()) as u32;
                out.extend([(blue / count) as u8, (green / count) as u8, (red / count) as u8, 0]);
            }
        }
        out
    }
}

struct Frame {
    at: Instant,
    shot: Shot,
    fine: Vec<u8>,
}

/// Several moments in one picture.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub shot: Shot,
    /// How long ago each of them was, in tenths of a second, oldest first.
    pub ago: Vec<u32>,
}

/// What Claude is shown of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Missed {
    pub picture: Picture,
    pub ago: Vec<u32>,
}

#[derive(Default)]
pub struct Film {
    /// The part of the screen it shows.
    area: Rect,
    frames: Vec<Frame>,
    looked: Option<Instant>,
    /// What later looks are compared with, and since when nothing much has moved.
    compared: Option<(Instant, Vec<u8>)>,
    still_since: Option<Instant>,
}

impl Film {
    pub fn add(&mut self, area: Rect, shot: Shot, look: Look, at: Instant) {
        if area != self.area {
            *self = Self { area, ..Self::default() };
        }
        self.looked = Some(at);
        match &self.compared {
            Some((then, _)) if at.duration_since(*then) < COMPARED => {}
            before => {
                if before.as_ref().is_none_or(|(_, before)| moved(before, &look.small) > FEW) {
                    self.still_since = Some(at);
                }
                self.compared = Some((at, look.small));
            }
        }
        if self.frames.last().is_some_and(|last| at.duration_since(last.at) < GAP) {
            return;
        }
        if self.frames.len() == MOST_FRAMES {
            // Gives up the one that says least: nothing changes around it, or others are close.
            let says = |around: &[Frame]| {
                let apart = around[2].at.duration_since(around[0].at).as_secs_f32();
                let something = Restless::default().moved(&around[0].fine, &around[2].fine) > TINY;
                if something { apart } else { apart * 0.01 }
            };
            let least = self.frames.windows(3).map(says).enumerate().min_by(|(_, a), (_, b)| a.total_cmp(b));
            self.frames.remove(least.map_or(0, |(index, _)| index + 1));
        }
        self.frames.push(Frame { at, shot, fine: look.fine });
    }

    /// When the screen was last looked at.
    pub fn looked(&self) -> Option<Instant> {
        self.looked
    }

    /// For how long nothing much has moved. None if nobody has been looking.
    pub fn still_for(&self, now: Instant) -> Option<Duration> {
        self.looked.filter(|looked| now.duration_since(*looked) < BLIND)?;
        self.still_since.map(|since| now.duration_since(since))
    }

    /// At most this many moments that show what has happened since the last time, or None if that wasn't much.
    /// They're spread over the time in which something moved.
    pub fn take(&mut self, most: usize, now: Instant) -> Option<Sheet> {
        let frames = std::mem::take(&mut self.frames);
        let mut restless = Restless::default();
        frames.windows(2).for_each(|pair| restless.learn(&pair[0].fine, &pair[1].fine));
        // For how long something moved. How much doesn't matter: a small ball says more than a view that turns.
        let took = |pair: &[Frame]| {
            let something = restless.moved(&pair[0].fine, &pair[1].fine) > TINY;
            if something { pair[1].at.duration_since(pair[0].at).as_secs_f32() } else { 0.0 }
        };
        let steps = frames.windows(2).map(took).collect::<Vec<_>>();
        let (first, last) = (steps.iter().position(|share| *share > 0.0)?, steps.iter().rposition(|share| *share > 0.0)?);
        if most == 0 || frames[last + 1].at.duration_since(frames[first].at) < SHORTEST {
            return None;
        }
        let all = steps.iter().sum::<f32>();
        let mut chosen = Vec::<usize>::new();
        for part in 0..most {
            let (wanted, mut so_far) = (all * (part as f32 + 0.5) / most as f32, 0.0);
            let reached = steps.iter().position(|share| {
                so_far += share;
                so_far >= wanted
            });
            // Never the same one twice, and always room for the ones after it.
            let next = chosen.last().map_or(first + 1, |before| before + 1);
            let latest = (last + 2 + part).saturating_sub(most).max(next);
            if next > last + 1 {
                break;
            }
            chosen.push((reached.unwrap_or(last) + 1).clamp(next, latest));
        }
        let chosen = chosen.into_iter().map(|index| &frames[index]).collect::<Vec<_>>();
        let ago = chosen.iter().map(|frame| (now.duration_since(frame.at).as_millis() / 100) as u32).collect();
        Some(Sheet { shot: side_by_side(&chosen.iter().map(|frame| &frame.shot).collect::<Vec<_>>()), ago })
    }
}

/// From left to right, and then the next row.
fn side_by_side(shots: &[&Shot]) -> Shot {
    let (width, height) = (shots[0].width, shots[0].height);
    let columns = shots.len().min(COLUMNS) as i32;
    let rows = shots.len().div_ceil(COLUMNS) as i32;
    let (whole_width, whole_height) = (columns * (width + LINE) - LINE, rows * (height + LINE) - LINE);
    let mut pixels = vec![255; (whole_width * whole_height * 4) as usize];
    for (index, shot) in shots.iter().enumerate() {
        let (left, top) = ((index % COLUMNS) as i32 * (width + LINE), (index / COLUMNS) as i32 * (height + LINE));
        for (y, row) in shot.pixels.chunks((width * 4) as usize).enumerate() {
            let start = (((top + y as i32) * whole_width + left) * 4) as usize;
            pixels[start..start + row.len()].copy_from_slice(row);
        }
    }
    Shot { width: whole_width, height: whole_height, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { left: 0, top: 0, right: 1280, bottom: 720 };

    /// A dark screen with a bright box that starts at `x`.
    fn shot(x: i32) -> Shot {
        let pixel = |index: i32| if (x..x + 40).contains(&(index % 128)) { [255; 4] } else { [20; 4] };
        Shot { width: 128, height: 72, pixels: (0..128 * 72).flat_map(pixel).collect() }
    }

    /// Looks every 200 ms, at a box that's there by then.
    fn film(places: impl IntoIterator<Item = i32>, began: Instant) -> (Film, Instant) {
        let (mut film, mut at) = (Film::default(), began);
        for x in places {
            at += Duration::from_millis(200);
            film.add(AREA, shot(x), shot(x).look(), at);
        }
        (film, at)
    }

    #[test]
    fn a_small_look_is_the_average() {
        let small = shot(64).look().small;
        assert_eq!(small.len(), (SMALL.0 * SMALL.1 * 4) as usize);
        assert_eq!((&small[..3], &small[32 * 4..32 * 4 + 3]), (&[20; 3][..], &[255; 3][..]));
        // Never larger than what it's made from, nor broken by something odd.
        let tiny = Shot { width: 2, height: 1, pixels: vec![10, 10, 10, 0, 90, 90, 90, 0] };
        assert_eq!(tiny.look().small.len(), small.len());
        assert!(Shot::default().look().small.is_empty());
    }

    #[test]
    fn shows_what_moved_and_when() {
        let began = Instant::now();
        let places = [0; 10].into_iter().chain((0..15).map(|step| step * 6)).chain([84; 20]);
        let (mut film, now) = film(places, began);
        let sheet = film.take(6, now).expect("something happened");
        assert_eq!(sheet.ago.len(), 6);
        assert!(sheet.ago.is_sorted_by(|a, b| a > b), "{:?}", sheet.ago);
        // Nothing from before it began, nor long after it had ended.
        assert!(sheet.ago[0] <= 70 && *sheet.ago.last().unwrap() >= 34, "{:?}", sheet.ago);
        assert_eq!((sheet.shot.width, sheet.shot.height), (3 * 128 + 8, 2 * 72 + 4));
        assert_eq!(sheet.shot.pixels.len(), (sheet.shot.width * sheet.shot.height * 4) as usize);
        assert!(film.take(6, now).is_none(), "the same isn't shown twice");
    }

    #[test]
    fn nothing_much_is_no_film() {
        let began = Instant::now();
        assert!(film([0; 30], began).0.take(6, began).is_none());
        // Something came up at once.
        let (mut quick, now) = film([0, 0, 0, 80, 80, 80, 80, 80, 80], began);
        assert!(quick.take(6, now).is_none());
        let (mut off, now) = film((0..15).map(|step| step * 6), began);
        assert!(off.take(0, now).is_none());
    }

    #[test]
    fn a_small_ball_is_enough_but_a_leaf_is_not() {
        /// A box of 5x5 pixels on a screen of 128x72, and a leaf.
        fn table(ball: i32, leaf: i32) -> Shot {
            let is_in = |x: i32, y: i32, left: i32, top: i32| (left..left + 5).contains(&x) && (top..top + 5).contains(&y);
            let pixel = |index: i32| {
                let (x, y) = (index % 128, index / 128);
                if is_in(x, y, ball, 30) || is_in(x, y, 100 + leaf % 2 * 6, 5) { [240; 4] } else { [20; 4] }
            };
            Shot { width: 128, height: 72, pixels: (0..128 * 72).flat_map(pixel).collect() }
        }
        let film = |ball: fn(i32) -> i32| {
            let (mut film, began) = (Film::default(), Instant::now());
            let at = |look: i32| began + Duration::from_millis(look as u64 * 200);
            for look in 0..25 {
                let shot = table(ball(look), look);
                let look_ = shot.look();
                film.add(AREA, shot, look_, at(look));
            }
            film.take(6, at(25))
        };
        assert_eq!(film(|look| (look * 6).min(90)).expect("the ball rolled").ago.len(), 6);
        assert!(film(|_| 20).is_none(), "only the leaf moved");
    }

    #[test]
    fn a_long_time_stays_small() {
        let (mut film, now) = film((0..70).map(|step| step % 80), Instant::now());
        assert!(film.frames.len() <= MOST_FRAMES);
        let sheet = film.take(6, now).unwrap();
        assert!(sheet.ago[0] > 90, "it still knows the beginning: {:?}", sheet.ago);
    }

    #[test]
    fn knows_since_when_it_is_still() {
        let (film, now) = film((0..10).map(|step| step * 6).chain([54; 10]), Instant::now());
        let still = film.still_for(now).unwrap().as_millis();
        assert!((1400..2400).contains(&still), "{still}");
        assert_eq!(film.still_for(now + Duration::from_secs(2)), None, "nobody looked");
        assert_eq!(Film::default().still_for(now), None);
    }

    #[test]
    fn another_window_starts_a_new_film() {
        let (mut film, now) = film((0..15).map(|step| step * 6), Instant::now());
        film.add(Rect { right: 600, ..AREA }, shot(0), shot(0).look(), now);
        assert!(film.take(6, now).is_none());
    }
}
