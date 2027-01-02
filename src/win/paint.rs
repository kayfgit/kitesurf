//! Paints drawings with GDI+, which comes with Windows, so it adds nothing to Kitesurf's size.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows::Win32::Graphics::GdiPlus::*;
use windows::core::{HSTRING, w};

use crate::ink::{Art, Color, Image, Kind, LINE_HEIGHT, Mark, Point, TOUCH, is_dark};
use crate::screen::Rect;

/// Colors already multiplied by how solid they are, which is what see-through windows need.
pub(super) const FORMAT: i32 = 0xE_200B;
/// Can't be seen, but Windows counts it as painted, so that the mouse can also take hold right next to a line.
const UNSEEN: u32 = 0x0100_0000;
/// The thin edge that keeps light ink visible on light windows, and dark ink on dark ones.
fn edge(color: Color) -> Color {
    if is_dark(color) { [1.0, 1.0, 1.0, 0.6] } else { [0.0, 0.0, 0.0, 0.5] }
}

pub(super) fn start() -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    *STARTED.get_or_init(|| {
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..Default::default() };
        let mut token = 0;
        unsafe { GdiplusStartup(&mut token, &input, null_mut()) == Ok }
    })
}

/// Loads the letters, which takes a third of a second or more the first time.
pub fn prepare() {
    if start()
        && let Some(font) = Font::new()
    {
        unsafe { GdipDeletePath(font.path("a", 20.0).0) };
    }
}

/// Paints one part of the monitor into `pixels`, which holds blue, green, red and how solid, row after row.
pub fn paint(marks: &[Mark], part: Rect, pixels: &mut [u8]) {
    let (width, height) = (part.width(), part.height());
    if part.is_empty() || pixels.len() != (width * height * 4) as usize || !start() {
        return;
    }
    pixels.fill(0);
    unsafe {
        let (mut bitmap, mut graphics) = (null_mut(), null_mut());
        GdipCreateBitmapFromScan0(width, height, width * 4, FORMAT, Some(pixels.as_ptr()), &mut bitmap);
        if bitmap.is_null() {
            return;
        }
        GdipGetImageGraphicsContext(bitmap.cast(), &mut graphics);
        if !graphics.is_null() {
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            let painter = Painter { graphics, left: part.left as f32, top: part.top as f32 };
            for mark in marks {
                match &mark.shape.kind {
                    Kind::Text(text) => painter.text(mark, text),
                    Kind::Image(Art::Ready(image)) => painter.image(mark, image),
                    _ => painter.lines(mark),
                }
            }
            GdipFlush(graphics, FlushIntentionSync);
            GdipDeleteGraphics(graphics);
        }
        GdipDisposeImage(bitmap.cast());
    }
}

struct Painter {
    graphics: *mut GpGraphics,
    left: f32,
    top: f32,
}

fn argb([r, g, b, a]: Color, solid: f32) -> u32 {
    let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(a * solid) << 24 | byte(r) << 16 | byte(g) << 8 | byte(b)
}

