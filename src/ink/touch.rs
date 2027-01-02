//! Drawings in the user's hands: which one is under the mouse, the frame around it, and what happens when they
//! pull at it. The same names and places as Claude's go on counting, so both can change the same drawing.

use super::{Bounds, Change, Color, FADE, Kind, Live, Mark, Point, Shape, Stage, WHITE, turned};
use crate::screen::Rect;

/// How far next to a line still counts as on it, in pixels.
pub const TOUCH: f32 = 8.0;
/// A shorter pull is only a click.
const CLICK: f32 = 3.0;
/// Nothing gets smaller than this by hand, or it couldn't be found again.
const LEAST: f32 = 14.0;
/// How many steps can be undone.
const UNDO: usize = 20;
/// This close to upright, in degrees, it becomes upright.
const NEARLY: f32 = 3.0;
const BLACK: Color = [0.0, 0.0, 0.0, 1.0];

/// The box around something, turned the way it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub middle: Point,
    pub wide: f32,
    pub tall: f32,
    pub angle: f32,
}

impl Frame {
    /// From -1 to 1 across and down, and then this much further out.
    fn at(&self, x: f32, y: f32, out: f32) -> Point {
        let side = |part: f32, size: f32| part * size / 2.0 + if part == 0.0 { 0.0 } else { part.signum() * out };
        let flat = Point { x: self.middle.x + side(x, self.wide), y: self.middle.y + side(y, self.tall) };
        turned(flat, self.middle, self.angle)
    }

    /// How far a point is from the middle, across and down the frame.
    fn within(&self, p: Point) -> Point {
        let flat = turned(p, self.middle, -self.angle);
        Point { x: flat.x - self.middle.x, y: flat.y - self.middle.y }
    }
}

/// What the user has hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Move,
    /// A side or a corner: -1 for left and up, 1 for right and down.
    Size(f32, f32),
    Turn,
}

/// What of a frame is under the mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Cross,
    Hold(Hold),
}

const SIDES: [(f32, f32); 4] = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
const CORNERS: [(f32, f32); 4] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];

/// A frame as it's shown: its line, what to pull at, what turns it, and the cross that deletes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Handles {
    pub frame: Frame,
    /// How large things are on this monitor. 1 is normal.
    unit: f32,
    cross: Point,
    knob: Point,
    /// Where the line to the knob begins.
    stem: Point,
    /// There's nothing but the cross.
    only_cross: bool,
}

impl Handles {
    /// Between the drawing and the line around it.
    const GAP: f32 = 8.0;

