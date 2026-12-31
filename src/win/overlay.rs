//! What's shown over everything else: the drawings, and the cursor. Their windows are only as large as they have to
//! be, share a thread of their own, and only work while something moves.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::monitors;
use super::paint::prepare;
use super::surface::{Surface, present};
use super::touch::{self, PICKED, Show};
use crate::ink::{Change, Clock, Draft, Stage};
use crate::screen::{Picture, Rect};
use crate::trail::{Flight, Path, Style};

static STAGE: LazyLock<Mutex<Stage>> = LazyLock::new(Mutex::default);
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
static CLOCK: LazyLock<Mutex<Clock>> = LazyLock::new(|| {
    let mut clock = Clock::default();
    clock.set_speed(100, real_now());
    Mutex::new(clock)
});
/// The drawings, the frame around the one under the mouse, and the cursor with its tail.
static WINDOWS: [AtomicIsize; 3] = [const { AtomicIsize::new(0) }; 3];
/// Where the cursor goes next: the way, how it looks, and whether it's Kitesurf's own. None hides it.
static NEXT: Mutex<Option<(Path, Style, bool)>> = Mutex::new(None);
/// Where Kitesurf's own cursor stands or is on its way to, also while it's put away.
static CURSOR_AT: Mutex<Option<((i32, i32), Style)>> = Mutex::new(None);
/// Whether pictures of the screen have the cursor in them.
static RECORDED: AtomicBool = AtomicBool::new(false);

const CHANGED: u32 = WM_APP + 1;
const CURSOR: u32 = WM_APP + 2;
/// While something moves: about 60 times a second, also on faster screens.
const FRAME: Duration = Duration::from_millis(12);

pub(super) fn stage() -> MutexGuard<'static, Stage> {
    STAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn real_now() -> f64 {
    BEGAN.elapsed().as_secs_f64()
}

fn clock() -> MutexGuard<'static, Clock> {
    CLOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// By the clock of the drawings.
pub(super) fn now() -> f64 {
    clock().now(real_now())
}

/// How fast drawings are drawn, change and disappear, in percent. 0 is without any animation.
pub fn set_speed(percent: u32) {
    clock().set_speed(percent, real_now());
}

/// Whether the user can move the drawings, or clicks go through them.
pub fn set_touchable(can: bool) {
    touch::set_touchable(can);
    apply_through();
}

/// While this exists, clicks go through the drawings: they're Claude's, and meant for the app below.
pub struct Through(());

impl Through {
    pub fn start() -> Self {
        touch::claude_clicks(true);
        apply_through();
        Self(())
    }
}

impl Drop for Through {
    fn drop(&mut self) {
        touch::claude_clicks(false);
        apply_through();
    }
}

fn apply_through() {
    let [drawing, frame, _] = WINDOWS.each_ref().map(|window| HWND(window.load(SeqCst) as *mut c_void));
    touch::set_through(drawing, frame);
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
    *cursor_place() = Some((path.at(1.0), style));
    next(Some((path, style, true)));
}

fn cursor_place() -> MutexGuard<'static, Option<((i32, i32), Style)>> {
    CURSOR_AT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Where Kitesurf's own cursor is, if it has been anywhere.
pub fn cursor_at() -> Option<(i32, i32)> {
    cursor_place().map(|(at, _)| at)
}

/// Kitesurf goes on from here, after it used the user's mouse.
pub fn leave_cursor_at(at: (i32, i32), style: Style) {
    *cursor_place() = Some((at, style));
}

/// Hides Kitesurf's own cursor until it's brought back.
pub fn put_cursor_away() {
    next(None);
}

/// Shows it again where it was, if it was anywhere.
pub fn bring_cursor_back() {
    let place = *cursor_place();
    if let Some((at, style)) = place {
        // That monitor may be gone.
        let area = monitors::at(at).area;
        let at = (at.0.clamp(area.left, area.right - 1), at.1.clamp(area.top, area.bottom - 1));
        next(Some((Path::new(at, at, Duration::ZERO), style, true)));
    }
}

/// Hides it for good. The next one comes out of the box again.
pub fn forget_cursor() {
    *cursor_place() = None;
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
            style: CS_DBLCLKS,
            lpfnWndProc: Some(on_message),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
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
    let (Ok(drawing), Ok(frame), pointer) = made else { return ready(false) };
    touch::set_through(drawing, frame);
    for (place, window) in WINDOWS.iter().zip([drawing, frame, pointer]) {
        place.store(window.0 as isize, SeqCst);
    }
    ready(true);
    let mut show = Show::new(drawing, frame);
    let mut pointer = Pointer { window: pointer, surface: None, flight: None, is_moving: false, recorded: None };
    let mut has_drawn = false;
    let mut message = MSG::default();
    unsafe {
        loop {
            if show.is_moving || pointer.is_moving {
                let began = Instant::now();
                if show.is_moving {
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
                    touch::raise(drawing);
                    show.is_moving = true;
                }
                CURSOR => pointer.start(*NEXT.lock().unwrap_or_else(PoisonError::into_inner)),
                PICKED => show.picked(message.wParam.0),
                WM_TIMER => show.watch(false),
                _ if show.on_mouse(&message) => {}
                _ => _ = DispatchMessageW(&message),
            }
        }
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        // It depends on what's under the mouse, and is set when that moves.
        WM_SETCURSOR => LRESULT(1),
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// The cursor on its way, in a window only as large as its tail.
struct Pointer {
    window: HWND,
    surface: Option<Surface>,
    flight: Option<Flight>,
    is_moving: bool,
    /// Whether Windows was told to have it in pictures of the screen. None before the first time.
    recorded: Option<bool>,
}

impl Pointer {
    fn start(&mut self, way: Option<(Path, Style, bool)>) {
        let Some((path, style, own)) = way else { return self.hide() };
        let large = monitors::at(path.at(1.0)).percent as f32 / 100.0;
        let flight = Flight::new(path, style, own, large, self.flight.as_ref());
        if self.recorded != Some(style.recorded) {
            // While it's on the screen, a picture could still get it.
            self.hide();
            let affinity = if style.recorded { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
            // If it doesn't work, the next flight tries again.
            self.recorded = unsafe { SetWindowDisplayAffinity(self.window, affinity) }.is_ok().then_some(style.recorded);
            RECORDED.store(style.recorded, SeqCst);
        }
        self.flight = Some(flight);
        self.is_moving = true;
        unsafe {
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
