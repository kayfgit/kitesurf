//! The mouse's way to a click, and the soft streak that shows it. Without it, nobody could follow a mouse that
//! crosses the screen in no time.

use std::time::{Duration, Instant};

use crate::ink::{Color, Point};
use crate::screen::Rect;

/// How the streak looks, from the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub color: Color,
    /// How wide it is at the mouse, in pixels.
    pub size: f32,
    pub fade: Duration,
    /// Whether screenshots and recordings show it.
    pub recorded: bool,
}

/// The way from one place to another. The mouse and the streak each follow it by the clock, so they stay together.
#[derive(Clone, Copy, Debug)]
pub struct Path {
    pub from: Point,
    pub to: Point,
    pub began: Instant,
    pub takes: Duration,
}

impl Path {
    /// `longest` is for the whole width of a screen; short ways are quicker.
    pub fn new(from: (i32, i32), to: (i32, i32), longest: Duration) -> Self {
        let point = |(x, y): (i32, i32)| Point { x: x as f32, y: y as f32 };
        let (from, to) = (point(from), point(to));
        let far = (to.x - from.x).hypot(to.y - from.y);
        Self { from, to, began: Instant::now(), takes: longest.mul_f32((far / 1500.0).sqrt().clamp(0.0, 1.0)) }
    }

    /// How much of the way is done, from 0 to 1. Slow at both ends, like a hand.
    pub fn done(&self, now: Instant) -> f32 {
        if self.takes.is_zero() {
            return 1.0;
        }
        let time = (now.saturating_duration_since(self.began).as_secs_f32() / self.takes.as_secs_f32()).min(1.0);
        time * time * (3.0 - 2.0 * time)
    }

    pub fn at(&self, done: f32) -> (i32, i32) {
        let between = |from: f32, to: f32| (from + (to - from) * done).round() as i32;
        (between(self.from.x, self.to.x), between(self.from.y, self.to.y))
    }
}

/// How far the glow and its dark edge reach, for half the width of the streak.
const GLOW: f32 = 1.5;
const EDGE: f32 = 2.4;

/// The part of the screen a streak needs.
pub fn reach(path: &Path, size: f32) -> Rect {
    let around = size / 2.0 * EDGE + 1.0;
    let low = |a: f32, b: f32| (a.min(b) - around).floor() as i32;
    let high = |a: f32, b: f32| (a.max(b) + around).ceil() as i32;
    let (from, to) = (path.from, path.to);
    Rect { left: low(from.x, to.x), top: low(from.y, to.y), right: high(from.x, to.x), bottom: high(from.y, to.y) }
}