    pub fn new(frame: Frame, space: Rect, only_cross: bool) -> Self {
        let unit = (space.height() as f32 / 1080.0).max(0.8);
        let (wide, tall) = (space.width() as f32, space.height() as f32);
        // At least large enough for its corners to be apart.
        let room = |size: f32| (size + 2.0 * Self::GAP * unit).max(32.0 * unit);
        let frame = Frame { wide: room(frame.wide), tall: room(frame.tall), ..frame };
        let inside = |p: Point, by: f32| Point { x: p.x.min(wide - by).max(by), y: p.y.min(tall - by).max(by) };
        let above = frame.at(0.0, -1.0, 28.0 * unit);
        let fits = above == inside(above, 10.0 * unit);
        let side = if fits { -1.0 } else { 1.0 };
        let knob = inside(frame.at(0.0, side, 28.0 * unit), 10.0 * unit);
        // At the first corner with room for it, or it would end up on something else.
        let corners = [(1.0, -1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| frame.at(x, y, 20.0 * unit));
        let cross = corners.into_iter().find(|corner| *corner == inside(*corner, 16.0 * unit));
        let cross = cross.unwrap_or_else(|| inside(corners[0], 16.0 * unit));
        Self { frame, unit, cross, knob, stem: frame.at(0.0, side, 0.0), only_cross }
    }

    pub fn find(&self, at: Point) -> Option<Handle> {
        let near = |p: Point, by: f32| (at.x - p.x).hypot(at.y - p.y) <= by * self.unit;
        if near(self.cross, 17.0) {
            return Some(Handle::Cross);
        }
        if self.only_cross {
            return None;
        }
        if near(self.knob, 14.0) {
            return Some(Handle::Hold(Hold::Turn));
        }
        if let Some((x, y)) = CORNERS.into_iter().find(|(x, y)| near(self.frame.at(*x, *y, 0.0), 13.0)) {
            return Some(Handle::Hold(Hold::Size(x, y)));
        }
        let (here, touch) = (self.frame.within(at), TOUCH + 2.0);
        let (over_x, over_y) = (here.x.abs() - self.frame.wide / 2.0, here.y.abs() - self.frame.tall / 2.0);
        if over_x > touch || over_y > touch || over_x.max(over_y) < -touch {
            return None;
        }
        let side = if over_x > over_y { Hold::Size(here.x.signum(), 0.0) } else { Hold::Size(0.0, here.y.signum()) };
        Some(Handle::Hold(side))
    }

    /// Whether a point is in the frame, also where nothing is drawn.
    pub fn surrounds(&self, at: Point) -> bool {
        let here = self.frame.within(at);
        here.x.abs() <= self.frame.wide / 2.0 && here.y.abs() <= self.frame.tall / 2.0
    }

    pub fn marks(&self) -> Vec<Mark> {
        let unit = self.unit;
        let mark = |kind: Kind, points: Vec<Point>, fill, size: f32| {
            let shape = Shape { name: String::new(), kind, points, angle: 0.0, color: WHITE, fill, size: size * unit };
            Mark { shape, drawn: 1.0, solid: 1.0 }
        };
        let circle = |middle: Point, half: f32, size: f32| {
            let off = |by: f32| Point { x: middle.x + by * unit, y: middle.y + by * unit };
            mark(Kind::Oval, vec![off(-half), off(half)], Some(BLACK), size)
        };
        let arm = 5.0 * unit;
        let off = |x: f32, y: f32| Point { x: self.cross.x + x, y: self.cross.y + y };
        let cross = [
            circle(self.cross, 12.0, 1.5),
            mark(Kind::Line, vec![off(-arm, -arm), off(arm, arm)], None, 2.0),
            mark(Kind::Line, vec![off(arm, -arm), off(-arm, arm)], None, 2.0),
        ];
        if self.only_cross {
            return cross.into();
        }
        let corners = CORNERS.map(|(x, y)| self.frame.at(x, y, 0.0));
        let mut marks =
            vec![mark(Kind::Line, vec![self.stem, self.knob], None, 1.0), mark(Kind::Shape, corners.to_vec(), None, 1.0)];
        marks.extend(corners.map(|corner| circle(corner, 4.5, 1.5)));
        for (x, y) in SIDES {
            // A short bar along the line, where there's room for one.
            let long = if x == 0.0 { self.frame.wide } else { self.frame.tall };
            if long > 70.0 * unit {
                let (middle, half) = (self.frame.at(x, y, 0.0), 8.0 * unit);
                let along = if x == 0.0 { self.frame.angle } else { self.frame.angle + 90.0 };
                let end = |by: f32| turned(Point { x: middle.x + by, y: middle.y }, middle, along);
                marks.push(mark(Kind::Line, vec![end(-half), end(half)], None, 4.0));
            }
        }
        marks.push(circle(self.knob, 5.5, 1.5));
        marks.extend(cross);
        marks
    }

    /// The part of the monitor all of that needs.
    pub fn reach(&self) -> Rect {
        let points = CORNERS.map(|(x, y)| self.frame.at(x, y, 0.0)).into_iter().chain([self.cross, self.knob]);
        let bounds = Bounds::around(points).unwrap_or(Bounds { from: self.cross, to: self.cross });
        bounds.grown(14.0 * self.unit + TOUCH + 2.0).outside()
    }
}

/// How something is changed all at once: made larger, turned or stretched around a point, and then moved.
#[derive(Clone, Copy, Debug)]
pub(super) struct Map {
    pub about: Point,
    pub shift: Point,
    pub by: By,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum By {
    /// This many times as large, and turned by this many degrees.
    Even(f32, f32),
    /// Where a step to the right and a step down go. Turns it into something wider, flatter or mirrored.
    Uneven(Point, Point),
}

impl Map {
    fn direction(&self, p: Point) -> Point {
        match self.by {
            By::Even(times, degrees) => turned(Point { x: p.x * times, y: p.y * times }, Point::default(), degrees),
            By::Uneven(right, down) => Point { x: right.x * p.x + down.x * p.y, y: right.y * p.x + down.y * p.y },
        }
    }

    fn point(&self, p: Point) -> Point {
        let moved = self.direction(Point { x: p.x - self.about.x, y: p.y - self.about.y });
        Point { x: self.about.x + moved.x + self.shift.x, y: self.about.y + moved.y + self.shift.y }
    }

    pub fn shape(&self, shape: &mut Shape) {
        let is_box = matches!(shape.kind, Kind::Rect | Kind::Oval | Kind::Text(_) | Kind::Image(_));
        if !is_box {
            shape.points.iter_mut().for_each(|p| *p = self.point(*p));
            if let By::Even(times, _) = self.by {
                shape.size *= times;
            }
            return;
        }
        // These are their middle, their size and an angle.
        let old = shape.middle();
        let new = self.point(old);
        match self.by {
            By::Even(times, degrees) => {
                for p in &mut shape.points {
                    *p = Point { x: new.x + (p.x - old.x) * times, y: new.y + (p.y - old.y) * times };
                }
                shape.size *= times;
                shape.angle += degrees;
            }
            By::Uneven(right, down) => self.stretch(shape, new, (right.x * down.y - right.y * down.x).abs().sqrt()),
        }
    }

