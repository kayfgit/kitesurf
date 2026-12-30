//! The box. It has a thread of its own, started the first time it opens, and the window only exists while
//! it's on the screen.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::SeqCst;
use std::thread;
use std::time::Duration;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::platform::windows::WindowAttributesExtWindows;
use slint::{ComponentHandle, PhysicalPosition, Timer};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SetForegroundWindow,
    SetWindowLongPtrW, WS_EX_NOACTIVATE,
};

use kitesurf::action::Chord;
use kitesurf::runner::Outcome;
use kitesurf::settings::{Place, Settings};
use kitesurf::win::guard::{self, STOP};
use kitesurf::win::windows_list;

use crate::worker;

slint::include_modules!();

const LOOK_AGAIN: Duration = Duration::from_millis(500);

struct Open {
    view: KitesurfBox,
    /// The window the user was in, which gets the keyboard back.
    before: Option<HWND>,
    closing: Timer,
    place: Place,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn current() -> Option<Rc<Open>> {
    CURRENT.with_borrow(Clone::clone)
}

/// The shortcut: stops while working, closes the box if it has the keyboard, and opens it otherwise.
pub fn toggle() {
    if worker::is_busy() {
        STOP.store(true, SeqCst);
        return;
    }
    let before = unsafe { GetForegroundWindow() }.0 as isize;
    in_ui(move || {
        let has_keyboard = current().is_some_and(|open| open.native() == Some(HWND(before as *mut _)));
        if has_keyboard { close() } else { show(None) }
    });
}

pub fn open() {
    in_ui(|| show(None));
}

/// Opens the box with something the user has to know.
pub fn tell(problem: String) {
    in_ui(move || show(Some(problem)));
}

pub fn working(status: String) {
    with(move |open| {
        open.view.set_status(status.into());
        open.view.set_mode(Mode::Working);
    });
}

pub fn ask(what: String, why: String) {
    with(move |open| {
        open.view.set_status(format!("{what}?").into());
        open.view.set_reason(format!("It {why}.").into());
        open.view.set_mode(Mode::Asking);
    });
}

pub fn finish(outcome: Outcome) {
    with(move |open| {
        let asks = matches!(outcome, Outcome::Question(_));
        let (text, mode, leave) = match outcome {
            Outcome::Done(text) if text.is_empty() => ("Done".into(), Mode::Finished, true),
            Outcome::Done(text) => (text, Mode::Finished, true),
            Outcome::Question(text) => (text, Mode::Finished, false),
            Outcome::Stopped => ("Stopped".into(), Mode::Finished, true),
            Outcome::Failed(reason) => (reason, Mode::Failed, false),
        };
        open.view.set_status(text.into());
        open.view.set_mode(mode);
        // Clicking the box may give it the keyboard again.
        open.take_keyboard(true);
        let settings = Settings::load();
        if asks && settings.box_focus && !guard::in_use() {
            // So that the answer can be typed right away. Someone typing elsewhere isn't interrupted.
            bring_to_front(open.clone(), 0);
        }
        // How long a good result stays on the screen if nobody touches the box.
        let show_result = Duration::from_secs(settings.box_seconds.into());
        if leave && !show_result.is_zero() {
            let mut unused = Duration::ZERO;
            open.closing.start(slint::TimerMode::Repeated, LOOK_AGAIN, move || {
                let in_use = worker::is_busy() || current().is_some_and(|open| open.is_in_use());
                unused = if in_use { Duration::ZERO } else { unused + LOOK_AGAIN };
                if unused >= show_result {
                    close();
                }
            });
        }
    });
}

fn with(action: impl FnOnce(&Rc<Open>) + Send + 'static) {
    in_ui(move || {
        if let Some(open) = current() {
            action(&open);
        }
    });
}

/// Runs something on the box's thread, starting that first if needed.
fn in_ui(action: impl FnOnce() + Send + 'static) {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let (ready, is_ready) = std::sync::mpsc::channel();
        let run = move || {
            let selected = slint::BackendSelector::new()
                .backend_name("winit".into())
                .renderer_name("software".into())
                .with_winit_window_attributes_hook(|window| window.with_skip_taskbar(true).with_undecorated_shadow(true))
                .select();
            _ = ready.send(selected.is_ok());
            _ = slint::run_event_loop_until_quit();
        };
        if thread::Builder::new().name("box".into()).spawn(run).is_ok() {
            _ = is_ready.recv_timeout(Duration::from_secs(5));
        }
    });
    _ = slint::invoke_from_event_loop(action);
}

fn show(problem: Option<String>) {
    let front = windows_list::front();
    let open = match current() {
        Some(open) => open,
        None => match create(front) {
            Ok(open) => open,
            Err(_) => return,
        },
    };
    if let Some(problem) = problem {
        open.view.set_status(problem.into());
        open.view.set_mode(Mode::Failed);
    }
    open.closing.stop();
    bring_to_front(open, 0);
    worker::prepare();
}