/// Paints the streak between two parts of the way into `pixels`, which hold `part` of the screen as blue, green,
/// red and how solid. Each pixel is painted once, when the mouse passes it, so a long way costs no more per frame
/// than a short one.
pub fn paint(path: &Path, style: &Style, (before, now): (f32, f32), part: Rect, pixels: &mut [u8]) {
    let (width, height) = (part.width(), part.height());
    let (across, down) = (path.to.x - path.from.x, path.to.y - path.from.y);
    let length = (across * across + down * down).max(1.0);
    let around = style.size / 2.0 * EDGE + 1.0;
    let range = |from: f32, way: f32, start: i32, size: i32| {
        let (a, b) = (from + way * before, from + way * now);
        let clip = |at: f32| (at as i32 - start).clamp(0, size);
        clip((a.min(b) - around).floor())..clip((a.max(b) + around).ceil())
    };
    let columns = range(path.from.x, across, part.left, width);
    for y in range(path.from.y, down, part.top, height) {
        for x in columns.clone() {
            let (dx, dy) = ((part.left + x) as f32 + 0.5 - path.from.x, (part.top + y) as f32 + 0.5 - path.from.y);
            let along = (dx * across + dy * down) / length;
            // The first piece has the start's round end, and the last one the other.
            if (along <= before && before > 0.0) || (along > now && now < 1.0) {
                continue;
            }
            let along = along.clamp(0.0, 1.0);
            let away = (dx - across * along).hypot(dy - down * along);
            // Thin and faint where it began, wide and bright at the mouse.
            let half = style.size / 2.0 * (0.25 + 0.75 * along);
            let strength = 0.12 + 0.83 * along * along.sqrt();
            let soft = |radius: f32| {
                let inside = (1.0 - (away / radius).powi(2)).max(0.0);
                inside * inside * strength
            };
            let (glow, edge) = (soft(half * GLOW), soft(half * EDGE) * 0.55);
            let solid = glow + edge * (1.0 - glow);
            if solid < 1.0 / 255.0 {
                continue;
            }
            let at = ((y * width + x) * 4) as usize;
            let byte = |part: f32| (part * 255.0).round() as u8;
            let [red, green, blue, _] = style.color.map(|part| byte(part * glow));
            pixels[at..at + 4].copy_from_slice(&[blue, green, red, byte(solid)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Style = Style { color: [1.0; 4], size: 16.0, fade: Duration::ZERO, recorded: false };

    fn way(to: (i32, i32)) -> Path {
        Path::new((100, 100), to, Duration::from_millis(200))
    }

    #[test]
    fn it_starts_and_ends_where_it_should() {
        let path = way((1600, 900));
        assert_eq!(path.at(path.done(path.began)), (100, 100));
        assert_eq!(path.at(path.done(path.began + Duration::from_secs(1))), (1600, 900));
        assert_eq!(path.takes, Duration::from_millis(200));
        assert!(way((250, 100)).takes < Duration::from_millis(100), "a short way is quicker");
        let at_once = Path::new((0, 0), (900, 0), Duration::ZERO);
        assert_eq!(at_once.at(at_once.done(at_once.began)), (900, 0));
    }

    fn painted(path: &Path, pieces: u32) -> (Rect, Vec<u8>) {
        let part = reach(path, WHITE.size);
        let mut pixels = vec![0; (part.width() * part.height() * 4) as usize];
        for piece in 0..pieces {
            let done = |piece: u32| piece as f32 / pieces as f32;
            paint(path, &WHITE, (done(piece), done(piece + 1)), part, &mut pixels);
        }
        (part, pixels)
    }

    fn solid((part, pixels): &(Rect, Vec<u8>), x: i32, y: i32) -> u8 {
        pixels[(((y - part.top) * part.width() + x - part.left) * 4 + 3) as usize]
    }

    #[test]
    fn it_gets_brighter_towards_the_mouse() {
        let streak = painted(&way((500, 100)), 1);
        let [start, middle, end] = [101, 300, 499].map(|x| solid(&streak, x, 100));
        assert!(0 < start && start < middle && middle < end, "{start} {middle} {end}");
        assert!(end > 230, "{end}");
        assert_eq!(solid(&streak, 499, 120), 0, "nothing away from it");
        // Windows wants no color brighter than how solid it is.
        assert!(streak.1.as_chunks::<4>().0.iter().all(|pixel| pixel[..3].iter().all(|part| *part <= pixel[3])));
    }

    /// Or there would be gaps or seams between the frames.
    #[test]
    fn pieces_look_like_the_whole() {
        for to in [(500, 100), (430, 390), (100, 20), (20, 260), (100, 100)] {
            assert!(painted(&way(to), 1) == painted(&way(to), 13), "{to:?}");
        }
    }

    #[test]
    fn a_window_smaller_than_the_streak_is_fine() {
        let part = Rect { left: 200, top: 95, right: 260, bottom: 105 };
        let mut pixels = vec![0; (part.width() * part.height() * 4) as usize];
        paint(&way((500, 100)), &WHITE, (0.0, 1.0), part, &mut pixels);
        assert!(solid(&(part, pixels), 230, 100) > 0);
    }
}