    fn stretch(&self, shape: &mut Shape, new: Point, larger: f32) {
        let (Kind::Rect | Kind::Oval | Kind::Image(_), &[a, b]) = (&shape.kind, shape.points.as_slice()) else {
            // Letters keep their proportions.
            shape.points = vec![new];
            shape.size *= larger;
            let base = self.direction(turned(Point { x: 1.0, y: 0.0 }, Point::default(), shape.angle));
            shape.angle = upright(base);
            return;
        };
        let half = |x: f32, y: f32| self.direction(turned(Point { x, y }, Point::default(), shape.angle));
        let (across, down) = (half((b.x - a.x) / 2.0, 0.0), half(0.0, (b.y - a.y) / 2.0));
        let (wide, tall) = (across.x.hypot(across.y), down.x.hypot(down.y));
        let slant = (across.x * down.x + across.y * down.y).abs();
        let (wide, tall) = if slant <= 0.01 * wide * tall || matches!(shape.kind, Kind::Image(_)) {
            // A picture can be stretched, but doesn't get slanted.
            shape.angle = upright(across);
            (wide, tall)
        } else if shape.kind == Kind::Rect {
            // No longer a rectangle.
            let corners = CORNERS.map(|(x, y)| (across.x * x + down.x * y, across.y * x + down.y * y));
            shape.points = corners.map(|(x, y)| Point { x: new.x + x, y: new.y + y }).to_vec();
            (shape.kind, shape.angle) = (Kind::Shape, 0.0);
            return;
        } else {
            // A slanted oval is still an oval, with other long and short sides.
            let (xx, xy) = (across.x.powi(2) + down.x.powi(2), across.x * across.y + down.x * down.y);
            let yy = across.y.powi(2) + down.y.powi(2);
            let (mean, apart) = ((xx + yy) / 2.0, ((xx - yy) / 2.0).hypot(xy));
            shape.angle = (0.5 * (2.0 * xy).atan2(xx - yy)).to_degrees();
            ((mean + apart).sqrt(), (mean - apart).max(0.0).sqrt())
        };
        shape.points = vec![Point { x: new.x - wide, y: new.y - tall }, Point { x: new.x + wide, y: new.y + tall }];
    }
}

/// The angle of a direction, without ever being upside down.
fn upright(direction: Point) -> f32 {
    let angle = direction.y.atan2(direction.x).to_degrees();
    if angle > 90.0 {
        angle - 180.0
    } else if angle <= -90.0 {
        angle + 180.0
    } else {
        angle
    }
}

impl Shape {
    /// How far a point is from it, in pixels. 0 is on it. An outline without an inside is only its line.
    fn away(&self, at: Point) -> f32 {
        if let Kind::Text(_) = self.kind {
            let flat = Self { angle: 0.0, ..self.clone() }.bounds().grown(self.size * 0.2);
            let at = turned(at, self.middle(), -self.angle);
            let over = |at: f32, from: f32, to: f32| (from - at).max(at - to).max(0.0);
            return over(at.x, flat.from.x, flat.to.x).hypot(over(at.y, flat.from.y, flat.to.y));
        }
        let lines = self.outlines();
        let can_fill = matches!(self.kind, Kind::Shape | Kind::Blob | Kind::Rect | Kind::Oval) && self.fill.is_some();
        let has_inside = can_fill || matches!(self.kind, Kind::Image(_));
        let (mut nearest, mut is_inside) = (f32::MAX, false);
        for ends in lines.iter().flat_map(|line| line.windows(2)) {
            let (a, b) = (ends[0], ends[1]);
            let (across, down, dx, dy) = (b.x - a.x, b.y - a.y, at.x - a.x, at.y - a.y);
            let along = ((dx * across + dy * down) / (across * across + down * down).max(0.001)).clamp(0.0, 1.0);
            nearest = nearest.min((dx - across * along).hypot(dy - down * along));
            if (a.y > at.y) != (b.y > at.y) && at.x < across * (at.y - a.y) / down + a.x {
                is_inside = !is_inside;
            }
        }
        if has_inside && is_inside { 0.0 } else { (nearest - self.size / 2.0).max(0.0) }
    }

    /// Everything on its edge.
    fn edge(&self) -> Vec<Point> {
        let Kind::Text(_) = self.kind else { return self.outlines().into_iter().flatten().collect() };
        let Bounds { from, to } = Self { angle: 0.0, ..self.clone() }.bounds();
        let corners = [from, Point { x: to.x, y: from.y }, to, Point { x: from.x, y: to.y }];
        corners.map(|corner| turned(corner, self.middle(), self.angle)).to_vec()
    }
}

impl Live {
    /// Goes on smoothly from how it looks now, if there's a way from one to the other.
    fn becomes(&mut self, shape: Shape, now: f64) {
        let before = self.look(now);
        let fits = before.points.len() == shape.points.len()
            && std::mem::discriminant(&before.kind) == std::mem::discriminant(&shape.kind);
        (self.before, self.changed) = (if fits { before } else { shape.clone() }, now);
        self.shape = shape;
    }
}

/// How everything was at some moment.
type Before = Vec<(Shape, f32)>;

/// Something in the user's hand, as it was when they took it.
#[derive(Clone, Debug)]
pub struct Grip {
    pub name: String,
    hold: Hold,
    from: Point,
    frame: Frame,
    before: Before,
    /// Whether it was only a click so far.
    pub moved: bool,
}

/// What the menu of a drawing can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Flip,
    Front,
    Back,
    Delete,
    DeleteAll,
}

/// The first word of a name, which everything that belongs together starts with.
pub fn whole(name: &str) -> &str {
    name.split('.').next().unwrap_or_default()
}

/// A part of a drawing, such as "house.window" for "house.window.left".
pub fn part(name: &str) -> &str {
    name.match_indices('.').nth(1).map_or(name, |(end, _)| &name[..end])
}

/// A name the way a person would say it: "the door".
pub fn called(name: &str) -> String {
    let last = name.rsplit('.').next().unwrap_or_default().replace(['_', '-'], " ");
    let word = last.trim_end_matches(|c: char| c.is_ascii_digit()).trim();
    if word.is_empty() || word == "all" { "the drawing".into() } else { format!("the {word}") }
}

impl Stage {
    /// The name of what's at this point, the one in front first. `surely` is for when the mouse is known to be on
    /// something, and only the nearest is asked for.
    pub fn hit(&self, at: Point, surely: bool) -> Option<&str> {
        let all = self.there().map(|shape| (shape.away(at), shape)).collect::<Vec<_>>();
        let on = all.iter().rev().find(|(away, _)| *away <= 0.0).or_else(|| all.iter().rev().find(|(away, _)| *away <= TOUCH));
        let nearest = || all.iter().filter(|_| surely).min_by(|(a, _), (b, _)| a.total_cmp(b));
        on.or_else(nearest).map(|(_, shape)| shape.name.as_str())
    }