unsafe fn with_brush(color: u32, paint: impl FnOnce(*mut GpBrush)) {
    let mut brush = null_mut();
    unsafe {
        GdipCreateSolidFill(color, &mut brush);
        if !brush.is_null() {
            paint(brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }
}

unsafe fn with_pen(color: u32, width: f32, paint: impl FnOnce(*mut GpPen)) {
    let mut pen = null_mut();
    unsafe {
        GdipCreatePen1(color, width, UnitPixel, &mut pen);
        if !pen.is_null() {
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            paint(pen);
            GdipDeletePen(pen);
        }
    }
}

impl Painter {
    fn points(&self, line: &[Point]) -> Vec<PointF> {
        line.iter().map(|p| PointF { X: p.x - self.left, Y: p.y - self.top }).collect()
    }

    fn lines(&self, mark: &Mark) {
        let shape = &mark.shape;
        let lines = mark.lines().iter().map(|line| self.points(line)).collect::<Vec<_>>();
        let draw = |color: u32, width: f32| unsafe {
            with_pen(color, width, |pen| {
                for line in &lines {
                    GdipDrawLines(self.graphics, pen, line.as_ptr(), line.len() as i32);
                }
            });
        };
        draw(UNSEEN, shape.size + 2.0 * TOUCH);
        draw(argb(edge(shape.color), mark.solid), shape.size + 3.0);
        if let Some(fill) = shape.fill.filter(|_| mark.filled() > 0.0) {
            // Open lines and arrows have no inside.
            if matches!(shape.kind, Kind::Shape | Kind::Blob | Kind::Rect | Kind::Oval) {
                for line in shape.outlines() {
                    let line = self.points(&line);
                    unsafe {
                        with_brush(argb(fill, mark.filled()), |brush| {
                            GdipFillPolygon(self.graphics, brush, line.as_ptr(), line.len() as i32, FillModeWinding);
                        });
                    }
                }
            }
        }
        draw(argb(shape.color, mark.solid), shape.size);
    }

    fn image(&self, mark: &Mark, image: &Image) {
        let (shape, bounds) = (&mark.shape, mark.shape.bounds());
        let &[a, b] = shape.points.as_slice() else { return };
        let (middle, wide, tall) = ((bounds.from, bounds.to), (b.x - a.x).abs(), (b.y - a.y).abs());
        let (x, y) = ((middle.0.x + middle.1.x) / 2.0 - self.left, (middle.0.y + middle.1.y) / 2.0 - self.top);
        unsafe {
            let (mut bitmap, mut look) = (null_mut(), null_mut());
            let pixels = Some(image.pixels.as_ptr());
            GdipCreateBitmapFromScan0(image.width, image.height, image.width * 4, FORMAT, pixels, &mut bitmap);
            if bitmap.is_null() {
                return;
            }
            GdipCreateImageAttributes(&mut look);
            // Without this its edges fade out.
            GdipSetImageAttributesWrapMode(look, WrapModeTileFlipXY, 0, false);
            let solid = mark.solid * mark.drawn;
            if solid < 1.0 {
                let mut matrix = ColorMatrix::default();
                (0..5).for_each(|i| matrix.m[i * 5 + i] = if i == 3 { solid } else { 1.0 });
                GdipSetImageAttributesColorMatrix(look, ColorAdjustTypeDefault, true, &matrix, null(), ColorMatrixFlagsDefault);
            }
            GdipSetInterpolationMode(self.graphics, InterpolationModeHighQualityBicubic);
            GdipSetPixelOffsetMode(self.graphics, PixelOffsetModeHalf);
            GdipTranslateWorldTransform(self.graphics, x, y, MatrixOrderPrepend);
            GdipRotateWorldTransform(self.graphics, shape.angle, MatrixOrderPrepend);
            let (width, height) = (image.width as f32, image.height as f32);
            // Also where it's see-through, the user can take hold of it.
            with_brush(UNSEEN, |brush| {
                _ = GdipFillRectangle(self.graphics, brush, -wide / 2.0, -tall / 2.0, wide, tall);
            });
            let (left, top) = (-wide / 2.0, -tall / 2.0);
            let from = (0.0, 0.0, width, height);
            GdipDrawImageRectRect(
                self.graphics,
                bitmap.cast(),
                left,
                top,
                wide,
                tall,
                from.0,
                from.1,
                from.2,
                from.3,
                UnitPixel,
                look,
                0,
                null_mut(),
            );
            GdipResetWorldTransform(self.graphics);
            GdipSetPixelOffsetMode(self.graphics, PixelOffsetModeDefault);
            GdipDisposeImageAttributes(look);
            GdipDisposeImage(bitmap.cast());
        }
    }

    fn text(&self, mark: &Mark, text: &str) {
        let (shape, count) = (&mark.shape, text.lines().count());
        let Some(at) = shape.points.first() else { return };
        let Some(font) = Font::new() else { return };
        let lines = text.lines().map(|line| font.path(line, shape.size)).collect::<Vec<_>>();
        let widest = lines.iter().map(|(_, bounds)| bounds.Width).fold(0.0, f32::max);
        let tall = count as f32 * shape.size * LINE_HEIGHT;
        unsafe {
            GdipTranslateWorldTransform(self.graphics, at.x - self.left, at.y - self.top, MatrixOrderPrepend);
            GdipRotateWorldTransform(self.graphics, shape.angle, MatrixOrderPrepend);
            let (wide, high) = (widest + shape.size * 1.1, tall + shape.size * 0.6);
            let card = shape.fill.map_or(UNSEEN, |fill| argb(fill, mark.solid * (mark.drawn * 4.0).min(1.0)));
            self.card(wide, high, shape.size * 0.4, card);
            for (index, (path, bounds)) in lines.iter().enumerate() {
                // It appears from left to right, line after line.
                let shown = (mark.drawn * count as f32 - index as f32).clamp(0.0, 1.0);
                if path.is_null() || shown <= 0.0 {
                    continue;
                }
                let (left, top) = (-bounds.X - bounds.Width / 2.0, index as f32 * shape.size * LINE_HEIGHT - tall / 2.0);
                GdipTranslateWorldTransform(self.graphics, left, top, MatrixOrderPrepend);
                if shown < 1.0 {
                    let wide = (bounds.Width + 8.0) * shown;
                    GdipSetClipRect(self.graphics, bounds.X - 4.0, -shape.size, wide, shape.size * 4.0, CombineModeReplace);
                }
                if shape.fill.is_none() {
                    with_pen(argb(edge(shape.color), mark.solid), 4.0, |pen| _ = GdipDrawPath(self.graphics, pen, *path));
                }
                with_brush(argb(shape.color, mark.solid), |brush| _ = GdipFillPath(self.graphics, brush, *path));
                GdipResetClip(self.graphics);
                GdipTranslateWorldTransform(self.graphics, -left, -top, MatrixOrderPrepend);
            }
            GdipResetWorldTransform(self.graphics);
        }
        for (path, _) in lines {
            unsafe { GdipDeletePath(path) };
        }
    }

    /// A box with round corners, around the middle.
    unsafe fn card(&self, wide: f32, high: f32, round: f32, color: u32) {
        let mut path = null_mut();
        unsafe {
            GdipCreatePath(FillModeWinding, &mut path);
            if path.is_null() {
                return;
            }
            let (x, y, across) = (wide / 2.0 - round * 2.0, high / 2.0 - round * 2.0, round * 2.0);
            for (left, top, from) in
                [(-wide / 2.0, -high / 2.0, 180.0), (x, -high / 2.0, 270.0), (x, y, 0.0), (-wide / 2.0, y, 90.0)]
            {
                GdipAddPathArc(path, left, top, across, across, from, 90.0);
            }
            GdipClosePathFigure(path);
            with_brush(color, |brush| _ = GdipFillPath(self.graphics, brush, path));
            GdipDeletePath(path);
        }
    }
}

struct Font(*mut GpFontFamily);

impl Font {
    fn new() -> Option<Self> {
        let mut family = null_mut();
        for name in [w!("Segoe UI Semibold"), w!("Segoe UI")] {
            unsafe { GdipCreateFontFamilyFromName(name, null_mut(), &mut family) };
            if !family.is_null() {
                return Some(Self(family));
            }
        }
        None
    }

    /// One line of text as a shape, and how much room it takes.
    fn path(&self, line: &str, size: f32) -> (*mut GpPath, RectF) {
        let (mut path, mut bounds) = (null_mut(), RectF::default());
        let text = HSTRING::from(line);
        unsafe {
            GdipCreatePath(FillModeWinding, &mut path);
            if !path.is_null() {
                GdipAddPathString(path, &text, text.len() as i32, self.0, 0, size, &RectF::default(), null());
                GdipGetPathWorldBounds(path, &mut bounds, null(), null());
            }
        }
        (path, bounds)
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe { GdipDeleteFontFamily(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::{Change, Stage, parse};

    const SPACE: Rect = Rect { left: 0, top: 0, right: 200, bottom: 100 };

    /// Blue, green, red and how solid one point is, once everything has been drawn.
    fn painted(line: &str, part: Rect, x: i32, y: i32) -> [u8; 4] {
        let mut stage = Stage::new(SPACE);
        let Some(Change::Draw(draft)) = parse("draw", line) else { panic!("{line}") };
        let shape = stage.place(&draft, |_, _| None, |_, _| Err(String::new())).unwrap();
        stage.draw(shape, 0.0);
        let mut pixels = vec![9; (part.width() * part.height() * 4) as usize];
        paint(&stage.marks(9.0), part, &mut pixels);
        let at = (((y - part.top) * part.width() + x - part.left) * 4) as usize;
        pixels[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn paints_lines_and_insides_and_nothing_else() {
        let line = "a rect 50,20 150,80 red fill #0000ff size 6";
        assert_eq!(painted(line, SPACE, 100, 50), [255, 0, 0, 255]);
        assert_eq!(painted(line, SPACE, 100, 20), [0x3A, 0x45, 255, 255]);
        assert_eq!(painted(line, SPACE, 10, 10), [0; 4], "clear everywhere else");
        let part = Rect { left: 90, top: 10, right: 160, bottom: 60 };
        assert_eq!(painted(line, part, 100, 20), [0x3A, 0x45, 255, 255], "also when only a part is painted");
    }

    #[test]
    fn paints_a_picture_turned_and_half_faded() {
        // Green on the left, and see-through on the right.
        let pixels = (0..200).flat_map(|i| if i % 20 < 10 { [0, 255, 0, 255] } else { [0; 4] }).collect::<Vec<u8>>();
        let image = Image { width: 20, height: 10, pixels: std::sync::Arc::new(pixels) };
        let mut stage = Stage::new(SPACE);
        let Some(Change::Draw(mut draft)) = parse("draw", "a image 20,0 180,100 clipboard turned 180") else { panic!() };
        draft.kind = Kind::Image(Art::Ready(image));
        let shape = stage.place(&draft, |_, _| None, |_, _| Err(String::new())).unwrap();
        stage.draw(shape, 0.0);
        let mut mark = stage.marks(100.0).remove(0);
        let at = |mark: &Mark, x: usize, y: usize| {
            let mut pixels = vec![0; 200 * 100 * 4];
            paint(std::slice::from_ref(mark), SPACE, &mut pixels);
            <[u8; 4]>::try_from(&pixels[(y * 200 + x) * 4..][..4]).unwrap()
        };
        assert_eq!(at(&mark, 170, 50), [0, 255, 0, 255], "it was turned around");
        assert_eq!(at(&mark, 30, 50), [0, 0, 0, 1], "only the mouse finds something here");
        assert_eq!(at(&mark, 10, 50), [0; 4], "it kept its proportions");
        mark.solid = 0.5;
        let half = at(&mark, 170, 50);
        assert!((126..=130).contains(&half[1]) && (126..=130).contains(&half[3]), "{half:?}");
    }

    /// Windows gives the mouse to whatever is painted, even if nobody can see it.
    #[test]
    fn the_mouse_can_take_hold_next_to_a_line_but_not_inside() {
        let line = "a circle 100,50 40 red size 4";
        assert_eq!(painted(line, SPACE, 100, 18)[3], 1, "next to it");
        assert_eq!(painted(line, SPACE, 100, 50), [0; 4], "what it's around can be clicked");
        assert_ne!(painted("a text 100,50 \"I\" white size 60", SPACE, 84, 50)[3], 0, "between letters");
    }

    /// For looking at it: `KITESURF_PICTURES` says where it goes.
    #[test]
    fn a_frame_as_a_picture() {
        let Some(folder) = std::env::var_os("KITESURF_PICTURES") else { return };
        let space = Rect { left: 0, top: 0, right: 900, bottom: 1080 };
        let mut stage = Stage::new(space);
        for line in [
            "house.wall rect 200,300 500,500 black fill tan size 4",
            "house.roof shape 180,300 350,150 520,300 black fill brown size 4",
            "house.door rect 320,400 380,500 black fill blue size 4",
            "sun circle 700,200 60 orange fill yellow size 6",
            "dot circle 700,450 6 red fill red size 2",
            "note text 350,800 \"Drag me anywhere\" white size 60",
        ] {
            let Some(Change::Draw(draft)) = parse("draw", line) else { panic!("{line}") };
            let shape = stage.place(&draft, |_, _| None, |_, _| Err(String::new())).unwrap();
            stage.draw(shape, 0.0);
        }
        stage.apply(&Change::Turn("sun".into(), 25.0), 50.0).unwrap();
        stage.apply(&Change::Turn("note".into(), -12.0), 50.0).unwrap();
        let mut marks = stage.marks(99.0);
        for name in ["house", "sun", "dot", "note"] {
            marks.extend(crate::ink::Handles::new(stage.frame(name).unwrap(), space, false).marks());
        }
        let mut pixels = vec![0; (space.width() * space.height() * 4) as usize];
        paint(&marks, space, &mut pixels);
        let all = pixels.as_chunks::<4>().0.iter().flat_map(|[b, g, r, a]| [*r, *g, *b, *a]).collect::<Vec<_>>();
        std::fs::write(std::path::Path::new(&folder).join("frames-900x1080.rgba"), all).unwrap();
    }

    #[test]
    fn paints_words_on_a_card() {
        let line = "a text 100,50 \"I\" white fill black size 60";
        assert_eq!(painted(line, SPACE, 100, 50)[3], 255);
        assert!(painted(line, SPACE, 100, 50)[0] > 200, "the letter");
        assert_eq!(painted(line, SPACE, 84, 50), [0, 0, 0, 255], "the card");
        assert_eq!(painted(line, SPACE, 5, 50), [0; 4]);
    }
}
