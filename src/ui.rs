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

use crate::{settings_window, worker};

slint::include_modules!();

const LOOK_AGAIN: Duration = Duration::from_millis(500);

struct Open {
    view: KitesurfBox,
    /// The window the user was in, which gets the keyboard back.
    before: Option<HWND>,
    closing: Timer,
    place: Place,
    /// How wide it should be, if there's room.
    width: f32,
    /// 1 is the normal size.
    size: f32,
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
pub fn in_ui(action: impl FnOnce() + Send + 'static) {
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
    let size = settings.box_size as f32 / 100.0;
    let open = Rc::new(Open {
        view: KitesurfBox::new()?,
        before,
        closing: Timer::default(),
        place: settings.box_place,
        width: settings.box_width as f32 * size,
        size,
    });
    open.view.global::<Theme>().set_unit(size);
    let hotkey = Chord::parse(&settings.hotkey).map_or(String::new(), Chord::name);
    open.view.set_hotkey(hotkey.into());
    open.view.on_dismiss(close);
    open.view.on_open_settings(|| {
        settings_window::open();
        close();
    });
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

/// The window itself, once there is one.
pub fn native(window: &slint::Window) -> Option<HWND> {
    match window.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

/// The room on the monitor the mouse is on, and how much larger than usual things are there.
pub fn monitor() -> (RECT, f32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y, mut at) = (96, 96, POINT::default());
    unsafe {
        _ = GetCursorPos(&mut at);
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        _ = GetMonitorInfoW(monitor, &mut info);
        _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    (info.rcWork, dpi as f32 / 96.0)
}

/// Between the box and the edge of the screen.
const GAP: f32 = 24.0;

/// The width that was asked for, or what a small screen has room for.
fn fitting(width: f32, room: i32, scale: f32) -> f32 {
    width.min(room as f32 / scale - 2.0 * GAP)
}

/// Where the box goes. One that's too tall keeps its top on the screen.
pub fn corner(place: Place, area: RECT, (width, height): (i32, i32), gap: i32) -> (i32, i32) {
    let top = match place {
        Place::Top => area.top + gap,
        Place::Middle => area.top + (area.bottom - area.top - height) / 2,
        Place::Bottom => area.bottom - height - gap,
    };
    (area.left + (area.right - area.left - width) / 2, top.max(area.top))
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
        native(self.view.window())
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
        let (area, scale) = monitor();
        // Before the height, which depends on it.
        let width = fitting(self.width, area.right - area.left, scale);
        self.view.set_box_width(width);
        let size = ((width * scale) as i32, (self.view.get_content_height() * scale) as i32);
        let (left, top) = corner(self.place, area, size, (GAP * self.size * scale) as i32);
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

/// Draws windows into memory, for tests and for the pictures in the README.
#[cfg(test)]
pub mod drawn {
    use std::rc::Rc;

    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter, WindowEvent};
    use slint::{PhysicalSize, PlatformError, Rgb8Pixel, SharedPixelBuffer};

    pub type Picture = SharedPixelBuffer<Rgb8Pixel>;

    pub struct NoScreen(pub Rc<MinimalSoftwareWindow>);

    impl Platform for NoScreen {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
            Ok(self.0.clone())
        }
    }

    impl NoScreen {
        /// Each test has a thread of its own, and so a screen of its own.
        pub fn start() -> Self {
            let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
            slint::platform::set_platform(Box::new(Self(window.clone()))).unwrap();
            Self(window)
        }

        pub fn picture(&self, width: u32, height: u32) -> Picture {
            let scale_factor = if sharp() { 2.0 } else { 1.0 };
            self.0.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
            let area = PhysicalSize::new((width as f32 * scale_factor) as u32, (height as f32 * scale_factor) as u32);
            self.0.set_size(area);
            slint::platform::update_timers_and_animations();
            let mut pixels = SharedPixelBuffer::new(area.width, area.height);
            self.0.request_redraw();
            self.0.draw_if_needed(|renderer| _ = renderer.render(pixels.make_mut_slice(), area.width as usize));
            pixels
        }
    }

    /// With `KITESURF_PICTURES` set to a folder, pictures are twice as sharp and kept there.
    fn sharp() -> bool {
        std::env::var_os("KITESURF_PICTURES").is_some()
    }

    pub fn save(picture: &Picture, name: &str) {
        if let Some(folder) = std::env::var_os("KITESURF_PICTURES") {
            let mut file = format!("P6 {} {} 255\n", picture.width(), picture.height()).into_bytes();
            file.extend(picture.as_slice().iter().flat_map(|pixel| [pixel.r, pixel.g, pixel.b]));
            std::fs::write(std::path::Path::new(&folder).join(format!("{name}.ppm")), file).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::drawn::{NoScreen, Picture, save};
    use super::*;

    /// The box as a picture.
    fn picture(screen: &NoScreen, view: &KitesurfBox, size: f32, width: f32) -> Picture {
        view.global::<Theme>().set_unit(size);
        view.set_box_width(width * size);
        screen.picture((width * size) as u32, view.get_content_height().ceil() as u32)
    }

    #[test]
    fn the_whole_box_grows_with_its_text() {
        let screen = NoScreen::start();
        let view = KitesurfBox::new().unwrap();
        view.set_request("send tuts a message".into());
        view.set_status("Click \"Send\"?".into());
        view.set_reason("It sends something.".into());
        view.set_hotkey("Alt+W".into());
        view.set_mode(Mode::Asking);
        view.show().unwrap();
        // Where the first and last bright pixels are, from the left and from the top.
        let bright = |picture: &Picture| {
            let wide = picture.width() as usize;
            let lit = picture.as_slice().iter().enumerate().filter(|(_, pixel)| pixel.r > 200 && pixel.b > 200);
            let places: Vec<_> = lit.map(|(at, _)| (at % wide, at / wide)).collect();
            (places.iter().map(|at| at.0).max().unwrap() as f32, places.iter().map(|at| at.1).max().unwrap() as f32)
        };
        let [normal, large, wide] =
            [(1.0, 560.0), (2.0, 560.0), (1.0, 900.0)].map(|(size, width)| picture(&screen, &view, size, width));
        for (name, picture) in [("box-normal", &normal), ("box-large", &large), ("box-wide", &wide)] {
            save(picture, name);
        }
        // Letters don't grow by exactly the same as everything else.
        assert!((large.height() as f32 / normal.height() as f32 - 2.0).abs() < 0.1);
        let (small, big) = (bright(&normal), bright(&large));
        assert!((big.0 / small.0 - 2.0).abs() < 0.1 && (big.1 / small.1 - 2.0).abs() < 0.1, "{small:?} {big:?}");
        assert_eq!((wide.width() * 560, wide.height()), (normal.width() * 900, normal.height()), "wider, but no larger");
    }

    #[test]
    fn the_box_stays_on_the_screen() {
        let area = RECT { left: 100, top: 0, right: 2020, bottom: 1040 };
        assert_eq!(corner(Place::Bottom, area, (560, 100), 24), (780, 916));
        assert_eq!(corner(Place::Top, area, (560, 100), 24), (780, 24));
        assert_eq!(corner(Place::Middle, area, (560, 100), 24), (780, 470));
        assert_eq!(corner(Place::Bottom, area, (560, 1200), 24).1, 0, "too tall");
        assert_eq!(fitting(560.0, 1920, 1.0), 560.0);
        assert_eq!(fitting(6000.0, 1920, 1.5), 1232.0);
    }
}