    /// The box around a drawing or a part of one.
    pub fn frame(&self, name: &str) -> Option<Frame> {
        let alive = self.live.iter().filter(|live| live.erased.is_none() && live.shape.in_group(name));
        let all = alive.collect::<Vec<_>>();
        let angle = match all.as_slice() {
            [] => return None,
            [one] if matches!(one.shape.kind, Kind::Rect | Kind::Oval | Kind::Text(_) | Kind::Image(_)) => one.shape.angle,
            // The first one drawn is the largest, and the others stand on it.
            [first, ..] => first.turn,
        };
        let flat = all.iter().flat_map(|live| live.shape.edge()).map(|p| turned(p, Point::default(), -angle));
        let bounds = Bounds::around(flat)?;
        let (wide, tall) = bounds.size();
        Some(Frame { middle: turned(bounds.middle(), Point::default(), angle), wide, tall, angle })
    }

    /// How many parts it has that can be taken on their own.
    pub fn parts(&self, group: &str) -> usize {
        let mut parts = self.there().filter(|shape| shape.in_group(group)).map(|shape| part(&shape.name)).collect::<Vec<_>>();
        parts.sort_unstable();
        parts.dedup();
        parts.len()
    }

    fn as_it_is(&self) -> Before {
        self.live.iter().filter(|live| live.erased.is_none()).map(|live| (live.shape.clone(), live.turn)).collect()
    }

    fn remember(&mut self, before: Before, name: &str) {
        self.undo.push(before);
        if self.undo.len() > UNDO {
            self.undo.remove(0);
        }
        self.by_hand.retain(|known| known != name);
        self.by_hand.push(name.into());
    }

    pub fn grab(&self, name: &str, hold: Hold, from: Point) -> Option<Grip> {
        let frame = self.frame(name)?;
        Some(Grip { name: name.into(), hold, from, frame, before: self.as_it_is(), moved: false })
    }

    /// The mouse is here now. Turning goes `in_steps` of 15 degrees if that's wanted. False once there's nothing
    /// left to pull at.
    pub fn pull(&mut self, grip: &mut Grip, to: Point, in_steps: bool) -> bool {
        let far = Point { x: to.x - grip.from.x, y: to.y - grip.from.y };
        if !grip.moved && far.x.hypot(far.y) < CLICK {
            return true;
        }
        grip.moved = true;
        let map = self.pulled(grip, to, far, in_steps);
        let mut found = false;
        for live in self.live.iter_mut().filter(|live| live.erased.is_none() && live.shape.in_group(&grip.name)) {
            // By name, because Claude may have changed something else meanwhile.
            let Some((shape, turn)) = grip.before.iter().find(|(shape, _)| shape.name == live.shape.name) else { continue };
            // Colors may be new. The shape goes on from where it was taken.
            let mut shape = Shape { color: live.shape.color, fill: live.shape.fill, ..shape.clone() };
            map.shape(&mut shape);
            live.turn = turn + if let By::Even(_, degrees) = map.by { degrees } else { 0.0 };
            (live.before, live.shape, live.changed) = (shape.clone(), shape, f64::MIN);
            found = true;
        }
        found
    }

    fn pulled(&self, grip: &Grip, to: Point, far: Point, in_steps: bool) -> Map {
        let frame = grip.frame;
        let here = Map { about: frame.middle, shift: Point::default(), by: By::Even(1.0, 0.0) };
        match grip.hold {
            Hold::Move => {
                // Its middle stays on the screen, so that it can always be taken back.
                let inside = |at: f32, size: i32| at.min(size as f32 - 20.0).max(20.0);
                let (x, y) = (frame.middle.x + far.x, frame.middle.y + far.y);
                let (x, y) = (inside(x, self.space.width()), inside(y, self.space.height()));
                Map { shift: Point { x: x - frame.middle.x, y: y - frame.middle.y }, ..here }
            }
            Hold::Turn => {
                let angle = |p: Point| (p.y - frame.middle.y).atan2(p.x - frame.middle.x).to_degrees();
                let new = frame.angle + angle(to) - angle(grip.from);
                let upright = (new / 90.0).round() * 90.0;
                let new = if in_steps {
                    (new / 15.0).round() * 15.0
                } else if (new - upright).abs() < NEARLY {
                    upright
                } else {
                    new
                };
                Map { by: By::Even(1.0, new - frame.angle), ..here }
            }
            Hold::Size(x, y) => {
                let far = turned(far, Point::default(), -frame.angle);
                let (wide, tall) = (frame.wide.max(1.0), frame.tall.max(1.0));
                let most = 3.0 * self.space.width().max(self.space.height()) as f32;
                let limited = |times: f32, size: f32| times.min((most / size).max(1.0)).max((LEAST / size).min(1.0));
                let about = frame.at(-x, -y, 0.0);
                let only_words = grip.before.iter().filter(|(shape, _)| shape.in_group(&grip.name));
                let only_words = only_words.clone().all(|(shape, _)| matches!(shape.kind, Kind::Text(_)));
                let (across, down) = (1.0 + far.x * x / wide, 1.0 + far.y * y / tall);
                if x != 0.0 && y != 0.0 {
                    // From corner to corner, so that it keeps its proportions.
                    let long = wide.hypot(tall);
                    let times = 1.0 + (far.x * x * wide + far.y * y * tall) / (long * long);
                    return Map { about, by: By::Even(limited(times, long), 0.0), ..here };
                }
                if only_words {
                    let times = if x == 0.0 { limited(down, tall) } else { limited(across, wide) };
                    return Map { about, by: By::Even(times, 0.0), ..here };
                }
                // A flat line has nothing to stretch.
                let times = |pulled: f32, times: f32, size: f32| {
                    if pulled == 0.0 || size < 2.0 { 1.0 } else { limited(times, size) }
                };
                let (across, down) = (times(x, across, wide), times(y, down, tall));
                Map { about, by: stretched(across, down, frame.angle), ..here }
            }
        }
    }