/// The real window only exists some time after it's asked for, so this keeps trying.
fn bring_to_front(open: Rc<Open>, tries: u32) {
    const MOST_TRIES: u32 = 60;
    Timer::single_shot(Duration::from_millis(if tries == 0 { 0 } else { 15 }), move || {
        if !current().is_some_and(|current| Rc::ptr_eq(&current, &open)) {
            return; // Closed in the meantime.
        }
        let in_front = open.native().is_some_and(|window| {
            open.style_frame();
            unsafe {
                _ = SetForegroundWindow(window);
                IsWindowVisible(window).as_bool() && GetForegroundWindow() == window
            }
        });
        if in_front {
            open.view.invoke_focus_input();
        } else if tries < MOST_TRIES {
            bring_to_front(open, tries + 1);
        }
    });
}

fn create(before: Option<HWND>) -> Result<Rc<Open>, slint::PlatformError> {
    let settings = Settings::load();
    let open = Rc::new(Open { view: KitesurfBox::new()?, before, closing: Timer::default(), place: settings.box_place });
    let hotkey = Chord::parse(&settings.hotkey).map_or(String::new(), Chord::name);
    open.view.set_hotkey(hotkey.into());
    open.view.on_dismiss(close);
    open.view.on_stop(|| STOP.store(true, SeqCst));
    open.view.on_answer(guard::answer);
    // After the layout is done, or it would still have the old size.
    open.view.on_resized(|| Timer::single_shot(Duration::ZERO, || _ = current().map(|open| open.place())));
    open.view.on_submit(|request| {
        if let Some(open) = current() {
            open.submit(request.trim());
        }
    });
    open.place();
    CURRENT.set(Some(open.clone()));
    open.view.show()?;
    Ok(open)
}

/// Frees the window, once whatever is running now is done with it.
fn close() {
    Timer::single_shot(Duration::ZERO, || {
        if let Some(open) = CURRENT.take() {
            _ = open.view.hide();
        }
    });
}

impl Open {
    fn submit(&self, request: &str) {
        if request.is_empty() || worker::is_busy() {
            return;
        }
        self.closing.stop();
        self.view.set_request(request.into());
        self.view.set_typed("".into());
        self.view.set_status("Reading the screen".into());
        self.view.set_mode(Mode::Working);
        // From here on the box may not take the keyboard from the app Claude is typing in, not even when
        // it's clicked.
        self.take_keyboard(false);
        if let Some(window) = windows_list::front().or(self.before.filter(|before| !windows_list::is_minimized(*before))) {
            windows_list::bring_to_front(window);
        }
        worker::run(request.into(), self.native());
    }

    /// Being typed in, or under the mouse.
    fn is_in_use(&self) -> bool {
        let Some(window) = self.native() else { return false };
        let (mut at, mut area) = (POINT::default(), RECT::default());
        unsafe {
            _ = GetCursorPos(&mut at);
            _ = GetWindowRect(window, &mut area);
            let is_under_mouse = (area.left..area.right).contains(&at.x) && (area.top..area.bottom).contains(&at.y);
            is_under_mouse || GetForegroundWindow() == window || !self.view.get_typed().is_empty()
        }
    }

    fn native(&self) -> Option<HWND> {
        match self.view.window().window_handle().window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut c_void)),
            _ => None,
        }
    }

    fn take_keyboard(&self, may: bool) {
        let Some(window) = self.native() else { return };
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let never = WS_EX_NOACTIVATE.0 as isize;
            SetWindowLongPtrW(window, GWL_EXSTYLE, if may { style & !never } else { style | never });
        }
    }

    /// Where the settings say, usually just above the taskbar, on the monitor the mouse was on when it opened.
    fn place(&self) {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut dpi_y, mut at) = (96, 96, POINT::default());
        unsafe {
            _ = GetCursorPos(&mut at);
            let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            _ = GetMonitorInfoW(monitor, &mut info);
            _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        }
        const WIDTH: f32 = 560.0;
        const GAP: f32 = 24.0;
        let scale = dpi as f32 / 96.0;
        let area = info.rcWork;
        let left = area.left + ((area.right - area.left) - (WIDTH * scale) as i32) / 2;
        let (height, gap) = ((self.view.get_content_height() * scale) as i32, (GAP * scale) as i32);
        let top = match self.place {
            Place::Top => area.top + gap,
            Place::Middle => area.top + (area.bottom - area.top - height) / 2,
            Place::Bottom => area.bottom - height - gap,
        };
        self.view.window().set_position(PhysicalPosition::new(left, top));
    }

    fn style_frame(&self) {
        let Some(window) = self.native() else { return };
        let (line, corners) = (COLORREF(0x33_3333), DWMWCP_ROUND);
        unsafe {
            let size = size_of::<u32>() as u32;
            _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), size);
            _ = DwmSetWindowAttribute(window, DWMWA_BORDER_COLOR, (&raw const line).cast(), size);
        }
    }
}
