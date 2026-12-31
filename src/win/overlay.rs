//! The see-through window that shows drawings over everything else. Clicks go through it. It's only as large
//! as the drawing, has a thread of its own, and only works while something moves.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::monitors;
use super::paint::{paint, prepare};
use crate::ink::{Bounds, Change, Clock, Draft, Kind, Mark, Point, Shape, Stage};
use crate::screen::{Picture, Rect};
use crate::trail::{Flight, Path, Style};

static STAGE: LazyLock<Mutex<Stage>> = LazyLock::new(Mutex::default);
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
static CLOCK: LazyLock<Mutex<Clock>> = LazyLock::new(|| {
    let mut clock = Clock::default();
    clock.set_speed(100, real_now());
    Mutex::new(clock)
});
/// The drawing, the little cross that erases it, and the cursor with its tail.
static WINDOWS: [AtomicIsize; 3] = [const { AtomicIsize::new(0) }; 3];
/// Where the cursor goes next: the way, how it looks, and whether it's Kitesurf's own. None hides it.
static NEXT: Mutex<Option<(Path, Style, bool)>> = Mutex::new(None);
/// Whether pictures of the screen have the cursor in them.
static RECORDED: AtomicBool = AtomicBool::new(false);

const CHANGED: u32 = WM_APP + 1;
const CURSOR: u32 = WM_APP + 2;
const TICK: usize = 1;
/// How often the mouse is looked at while nothing moves, in milliseconds.
const RESTING: u32 = 150;
/// While something moves: about 60 times a second, also on faster screens.
const FRAME: Duration = Duration::from_millis(12);

fn stage() -> MutexGuard<'static, Stage> {
    STAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn real_now() -> f64 {
    BEGAN.elapsed().as_secs_f64()
}

fn clock() -> MutexGuard<'static, Clock> {
    CLOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// By the clock of the drawings.
fn now() -> f64 {
    clock().now(real_now())
}

/// How fast drawings are drawn, change and disappear, in percent. 0 is without any animation.
pub fn set_speed(percent: u32) {
    clock().set_speed(percent, real_now());
}

/// What Claude is told about drawing. An empty stage goes to the monitor the window in front is on.
pub fn describe(front: Option<HWND>) -> String {
    let mut stage = stage();
    if stage.is_empty() {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe {
            let monitor = MonitorFromWindow(front.unwrap_or_default(), MONITOR_DEFAULTTOPRIMARY);
            _ = GetMonitorInfoW(monitor, &mut info);
        }
        stage.space = info.rcMonitor.into();
    }
    stage.describe()
}

pub fn draw(
    draft: &Draft,
    picture: Option<&Picture>,
    control: impl Fn(usize, Option<&str>) -> Result<Rect, String>,
) -> Result<(), String> {
    let mut stage = stage();
    let shape = stage.place(draft, |x, y| picture?.to_screen(x, y), control)?;
    stage.draw(shape, now());
    drop(stage);
    wake(CHANGED)
}

pub fn change(change: &Change) -> Result<(), String> {
    stage().apply(change, now())?;
    wake(CHANGED)
}

pub fn loose(names: &[String]) -> Vec<String> {
    stage().loose(names)
}

/// Shows the ball and its tail along the way of the user's mouse. If that doesn't work, the mouse still gets there.
pub fn trail(path: Path, style: Style) {
    if style.flies {
        next(Some((path, style, false)));
    }
}

/// Moves Kitesurf's own cursor.
pub fn cursor(path: Path, style: Style) {
    next(Some((path, style, true)));
}

/// Hides Kitesurf's own cursor.
pub fn hide_cursor() {
    next(None);
}

fn next(way: Option<(Path, Style, bool)>) {
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = way;
    if way.is_some() || WINDOWS[0].load(SeqCst) != 0 {
        _ = wake(CURSOR);
    }
}

/// Kitesurf's own windows that would be in the way of a picture. The cursor usually is never in one.
pub fn windows() -> impl Iterator<Item = HWND> {
    let count = if RECORDED.load(SeqCst) { WINDOWS.len() } else { 2 };
    WINDOWS[..count].iter().map(|window| HWND(window.load(SeqCst) as *mut c_void)).filter(|window| !window.is_invalid())
}

fn wake(message: u32) -> Result<(), String> {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if !*started {
        let (ready, is_ready) = channel();
        let spawned = thread::Builder::new().name("drawing".into()).spawn(move || run(|made| _ = ready.send(made)));
        *started = spawned.is_ok() && is_ready.recv_timeout(Duration::from_secs(5)).unwrap_or(false);
    }
    let window = HWND(WINDOWS[0].load(SeqCst) as *mut c_void);
    if *started && unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) }.is_ok() {
        Ok(())
    } else {
        Err("Windows didn't let Kitesurf draw on the screen".into())
    }
}