    pub fn let_go(&mut self, grip: Grip) {
        if grip.moved {
            self.remember(grip.before, &grip.name);
        }
    }

    /// What the menu does.
    pub fn edit(&mut self, name: &str, edit: Edit, now: f64) {
        let before = self.as_it_is();
        match edit {
            Edit::Delete | Edit::DeleteAll => {
                let name = if edit == Edit::Delete { name } else { "all" };
                for live in self.live.iter_mut().filter(|live| live.erased.is_none() && live.shape.in_group(name)) {
                    live.erased = Some(now);
                }
            }
            Edit::Front | Edit::Back => {
                let is_it = |live: &Live| live.shape.in_group(name) == (edit == Edit::Front);
                let (last, mut first) = std::mem::take(&mut self.live).into_iter().partition::<Vec<_>, _>(is_it);
                first.extend(last);
                self.live = first;
            }
            Edit::Flip => {
                let Some(frame) = self.frame(name) else { return };
                let by = By::Uneven(Point { x: -1.0, y: 0.0 }, Point { x: 0.0, y: 1.0 });
                let map = Map { about: frame.middle, shift: Point::default(), by };
                for live in self.live.iter_mut().filter(|live| live.erased.is_none() && live.shape.in_group(name)) {
                    let mut shape = live.shape.clone();
                    map.shape(&mut shape);
                    live.becomes(shape, now);
                    live.turn = -live.turn;
                }
            }
            Edit::Copy => return self.copy(name, before, now),
        }
        self.remember(before, name);
    }

