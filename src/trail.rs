//! The way to a click, and what shows it: Kitesurf's cursor pulls itself together into a small ball, which flies
//! there with a short tail and becomes a cursor again. The user's own mouse gets the same ball and tail behind it.

use std::time::{Duration, Instant};

use crate::ink::{Color, Point, is_dark};
use crate::screen::Rect;

/// How it looks, from the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    /// Of the cursor, the ball and the tail. They have an edge that stands out from it.
    pub color: Color,
    /// How wide the ball is, in pixels.
    pub ball: f32,
    /// How long the tail gets, in pixels.
    pub tail: f32,
    /// Whether it becomes a ball at all on its way.
    pub flies: bool,
    /// Whether screenshots and recordings show it.
    pub recorded: bool,
}

/// The way from one place to another. The mouse and the ball each follow it by the clock, so they stay together.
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
        let takes = longest.mul_f32((far(from, to) / 1500.0).sqrt().clamp(0.0, 1.0));
        Self { from, to, began: Instant::now(), takes }
    }

    /// How much of the way is done, from 0 to 1. Slow at both ends, like a hand.
    pub fn done(&self, now: Instant) -> f32 {
        if self.takes.is_zero() {
            return 1.0;
        }
        let time = (now.saturating_duration_since(self.began).as_secs_f32() / self.takes.as_secs_f32()).min(1.0);
        smooth(time)
    }

    pub fn at(&self, done: f32) -> (i32, i32) {
        let Point { x, y } = between(self.from, self.to, done);
        (x.round() as i32, y.round() as i32)
    }
}

fn smooth(part: f32) -> f32 {
    part * part * (3.0 - 2.0 * part)
}

fn far(from: Point, to: Point) -> f32 {
    (to.x - from.x).hypot(to.y - from.y)
}

fn between(from: Point, to: Point, part: f32) -> Point {
    Point { x: from.x + (to.x - from.x) * part, y: from.y + (to.y - from.y) * part }
}

/// How long the end of the tail is behind the ball, so that it's longer the faster the ball is.
const BEHIND: Duration = Duration::from_millis(70);
/// How long it takes to become a ball, and to become a cursor again.
const TO_BALL: f32 = 0.06;
const TO_CURSOR: f32 = 0.16;
/// A cursor that only goes a little further stays one.
const NEAR: f32 = 40.0;

/// What's seen of a cursor on its way.
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    pub path: Path,
    pub style: Style,
    /// Kitesurf's own cursor, which stays. Otherwise the user's mouse is there already.
    pub own: bool,
    /// How large things are shown there. 1 is normal.
    pub large: f32,
    /// How much of a ball it is, from 0 to 1.
    round: f32,
    seen: Instant,
}

/// One moment of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub at: Point,
    /// Where the tail ends.
    pub end: Point,
    pub round: f32,
}

impl Flight {
    /// `before` is the one it goes on from.
    pub fn new(path: Path, style: Style, own: bool, large: f32, before: Option<&Self>) -> Self {
        let round = before.filter(|before| before.own == own).map_or(0.0, |before| before.round);
        Self { path, style, own, large, round, seen: path.began }
    }

    /// Goes on to this moment. The second is whether nothing moves anymore.
    pub fn look(&mut self, now: Instant) -> (Look, bool) {
        let passed = now.saturating_duration_since(self.seen).as_secs_f32();
        self.seen = now;
        let done = self.path.done(now);
        let flies = self.style.flies && done < 1.0 && far(self.path.from, self.path.to) >= NEAR * self.large;
        let step = if flies { passed / TO_BALL } else { -passed / TO_CURSOR };
        self.round = (self.round + step).clamp(0.0, 1.0);

        let at = between(self.path.from, self.path.to, done);
        let past = now.checked_sub(BEHIND).map_or(0.0, |then| self.path.done(then));
        let end = between(self.path.from, self.path.to, past);
        let length = if self.style.flies { self.style.tail * self.large } else { 0.0 };
        let end = between(at, end, (length / far(at, end).max(0.01)).min(1.0));
        let over = done >= 1.0 && self.round <= 0.0 && past >= 1.0;
        (Look { at, end, round: smooth(self.round) }, over)
    }

    /// A square with this many pixels on each side has room for all of it, whichever way it goes.
    pub fn room(&self) -> i32 {
        let around = (self.style.ball / 2.0).max(ARROW_REACH) + 4.0;
        ((self.style.tail + around * 2.0) * self.large).ceil() as i32
    }

    /// Where on the screen that square is.
    pub fn part(&self, look: &Look) -> Rect {
        let (middle, side) = (between(look.at, look.end, 0.5), self.room());
        let (left, top) = (middle.x.round() as i32 - side / 2, middle.y.round() as i32 - side / 2);
        Rect { left, top, right: left + side, bottom: top + side }
    }