fn run(ready: impl FnOnce(bool)) {
    let made = unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            lpszClassName: w!("KitesurfDrawing"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let make = |through: WINDOW_EX_STYLE| {
            let style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | through;
            let instance = Some(class.hInstance);
            CreateWindowExW(style, class.lpszClassName, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, instance, None)
        };
        (make(WS_EX_TRANSPARENT), make(WINDOW_EX_STYLE(0)), make(WS_EX_TRANSPARENT).unwrap_or_default())
    };
    let (Ok(drawing), Ok(cross), pointer) = made else { return ready(false) };
    for (place, window) in WINDOWS.iter().zip([drawing, cross, pointer]) {
        place.store(window.0 as isize, SeqCst);
    }
    ready(true);
    let mut show = Show { drawing, cross, surface: None, was_moving: false, hovered: None };
    let mut pointer = Pointer { window: pointer, surface: None, flight: None, is_moving: false };
    let mut has_drawn = false;
    let mut message = MSG::default();
    unsafe {
        loop {
            if show.was_moving || pointer.is_moving {
                let began = Instant::now();
                if show.was_moving {
                    show.tick();
                }
                pointer.tick();
                // Along with the screen, which is smoother than a timer.
                while began.elapsed() < FRAME {
                    if DwmFlush().is_err() {
                        thread::sleep(FRAME);
                    }
                }
                if !PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    continue;
                }
            } else if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                break;
            }
            match message.message {
                CHANGED => {
                    if !std::mem::replace(&mut has_drawn, true) {
                        _ = thread::spawn(prepare);
                    }
                    // Something else may have come to the top since.
                    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    _ = SetWindowPos(drawing, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                    show.was_moving = true;
                }
                CURSOR => pointer.start(*NEXT.lock().unwrap_or_else(PoisonError::into_inner)),
                WM_TIMER => show.tick(),
                WM_LBUTTONUP if message.hwnd == cross => show.erase_hovered(),
                _ => _ = DispatchMessageW(&message),
            }
        }
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

struct Show {
    drawing: HWND,
    cross: HWND,
    surface: Option<Surface>,
    was_moving: bool,
    /// The group the mouse is on.
    hovered: Option<String>,
}

impl Show {
    fn tick(&mut self) {
        let now = now();
        let mut stage = stage();
        let (moving, marks, space) = (stage.is_moving(now), stage.marks(now), stage.space);
        let (reach, groups) = (stage.reach(), stage.groups());
        drop(stage);
        if moving || self.was_moving {
            match reach {
                Some(part) => put(self.drawing, &mut self.surface, &marks, part, space),
                None => unsafe { _ = ShowWindow(self.drawing, SW_HIDE) },
            }
        }
        self.was_moving = moving;
        self.hover(if moving { &[] } else { &groups }, space);
        if !moving {
            // Windows keeps a copy of its own.
            self.surface = None;
        }
        unsafe {
            if marks.is_empty() || moving {
                _ = KillTimer(Some(self.drawing), TICK);
            } else {
                SetTimer(Some(self.drawing), TICK, RESTING, None);
            }
        }
    }

    /// Shows the cross at the corner of the group the mouse is on.
    fn hover(&mut self, groups: &[(String, Bounds)], space: Rect) {
        let mut at = POINT::default();
        unsafe { _ = GetCursorPos(&mut at) };
        let at = Point { x: (at.x - space.left) as f32, y: (at.y - space.top) as f32 };
        let half = (space.height() as f32 / 72.0).max(12.0);
        let corner = |bounds: &Bounds| Point { x: bounds.from.x.max(half), y: bounds.from.y.max(half) };
        let on = |bounds: &Bounds| {
            let corner = corner(bounds);
            bounds.contains(at) || ((at.x - corner.x).abs() <= half + 4.0 && (at.y - corner.y).abs() <= half + 4.0)
        };
        let found = groups.iter().find(|(_, bounds)| on(bounds));
        if found.map(|(name, _)| name) == self.hovered.as_ref() {
            return;
        }
        self.hovered = found.map(|(name, _)| name.clone());
        let Some((_, bounds)) = found else {
            unsafe { _ = ShowWindow(self.cross, SW_HIDE) };
            return;
        };
        let (middle, arm) = (corner(bounds), half * 0.34);
        let mark = |kind: Kind, points: Vec<Point>, fill, size| {
            let shape = Shape { name: String::new(), kind, points, angle: 0.0, color: [0.96, 0.96, 0.96, 1.0], fill, size };
            Mark { shape, drawn: 1.0, solid: 1.0 }
        };
        let off = |x: f32, y: f32| Point { x: middle.x + x, y: middle.y + y };
        let edge = half - 3.0;
        let marks = [
            mark(Kind::Oval, vec![off(-edge, -edge), off(edge, edge)], Some([0.0, 0.0, 0.0, 1.0]), 1.5),
            mark(Kind::Line, vec![off(-arm, -arm), off(arm, arm)], None, 2.0),
            mark(Kind::Line, vec![off(arm, -arm), off(-arm, arm)], None, 2.0),
        ];
        let (left, top) = ((middle.x - half) as i32, (middle.y - half) as i32);
        let part = Rect { left, top, right: left + (half * 2.0) as i32, bottom: top + (half * 2.0) as i32 };
        put(self.cross, &mut None, &marks, part, space);
    }

    fn erase_hovered(&mut self) {
        if let Some(group) = self.hovered.take() {
            unsafe { _ = ShowWindow(self.cross, SW_HIDE) };
            _ = change(&Change::Erase(group));
        }
    }
}

/// Paints part of the monitor and shows it in the window, which moves there.
fn put(window: HWND, surface: &mut Option<Surface>, marks: &[Mark], part: Rect, space: Rect) {
    let (width, height) = (part.width(), part.height());
    if surface.as_ref().is_none_or(|surface| (surface.width, surface.height) != (width, height)) {
        *surface = None; // Frees the old one first.
        *surface = Surface::new(width, height);
    }
    let Some(surface) = surface else { return };
    paint(marks, part, surface.pixels());
    present(window, surface, POINT { x: space.left + part.left, y: space.top + part.top });
}

fn blend(solid: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: solid,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    }
}