    /// The copy comes out of the first one, a little further down.
    fn copy(&mut self, name: &str, before: Before, now: f64) {
        let bare = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let is_free = |name: &String| !self.there().any(|shape| shape.in_group(name));
        let Some(new) = (2..1000).map(|number| format!("{bare}{number}")).find(is_free) else { return };
        // Away from the edge of the screen it's closer to.
        let (step, frame) = (self.space.height() as f32 / 30.0, self.frame(name));
        let toward = |at: f32, size: i32| if at > size as f32 * 0.8 { -step } else { step };
        let middle = frame.map_or(Point::default(), |frame| frame.middle);
        let shift = Point { x: toward(middle.x, self.space.width()), y: toward(middle.y, self.space.height()) };
        let map = Map { about: Point::default(), shift, by: By::Even(1.0, 0.0) };
        let copies = self.live.iter().filter(|live| live.erased.is_none() && live.shape.in_group(name)).map(|live| {
            let mut shape = Shape { name: format!("{new}{}", &live.shape.name[name.len()..]), ..live.shape.clone() };
            let mut copy = Live { before: shape.clone(), shape: shape.clone(), ..Live::done(live.turn) };
            map.shape(&mut shape);
            copy.becomes(shape, now);
            copy
        });
        let copies = copies.collect::<Vec<_>>();
        self.live.extend(copies);
        self.remember(before, &new);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Takes back the last thing done by hand.
    pub fn undo(&mut self, now: f64) {
        let Some(before) = self.undo.pop() else { return };
        let (mut there, mut gone) =
            std::mem::take(&mut self.live).into_iter().partition::<Vec<_>, _>(|live| live.erased.is_none());
        for (shape, turn) in before {
            let live = match there.iter().position(|live| live.shape.name == shape.name) {
                Some(index) => {
                    let mut live = there.swap_remove(index);
                    if live.shape != shape {
                        live.becomes(shape, now);
                    }
                    Live { turn, ..live }
                }
                None => Live { before: shape.clone(), shape, begins: now, lasts: FADE, ..Live::done(turn) },
            };
            gone.push(live);
        }
        // Such as a copy.
        gone.extend(there.into_iter().map(|live| Live { erased: Some(now), ..live }));
        self.live = gone;
    }

    /// What Claude has to know about what the user did, once there is something.
    pub(super) fn done_by_hand(&self) -> String {
        let is_there = |name: &&String| self.there().any(|shape| shape.in_group(name));
        let names = self.by_hand.iter().filter(is_there).map(String::as_str).collect::<Vec<_>>();
        if names.is_empty() {
            return String::new();
        }
        format!(
            "The user changed this by hand, the last one last: {}. That's how they want it, and \"it\" can mean the last one.\n",
            names.join(", ")
        )
    }

    /// Claude changes something: it's no longer how the user left it, and going back would undo Claude's work too.
    pub(super) fn claude_changes(&mut self, group: &str) {
        self.undo.clear();
        self.by_hand.retain(|name| {
            let touches = |a: &str, b: &str| a.strip_prefix(b).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
            !(super::is_all(group) || touches(name, group) || touches(group, name))
        });
    }
}

/// Stretches across and down something that's turned.
fn stretched(across: f32, down: f32, angle: f32) -> By {
    let step = |x: f32, y: f32| {
        let flat = turned(Point { x, y }, Point::default(), -angle);
        turned(Point { x: flat.x * across, y: flat.y * down }, Point::default(), angle)
    };
    By::Uneven(step(1.0, 0.0), step(0.0, 1.0))
}

/// What Claude's own changes do to places. None for those that only change colors.
pub(super) fn map_of(change: &Change, about: Point, shift: Point, factor: f32) -> Option<Map> {
    let by = match change {
        Change::Scale(..) | Change::Move(..) | Change::MoveTo(..) => By::Even(factor, 0.0),
        Change::Turn(_, degrees) => By::Even(1.0, *degrees),
        _ => return None,
    };
    Some(Map { about, shift, by })
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    const SPACE: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
    const SCENE: [&str; 5] = [
        "house.wall rect 800,500 1100,700 black fill tan size 4",
        "house.roof shape 780,500 950,350 1120,500 black fill brown size 4",
        "house.door rect 920,600 980,700 black fill blue size 4",
        "sun.body circle 400,300 60 orange fill yellow size 6",
        "tip circle 1500,500 100 red size 6",
    ];

    fn scene(lines: &[&str]) -> Stage {
        let mut stage = Stage::new(SPACE);
        for line in lines {
            let Some(Change::Draw(draft)) = parse("draw", line) else { panic!("{line}") };
            let shape = stage.place(&draft, |_, _| None, |_, _| Err(String::new())).unwrap();
            stage.draw(shape, 0.0);
        }
        stage
    }

    fn p(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn pull(stage: &mut Stage, name: &str, hold: Hold, from: Point, to: Point) {
        let mut grip = stage.grab(name, hold, from).unwrap();
        assert!(stage.pull(&mut grip, to, false));
        stage.let_go(grip);
    }

    fn is_near(a: Point, b: Point) -> bool {
        (a.x - b.x).hypot(a.y - b.y) < 0.6
    }

    /// Its middle and size, in whole pixels.
    fn frame(stage: &Stage, name: &str) -> [i32; 5] {
        let Frame { middle, wide, tall, angle } = stage.frame(name).unwrap();
        [middle.x, middle.y, wide, tall, angle].map(|number| number.round() as i32)
    }

    #[test]
    fn finds_what_is_under_the_mouse() {
        let stage = scene(&SCENE);
        assert_eq!(stage.hit(p(950.0, 650.0), false), Some("house.door"), "the one in front");
        assert_eq!(stage.hit(p(850.0, 650.0), false), Some("house.wall"));
        assert_eq!(stage.hit(p(400.0, 300.0), false), Some("sun.body"));
        assert_eq!(stage.hit(p(1500.0, 500.0), false), None, "a circle around a button has nothing inside");
        assert_eq!(stage.hit(p(1500.0, 408.0), false), Some("tip"), "but its line, also right next to it");
        assert_eq!(stage.hit(p(790.0, 360.0), false), None, "next to the roof, where nothing is drawn");
        assert_eq!(stage.hit(p(790.0, 360.0), true), Some("house.roof"), "Windows says it's on something");
        let words = scene(&["note text 900,500 \"Hello there\" white size 40"]);
        assert_eq!(words.hit(p(900.0, 500.0), false), Some("note"));
        assert_eq!(words.hit(p(900.0, 400.0), false), None);
    }

    /// The reason for all of this.
    #[test]
    fn the_sun_goes_where_it_is_put() {
        let mut stage = scene(&SCENE);
        let house = stage.frame("house").unwrap();
        pull(&mut stage, "sun", Hold::Move, p(410.0, 290.0), p(1210.0, 190.0));
        assert_eq!(frame(&stage, "sun"), [1200, 200, 120, 120, 0]);
        assert_eq!(stage.frame("house"), Some(house), "nothing else moves");
        assert!(!stage.is_moving(9.0), "it's right at the mouse");
        let told = stage.describe();
        assert!(told.contains("draw sun.body oval 1140,140 1260,260"), "{told}");
        assert!(told.contains("changed this by hand, the last one last: sun."), "{told}");
        // Until Claude changes it itself.
        stage.apply(&Change::Color("sun".into(), WHITE), 9.0).unwrap();
        assert!(!stage.describe().contains("by hand"));
    }

    #[test]
    fn stays_where_it_can_be_taken_back() {
        let mut stage = scene(&SCENE);
        pull(&mut stage, "sun", Hold::Move, p(400.0, 300.0), p(-3000.0, 9000.0));
        assert_eq!(frame(&stage, "sun")[..2], [20, 1060]);
    }

    #[test]
    fn a_click_changes_nothing() {
        let mut stage = scene(&SCENE);
        let before = stage.describe();
        pull(&mut stage, "sun", Hold::Move, p(400.0, 300.0), p(401.0, 301.0));
        assert_eq!((stage.describe(), stage.can_undo()), (before, false));
    }

    #[test]
    fn corners_keep_the_proportions_and_sides_do_not() {
        let mut stage = scene(&SCENE);
        // Twice as large, away from the opposite corner.
        pull(&mut stage, "sun", Hold::Size(1.0, 1.0), p(460.0, 360.0), p(580.0, 480.0));
        assert_eq!(frame(&stage, "sun"), [460, 360, 240, 240, 0]);
        // The right side only.
        pull(&mut stage, "sun", Hold::Size(1.0, 0.0), p(580.0, 400.0), p(700.0, 900.0));
        assert_eq!(frame(&stage, "sun"), [520, 360, 360, 240, 0]);
        // It can't be turned inside out.
        pull(&mut stage, "sun", Hold::Size(1.0, 0.0), p(700.0, 400.0), p(0.0, 400.0));
        assert_eq!(frame(&stage, "sun")[2], LEAST as i32);
        // All of a house stretches together, and its door stays in its wall.
        pull(&mut stage, "house", Hold::Size(0.0, 1.0), p(950.0, 700.0), p(950.0, 1050.0));
        assert_eq!(frame(&stage, "house"), [950, 700, 340, 700, 0]);
        assert_eq!((frame(&stage, "house.door")[3], frame(&stage, "house.wall")[1]), (200, 850));
    }

    #[test]
    fn a_flat_line_stays_one() {
        let mut stage = scene(&["line line 300,400 700,400 white size 5"]);
        pull(&mut stage, "line", Hold::Size(0.0, 1.0), p(500.0, 400.0), p(500.0, 600.0));
        assert_eq!(frame(&stage, "line"), [500, 400, 400, 0, 0]);
        pull(&mut stage, "line", Hold::Size(1.0, 0.0), p(700.0, 400.0), p(900.0, 400.0));
        assert_eq!(frame(&stage, "line"), [600, 400, 600, 0, 0]);
        assert!(stage.describe().contains("size 5"), "as thick as before");
    }

    #[test]
    fn turns_with_its_frame() {
        let mut stage = scene(&SCENE);
        // A quarter around the middle, a little off: it becomes exact.
        pull(&mut stage, "house", Hold::Turn, p(950.0, 300.0), p(1200.0, 520.0));
        assert_eq!(frame(&stage, "house"), [950, 525, 340, 350, 90]);
        let mut grip = stage.grab("house", Hold::Turn, p(1200.0, 525.0)).unwrap();
        stage.pull(&mut grip, p(1200.0, 640.0), true);
        stage.let_go(grip);
        assert_eq!(frame(&stage, "house")[4], 120, "in steps of 15 degrees");
        // Pulling a side of something that's turned goes along the way it's turned.
        let before = stage.frame("house").unwrap();
        let (from, to) = (before.at(1.0, 0.0, 0.0), before.at(1.0, 0.0, 50.0));
        pull(&mut stage, "house", Hold::Size(1.0, 0.0), from, to);
        let after = stage.frame("house").unwrap();
        assert!((after.wide - 390.0).abs() < 1.0 && (after.tall - 350.0).abs() < 1.0, "{after:?}");
        assert!(is_near(after.at(-1.0, 0.0, 0.0), before.at(-1.0, 0.0, 0.0)), "the other side stays");
        assert!(stage.describe().contains("house.wall rect"), "and it's still a wall");
    }

    /// A circle is the same however it's described, so its outline has to go where every point of it would.
    #[test]
    fn stretches_what_is_turned_exactly() {
        let map = Map { about: p(5.0, 5.0), shift: p(3.0, 0.0), by: By::Uneven(p(2.0, 0.0), p(0.0, 1.0)) };
        for kind in ["a rect 100,100 300,200 white turned 30", "a oval 100,100 300,200 white turned 30"] {
            let before = scene(&[kind]).live[0].shape.clone();
            let mut after = before.clone();
            map.shape(&mut after);
            let outline = after.outlines().remove(0);
            for point in before.outlines().remove(0).into_iter().map(|point| map.point(point)) {
                let off = outline.windows(2).map(|ends| {
                    let line = Shape { kind: Kind::Line, points: ends.to_vec(), size: 0.0, fill: None, ..before.clone() };
                    line.away(point)
                });
                assert!(off.fold(f32::MAX, f32::min) < 0.5, "{kind}: {point:?}");
            }
        }
    }

    #[test]
    fn the_menu_does_what_it_says() {
        let mut stage = scene(&SCENE);
        stage.edit("sun", Edit::Copy, 9.0);
        assert_eq!(frame(&stage, "sun2"), [436, 336, 120, 120, 0]);
        assert!(stage.describe().contains("draw sun2.body"));
        stage.edit("sun", Edit::Copy, 9.0);
        assert!(stage.frame("sun3").is_some());

        stage.edit("house.door", Edit::Back, 9.0);
        assert_eq!(stage.hit(p(950.0, 650.0), false), Some("house.wall"), "the door is behind it");
        stage.edit("house.door", Edit::Front, 9.0);
        assert_eq!(stage.hit(p(950.0, 650.0), false), Some("house.door"));

        pull(&mut stage, "house.door", Hold::Move, p(950.0, 650.0), p(1050.0, 650.0));
        stage.edit("house", Edit::Flip, 9.0);
        assert_eq!(frame(&stage, "house.door")[..2], [850, 650], "it's on the other side");
        assert_eq!(frame(&stage, "house"), [950, 525, 340, 350, 0]);

        stage.edit("sun2", Edit::Delete, 9.0);
        assert!(stage.frame("sun2").is_none() && stage.frame("sun").is_some());
        stage.edit("sun", Edit::DeleteAll, 9.0);
        assert_eq!(stage.there().count(), 0);
    }

    #[test]
    fn everything_can_be_undone() {
        let mut stage = scene(&SCENE);
        let mut lines = vec![stage.describe()];
        let shapes = |stage: &Stage| stage.as_it_is();
        let mut states = vec![shapes(&stage)];
        pull(&mut stage, "sun", Hold::Move, p(400.0, 300.0), p(600.0, 300.0));
        states.push(shapes(&stage));
        pull(&mut stage, "house", Hold::Turn, p(950.0, 300.0), p(1100.0, 300.0));
        states.push(shapes(&stage));
        stage.edit("house", Edit::Flip, 1.0);
        states.push(shapes(&stage));
        stage.edit("house", Edit::Copy, 2.0);
        states.push(shapes(&stage));
        stage.edit("house", Edit::Delete, 3.0);
        while let Some(before) = states.pop() {
            stage.undo(5.0);
            assert_eq!(shapes(&stage), before);
        }
        assert!(!stage.can_undo());
        stage.by_hand.clear();
        assert_eq!(stage.describe(), lines.remove(0));
        // Once Claude goes on with it, going back would take that away too.
        pull(&mut stage, "sun", Hold::Move, p(400.0, 300.0), p(600.0, 300.0));
        stage.apply(&Change::Scale("house".into(), 2.0), 9.0).unwrap();
        assert!(!stage.can_undo());
    }

    #[test]
    fn a_part_can_be_taken_alone() {
        let mut stage = scene(&SCENE);
        let wall = stage.frame("house.wall");
        pull(&mut stage, "house.door", Hold::Move, p(950.0, 650.0), p(1000.0, 650.0));
        assert_eq!((frame(&stage, "house.door")[0], stage.frame("house.wall")), (1000, wall));
        assert_eq!((stage.parts("house"), stage.parts("tip"), stage.parts("all")), (3, 1, 5));
        assert_eq!((whole("house.window.left"), part("house.window.left"), part("sun")), ("house", "house.window", "sun"));
        assert_eq!(
            (called("house.front_door"), called("sun2"), called("7")),
            ("the front door".into(), "the sun".into(), "the drawing".into())
        );
    }

    #[test]
    fn claude_erasing_it_ends_the_pull() {
        let mut stage = scene(&SCENE);
        let mut grip = stage.grab("sun", Hold::Move, p(400.0, 300.0)).unwrap();
        assert!(stage.pull(&mut grip, p(500.0, 300.0), false));
        stage.apply(&Change::Erase("sun".into()), 9.0).unwrap();
        assert!(!stage.pull(&mut grip, p(600.0, 300.0), false));
    }

    #[test]
    fn every_handle_is_where_it_is_shown() {
        for (x, y, wide, tall, angle) in [
            (900.0, 500.0, 300.0, 200.0, 0.0),
            (900.0, 500.0, 300.0, 200.0, 40.0),
            (60.0, 20.0, 10.0, 4.0, 0.0),
            (1900.0, 1060.0, 90.0, 90.0, 0.0),
        ] {
            let handles = Handles::new(Frame { middle: p(x, y), wide, tall, angle }, SPACE, false);
            assert_eq!(handles.find(handles.cross), Some(Handle::Cross));
            assert_eq!(handles.find(handles.knob), Some(Handle::Hold(Hold::Turn)), "{x},{y}");
            assert_eq!(handles.find(p(x, y)), None, "its middle is the drawing's");
            for shown in [handles.cross, handles.knob] {
                assert!((10.0..=1910.0).contains(&shown.x) && (10.0..=1070.0).contains(&shown.y), "{x},{y}: {shown:?}");
            }
            let reach = handles.reach();
            for mark in handles.marks() {
                let Bounds { from, to } = mark.shape.bounds().grown(mark.shape.size / 2.0 + 2.0);
                assert!(from.x >= reach.left as f32 && to.x <= reach.right as f32, "{:?} in {reach:?}", mark.shape);
                assert!(from.y >= reach.top as f32 && to.y <= reach.bottom as f32, "{:?} in {reach:?}", mark.shape);
            }
        }
        let handles = Handles::new(Frame { middle: p(900.0, 500.0), wide: 300.0, tall: 200.0, angle: 0.0 }, SPACE, false);
        for (x, y) in SIDES.into_iter().chain(CORNERS) {
            assert_eq!(handles.find(handles.frame.at(x, y, 0.0)), Some(Handle::Hold(Hold::Size(x, y))));
        }
        assert!(handles.surrounds(p(900.0, 500.0)) && !handles.surrounds(p(900.0, 700.0)));
        // Without anything to pull at.
        let bare = Handles { only_cross: true, ..handles };
        assert_eq!((bare.find(bare.cross), bare.find(bare.knob), bare.marks().len()), (Some(Handle::Cross), None, 3));
    }
}