    /// Paints it into `pixels`, which hold `part` of the screen as blue, green, red and how solid.
    pub fn paint(&self, look: &Look, part: Rect, pixels: &mut [u8]) {
        pixels.fill(0);
        let edge = if is_dark(self.style.color) { 0.96 } else { 0.0 };
        let byte = |part: f32| (part * 255.0).round() as u8;
        let reach = (ARROW_REACH.max(self.style.ball / 2.0) + 4.0) * self.large;
        let range = |a: f32, b: f32, start: i32, size: i32| {
            let clip = |at: f32| (at as i32 - start).clamp(0, size);
            clip((a.min(b) - reach).floor())..clip((a.max(b) + reach).ceil())
        };
        let columns = range(look.at.x, look.end.x, part.left, part.width());
        for y in range(look.at.y, look.end.y, part.top, part.height()) {
            for x in columns.clone() {
                let here = Point { x: (part.left + x) as f32 + 0.5, y: (part.top + y) as f32 + 0.5 };
                let (inside, rim, shade) = self.layers(look, here);
                let rim = rim * (1.0 - inside);
                let solid = inside + rim + shade * (1.0 - inside - rim);
                if solid < 1.0 / 255.0 {
                    continue;
                }
                let [red, green, blue, _] = self.style.color.map(|part| byte(part * inside + edge * rim));
                let at = ((y * part.width() + x) * 4) as usize;
                pixels[at..at + 4].copy_from_slice(&[blue, green, red, byte(solid).max(red).max(green).max(blue)]);
            }
        }
    }

    /// How much of the color, of its edge, and of the faint shade around that a point has.
    fn layers(&self, look: &Look, here: Point) -> (f32, f32, f32) {
        // How far outside of a shape's outline something is: below 0 is inside.
        let layers = |outside: f32| {
            let covers = |to: f32| (to * self.large + 0.5 - outside).clamp(0.0, 1.0);
            (covers(-0.8), covers(0.9), (1.0 - (outside / self.large - 0.9) / 2.2).clamp(0.0, 1.0) * 0.25)
        };
        let from_tip = Point { x: here.x - look.at.x, y: here.y - look.at.y };
        let ball = (self.style.ball / 2.0 - 0.9).max(0.5) * self.large;
        let mut layers_here = if self.own {
            layers(self.outside_cursor(from_tip, ball, look.round))
        } else {
            let (inside, rim, shade) = layers(from_tip.x.hypot(from_tip.y) - ball * look.round);
            let strength = (look.round * 3.0).min(1.0);
            (inside * strength, rim * strength, shade * strength)
        };

        let (across, down) = (look.end.x - look.at.x, look.end.y - look.at.y);
        let length = across * across + down * down;
        if length > 1.0 && look.round > 0.0 {
            let along = ((from_tip.x * across + from_tip.y * down) / length).clamp(0.0, 1.0);
            let away = (from_tip.x - across * along).hypot(from_tip.y - down * along);
            // Thinner and fainter towards its end.
            let (inside, rim, shade) = layers(away - ball * look.round * (1.0 - along));
            let strength = (1.0 - along * along) * look.round;
            layers_here.0 = layers_here.0.max(inside * strength);
            layers_here.1 = layers_here.1.max(rim * strength * 0.8);
            layers_here.2 = layers_here.2.max(shade * strength);
        }
        layers_here
    }

    /// The arrow grows out of the ball, which hides in its middle once it's there.
    fn outside_cursor(&self, from_tip: Point, ball: f32, round: f32) -> f32 {
        let size = (1.0 - round) * self.large;
        let (x, y) = (from_tip.x - ARROW_MIDDLE.0 * size, from_tip.y - ARROW_MIDDLE.1 * size);
        let circle = x.hypot(y) - (ARROW_ROOM * self.large * (1.0 - round) + ball * round);
        if size < 0.02 {
            return circle;
        }
        let arrow = outside_arrow(Point { x: from_tip.x / size, y: from_tip.y / size }) * size;
        // They melt into each other in between.
        let melt = (16.0 * round * (1.0 - round) * self.large).max(0.01);
        let near = (melt - (arrow - circle).abs()).max(0.0) / melt;
        arrow.min(circle) - near * near * melt / 4.0
    }
}

