//! The see-through window that shows drawings over everything else. Clicks go through it. It's only as large
//! as the drawing, has a thread of its own, and only works while something moves.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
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

use super::paint::{paint, prepare};
use crate::ink::{Bounds, Change, Draft, Kind, Mark, Point, Shape, Stage};
use crate::screen::{Picture, Rect};

static STAGE: LazyLock<Mutex<Stage>> = LazyLock::new(Mutex::default);
static BEGAN: LazyLock<Instant> = LazyLock::new(Instant::now);
/// The drawing, and the little cross that erases it.
static WINDOWS: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];

const CHANGED: u32 = WM_APP + 1;
const TICK: usize = 1;
/// How often the mouse is looked at while nothing moves, in milliseconds.
const RESTING: u32 = 150;
/// While something moves: about 60 times a second, also on faster screens.
const FRAME: Duration = Duration::from_millis(12);

fn stage() -> MutexGuard<'static, Stage> {
    STAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> f64 {
    BEGAN.elapsed().as_secs_f64()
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
    wake()
}

pub fn change(change: &Change) -> Result<(), String> {
    stage().apply(change, now())?;
    wake()
}

pub fn loose(names: &[String]) -> Vec<String> {
    stage().loose(names)
}

/// Kitesurf's own windows that would be in the way of a picture.
pub fn windows() -> impl Iterator<Item = HWND> {
    WINDOWS.iter().map(|window| HWND(window.load(SeqCst) as *mut c_void)).filter(|window| !window.is_invalid())
}

fn wake() -> Result<(), String> {
    static STARTED: Mutex<bool> = Mutex::new(false);
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if !*started {
        let (ready, is_ready) = channel();
        let spawned = thread::Builder::new().name("drawing".into()).spawn(move || run(|made| _ = ready.send(made)));
        *started = spawned.is_ok() && is_ready.recv_timeout(Duration::from_secs(5)).unwrap_or(false);
    }
    let window = HWND(WINDOWS[0].load(SeqCst) as *mut c_void);
    if *started && unsafe { PostMessageW(Some(window), CHANGED, WPARAM(0), LPARAM(0)) }.is_ok() {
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
        (make(WS_EX_TRANSPARENT), make(WINDOW_EX_STYLE(0)))
    };
    let (Ok(drawing), Ok(cross)) = made else { return ready(false) };
    WINDOWS[0].store(drawing.0 as isize, SeqCst);
    WINDOWS[1].store(cross.0 as isize, SeqCst);
    ready(true);
    _ = thread::spawn(prepare);
    let mut show = Show { drawing, cross, surface: None, was_moving: false, hovered: None };
    let mut message = MSG::default();
    unsafe {
        loop {
            if show.was_moving {
                let began = Instant::now();
                show.tick();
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
                    // Something else may have come to the top since.
                    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                    _ = SetWindowPos(drawing, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                    show.was_moving = true;
                }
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
    let place = POINT { x: space.left + part.left, y: space.top + part.top };
    let (size, from) = (SIZE { cx: width, cy: height }, POINT::default());
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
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