/// Shows what was painted, with the window's corner at `place`.
fn present(window: HWND, surface: &Surface, place: POINT) {
    let (size, from, blend) = (SIZE { cx: surface.width, cy: surface.height }, POINT::default(), blend(255));
    unsafe {
        let source = Some(surface.memory);
        _ = UpdateLayeredWindow(
            window,
            None,
            Some(&place),
            Some(&size),
            source,
            Some(&from),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        if !IsWindowVisible(window).as_bool() {
            _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
    }
}

/// The cursor on its way, in a window only as large as its tail.
struct Pointer {
    window: HWND,
    surface: Option<Surface>,
    flight: Option<Flight>,
    is_moving: bool,
}

impl Pointer {
    fn start(&mut self, way: Option<(Path, Style, bool)>) {
        let Some((path, style, own)) = way else { return self.hide() };
        let large = monitors::at(path.at(1.0)).percent as f32 / 100.0;
        self.flight = Some(Flight::new(path, style, own, large, self.flight.as_ref()));
        self.is_moving = true;
        RECORDED.store(style.recorded, SeqCst);
        unsafe {
            let affinity = if style.recorded { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
            _ = SetWindowDisplayAffinity(self.window, affinity);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            _ = SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        }
        self.tick();
    }

    fn hide(&mut self) {
        (self.surface, self.flight, self.is_moving) = (None, None, false);
        unsafe { _ = ShowWindow(self.window, SW_HIDE) };
    }

    fn tick(&mut self) {
        let Some(flight) = self.flight.as_mut().filter(|_| self.is_moving) else { return };
        let (look, is_over) = flight.look(Instant::now());
        if is_over && !flight.own {
            return self.hide();
        }
        let (part, side) = (flight.part(&look), flight.room());
        if self.surface.as_ref().is_none_or(|surface| surface.width != side) {
            self.surface = Surface::new(side, side);
        }
        if let Some(surface) = &mut self.surface {
            flight.paint(&look, part, surface.pixels());
            present(self.window, surface, POINT { x: part.left, y: part.top });
        }
        if is_over {
            // Windows keeps a copy of its own.
            (self.surface, self.is_moving) = (None, false);
        }
    }
}

/// Memory that Windows can show.
struct Surface {
    memory: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Option<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits: *mut c_void = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let memory = CreateCompatibleDC(None);
            SelectObject(memory, bitmap.into());
            Some(Self { memory, bitmap, bits: bits.cast(), width, height })
        }
    }

    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.width * self.height * 4) as usize) }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            _ = DeleteDC(self.memory);
            _ = DeleteObject(self.bitmap.into());
        }
    }
}