/// An arrow like everyone's, from its tip.
const ARROW: [(f32, f32); 7] = [(0.0, 0.0), (0.0, 23.0), (5.6, 17.8), (9.6, 26.6), (13.8, 24.7), (9.9, 16.2), (17.6, 16.2)];
/// The largest circle that fits into it: its middle, and how far it reaches.
const ARROW_MIDDLE: (f32, f32) = (5.6, 12.4);
const ARROW_ROOM: f32 = 4.8;
/// How far that goes from its tip.
const ARROW_REACH: f32 = 28.5;

/// How far a point is from the arrow's outline: below 0 inside of it.
fn outside_arrow(here: Point) -> f32 {
    let (mut nearest, mut is_inside) = (f32::MAX, false);
    for (at, (x, y)) in ARROW.into_iter().enumerate() {
        let (next_x, next_y) = ARROW[(at + 1) % ARROW.len()];
        let (across, down, dx, dy) = (next_x - x, next_y - y, here.x - x, here.y - y);
        let along = ((dx * across + dy * down) / (across * across + down * down)).clamp(0.0, 1.0);
        nearest = nearest.min((dx - across * along).hypot(dy - down * along));
        if (y > here.y) != (next_y > here.y) && here.x < across * (here.y - y) / down + x {
            is_inside = !is_inside;
        }
    }
    if is_inside { -nearest } else { nearest }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Style = Style { color: [0.0, 0.0, 0.0, 1.0], ball: 14.0, tail: 100.0, flies: true, recorded: false };
    const SLOW: Duration = Duration::from_millis(400);

    fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    fn flight(to: (i32, i32), own: bool) -> Flight {
        Flight::new(Path::new((100, 100), to, SLOW), BLACK, own, 1.0, None)
    }

    /// What it looks like after some time, seen 60 times a second.
    fn after(flight: &mut Flight, time: u64) -> (Look, bool) {
        let began = flight.path.began;
        (0..time).step_by(16).chain([time]).map(|now| flight.look(began + ms(now))).last().unwrap()
    }

    /// Blue, green, red and how solid a point on the screen is.
    fn painted(flight: &Flight, look: &Look) -> impl Fn(f32, f32) -> [u8; 4] + use<> {
        let part = flight.part(look);
        let mut pixels = vec![9; (part.width() * part.height() * 4) as usize];
        flight.paint(look, part, &mut pixels);
        // Windows wants no color brighter than how solid it is.
        assert!(pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[..3].iter().all(|part| *part <= pixel[3])));
        let on_edge = |at: usize| {
            let (x, y) = (at as i32 % part.width(), at as i32 / part.width());
            x == 0 || y == 0 || x == part.width() - 1 || y == part.height() - 1
        };
        assert!(pixels.as_chunks::<4>().0.iter().enumerate().all(|(at, pixel)| !on_edge(at) || pixel[3] == 0), "cut off");
        move |x, y| {
            let (x, y) = (x.floor() as i32, y.floor() as i32);
            if x < part.left || y < part.top || x >= part.right || y >= part.bottom {
                return [0; 4];
            }
            let at = (((y - part.top) * part.width() + x - part.left) * 4) as usize;
            pixels[at..at + 4].try_into().unwrap()
        }
    }

    #[test]
    fn it_starts_and_ends_where_it_should() {
        let path = Path::new((100, 100), (1600, 900), ms(200));
        assert_eq!(path.at(path.done(path.began)), (100, 100));
        assert_eq!(path.at(path.done(path.began + Duration::from_secs(1))), (1600, 900));
        assert_eq!(path.takes, ms(200));
        assert!(Path::new((100, 100), (250, 100), ms(200)).takes < ms(100), "a short way is quicker");
        let at_once = Path::new((0, 0), (900, 0), Duration::ZERO);
        assert_eq!(at_once.at(at_once.done(at_once.began)), (900, 0));
    }

    #[test]
    fn it_flies_as_a_ball_and_becomes_a_cursor_again() {
        let mut flight = flight((1600, 100), true);
        let (start, _) = after(&mut flight, 0);
        assert_eq!((start.round, start.at, start.end), (0.0, start.end, start.at), "a cursor without a tail");
        let (middle, over) = after(&mut flight, 200);
        assert!(!over && middle.round == 1.0);
        let tail = middle.at.x - middle.end.x;
        assert!((tail - 100.0).abs() < 0.1, "as long as it may be: {tail}");
        let (there, over) = after(&mut flight, 400);
        assert!(!over && there.round > 0.9 && there.at.x == 1600.0, "it lands as a ball");
        let (end, over) = after(&mut flight, 600);
        assert!(over && end.round == 0.0 && end.end == end.at, "{end:?}");
    }

    #[test]
    fn a_short_way_or_without_the_trail_it_stays_a_cursor() {
        let mut short = flight((120, 110), true);
        assert_eq!(after(&mut short, 30).0.round, 0.0);
        let mut plain = flight((1600, 100), true);
        plain.style.flies = false;
        let (look, _) = after(&mut plain, 200);
        assert_eq!((look.round, look.end), (0.0, look.at));
        assert!(look.at.x > 700.0, "but it moves");
    }

    /// Or it would jump back into a cursor between two clicks.
    #[test]
    fn the_next_way_goes_on_from_the_last() {
        let mut first = flight((900, 100), true);
        let (look, _) = after(&mut first, 200);
        assert_eq!(look.round, 1.0);
        let next = |own| Flight::new(Path::new((900, 100), (100, 700), SLOW), BLACK, own, 1.0, Some(&first)).round;
        assert_eq!((next(true), next(false)), (1.0, 0.0), "the user's mouse has nothing to do with it");
    }

    #[test]
    fn looks_like_a_cursor_a_ball_and_a_tail() {
        let mut flight = flight((1600, 100), true);
        let (start, _) = after(&mut flight, 0);
        let look = painted(&flight, &start);
        assert_eq!(look(104.0, 113.0), [0, 0, 0, 255], "black inside");
        assert!(look(99.0, 112.0)[0] > 200, "with a white edge");
        assert_eq!(look(130.0, 100.0), [0; 4], "nothing around it");

        let (middle, _) = after(&mut flight, 200);
        let (look, at) = (painted(&flight, &middle), middle.at);
        assert_eq!(look(at.x, at.y), [0, 0, 0, 255], "the ball");
        assert!(look(at.x + 6.0, at.y)[0] > 150, "its edge");
        assert_eq!(look(at.x + 4.0, at.y + 13.0), [0; 4], "the arrow is gone");
        let [near, half, end] = [15.0, 50.0, 90.0].map(|back| look(at.x - back, at.y)[3]);
        assert!(near > half && half > end && end > 0, "{near} {half} {end}");
        assert_eq!(look(at.x - 110.0, at.y), [0; 4], "it's short");
    }

    #[test]
    fn behind_the_users_mouse_there_is_only_a_ball() {
        let mut flight = flight((900, 700), false);
        let (start, _) = after(&mut flight, 0);
        assert_eq!(painted(&flight, &start)(104.0, 113.0), [0; 4], "nothing yet");
        let (middle, _) = after(&mut flight, 200);
        assert_eq!(painted(&flight, &middle)(middle.at.x, middle.at.y), [0, 0, 0, 255]);
        let (end, over) = after(&mut flight, 700);
        assert!(over);
        assert_eq!(painted(&flight, &end)(end.at.x, end.at.y), [0; 4], "and nothing in the end");
    }

    /// Every way, size and moment, with an edge that stands out.
    #[test]
    fn it_always_fits() {
        for (to, large, color) in
            [((100, 900), 1.0, 0.0), ((900, 900), 2.0, 1.0), ((-700, 300), 1.5, 0.0), ((90, -900), 1.0, 1.0)]
        {
            let style = Style { color: [color, color, color, 1.0], ball: 40.0, ..BLACK };
            let mut flight = Flight::new(Path::new((100, 100), to, SLOW), style, true, large, None);
            for time in (0..700).step_by(16) {
                let (look, _) = flight.look(flight.path.began + ms(time));
                _ = painted(&flight, &look);
                if look.round == 1.0 {
                    // Where the tail isn't.
                    let side = if to.0 < 0 { -19.5 } else { 19.5 };
                    let edge = painted(&flight, &look)(look.at.x + side * large, look.at.y);
                    assert_eq!(edge[0] > 128, color == 0.0, "{edge:?}");
                }
            }
        }
    }

    /// For looking at it: `KITESURF_PICTURES` says where it goes.
    #[test]
    fn every_moment_as_a_picture() {
        let Some(folder) = std::env::var_os("KITESURF_PICTURES") else { return };
        for (name, own) in [("own", true), ("mouse", false)] {
            let mut flight = Flight::new(Path::new((100, 100), (700, 500), ms(200)), BLACK, own, 1.0, None);
            let side = flight.room();
            let mut all = Vec::new();
            for time in (0..400).step_by(16) {
                let (look, _) = flight.look(flight.path.began + ms(time));
                let mut pixels = vec![0; (side * side * 4) as usize];
                flight.paint(&look, flight.part(&look), &mut pixels);
                all.extend(pixels.as_chunks::<4>().0.iter().flat_map(|[b, g, r, a]| [*r, *g, *b, *a]));
            }
            let file = format!("flight-{name}-{side}x{}.rgba", all.len() as i32 / side / 4);
            std::fs::write(std::path::Path::new(&folder).join(file), all).unwrap();
        }
    }
}
