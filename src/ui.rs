//! The box. It has a thread of its own, started the first time it opens, and the window only exists while
//! it's on the screen.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::SeqCst;
use std::thread;
use std::time::{Duration, Instant};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::platform::windows::{WindowAttributesExtWindows, WindowExtWindows};
use slint::{ComponentHandle, ModelRc, PhysicalPosition, Timer, VecModel, Weak};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_COLOR_NONE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SetForegroundWindow,
    SetWindowLongPtrW, WS_EX_NOACTIVATE,
};

use kitesurf::commands::{self, Command};
use kitesurf::notes;
use kitesurf::runner::{Check, Outcome};
use kitesurf::settings::{self, Place, Settings};
use kitesurf::steady::Steady;
use kitesurf::win::apps;
use kitesurf::win::guard::{self, STOP};
use kitesurf::win::overlay;
use kitesurf::win::save::save;
use kitesurf::win::windows_list;

use crate::{history_window, settings_window, worker};

slint::include_modules!();

mod look;
use look::dress;

const LOOK_AGAIN: Duration = Duration::from_millis(500);

struct Open {
    view: KitesurfBox,
    /// The window the user was in, which gets the keyboard back.
    before: Option<HWND>,
    closing: Timer,
    settings: RefCell<Settings>,
    /// While it's dragged: where the mouse and the box were at the start.
    held: Cell<Option<(POINT, RECT)>>,
    steady: RefCell<Steady>,
    /// Until the next line may be shown.
    pacing: Timer,
}

/// What the box said last, for when it's opened again.
#[derive(Clone)]
struct Said {
    text: String,
    mode: Mode,
    asks: bool,
    /// When it was last on the screen.
    seen: Instant,
}

impl Said {
    /// None if it's nothing worth reading again.
    fn of(outcome: &Outcome) -> Option<Self> {
        let (text, mode, asks) = match outcome {
            Outcome::Done(text) => (text, Mode::Finished, false),
            Outcome::Question(text) => (text, Mode::Finished, true),
            Outcome::Failed(reason) => (reason, Mode::Failed, false),
            Outcome::Stopped => return None,
        };
        (!text.is_empty()).then(|| Self { text: text.clone(), mode, asks, seen: Instant::now() })
    }

    fn show(&self, view: &KitesurfBox) {
        view.set_status(self.text.as_str().into());
        view.set_has_question(self.asks);
        view.set_mode(self.mode);
    }

    fn is_recent(&self, now: Instant, keeps: u32) -> bool {
        now.saturating_duration_since(self.seen) < Duration::from_secs(keeps.into())
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
    static SAID: RefCell<Option<Said>> = const { RefCell::new(None) };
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
        if has_keyboard {
            overlay::put_cursor_away();
            close();
        } else {
            show(None);
        }
    });
}

pub fn open() {
    in_ui(|| show(None));
}

/// Opens the box with something the user has to know.
pub fn tell(problem: String) {
    in_ui(move || show(Some(problem)));
}

/// Says what's happening. Unless it has to be seen `at_once`, no line goes by too fast to be read.
pub fn working(status: String, at_once: bool) {
    with(move |open| {
        open.view.set_mode(Mode::Working);
        if at_once {
            open.steady.take();
        }
        open.steady.borrow_mut().say(&status);
        open.show_status();
    });
}

/// After a setting has changed, so that an open box shows it.
pub fn refresh() {
    with(|open| {
        open.settings.replace(Settings::load());
        open.dress();
        open.place();
    });
}

/// The place setting for the box after moving it by this much.
pub fn moved(window: HWND, (x, y): (i32, i32)) -> Option<String> {
    let mut now = RECT::default();
    unsafe { GetWindowRect(window, &mut now) }.ok()?;
    let there = RECT { left: now.left + x, right: now.right + x, top: now.top + y, bottom: now.bottom + y };
    Some(spot(there))
}

pub fn ask(check: Check) {
    with(move |open| {
        open.forget_status();
        show_check(&open.view, &check);
        open.view.set_mode(Mode::Asking);
    });
}

fn show_check(view: &KitesurfBox, check: &Check) {
    view.set_status(check.what.as_str().into());
    view.set_reason(check.why.as_str().into());
    view.set_detail(check.text.as_str().into());
    // Its start on one line, for a first look.
    view.set_detail_start(
        check.text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect::<String>().into(),
    );
    view.set_detail_open(false);
}

pub fn finish(outcome: Outcome) {
    let said = Said::of(&outcome);
    in_ui(move || SAID.set(said));
    with(move |open| {
        let asks = matches!(outcome, Outcome::Question(_));
        let (text, mode, leave) = match outcome {
            Outcome::Done(text) if text.is_empty() => ("Done".into(), Mode::Finished, true),
            Outcome::Done(text) => (text, Mode::Finished, true),
            Outcome::Question(text) => (text, Mode::Finished, false),
            Outcome::Stopped => ("Stopped".into(), Mode::Finished, true),
            Outcome::Failed(reason) => (reason, Mode::Failed, false),
        };
        open.forget_status();
        open.view.set_status(text.into());
        open.view.set_has_question(asks);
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
                .with_winit_window_attributes_hook(|window| window.with_skip_taskbar(true))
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
    overlay::bring_cursor_back();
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
    let open = Rc::new(Open {
        view: KitesurfBox::new()?,
        before,
        closing: Timer::default(),
        settings: RefCell::new(Settings::load()),
        held: Cell::default(),
        steady: RefCell::default(),
        pacing: Timer::default(),
    });
    open.dress();
    if let Some(said) =
        SAID.with_borrow(Clone::clone).filter(|said| said.is_recent(Instant::now(), open.settings.borrow().box_keeps))
    {
        said.show(&open.view);
    }
    open.view.on_drag(|what| _ = current().map(|open| open.drag(what)));
    open.view.on_dismiss(close);
    open.view.on_open_settings(|| {
        settings_window::open();
        close();
    });
    open.view.on_retyped(|typed| _ = current().map(|open| open.view.set_hints(hints(&typed))));
    open.view.on_stop(|| STOP.store(true, SeqCst));
    open.view.on_answer(guard::answer);
    open.view.on_resized(|| _ = current().map(|open| open.place_later()));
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
            SAID.with_borrow_mut(|said| _ = said.as_mut().map(|said| said.seen = Instant::now()));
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

/// Brings a window like the settings to the front. The real one only exists some time after it's asked for, so
/// this keeps trying.
pub fn raise<W: ComponentHandle + 'static>(view: Weak<W>) {
    raise_soon(view, 0);
}

fn raise_soon<W: ComponentHandle + 'static>(view: Weak<W>, tries: u32) {
    Timer::single_shot(Duration::from_millis(if tries == 0 { 0 } else { 15 }), move || {
        let Some(open) = view.upgrade() else { return };
        let Some(window) = native(open.window()) else {
            if tries < 60 {
                raise_soon(view, tries + 1);
            }
            return;
        };
        // A black title bar.
        let (dark, black) = (1u32, COLORREF(0));
        let size = size_of::<u32>() as u32;
        unsafe {
            _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size);
            _ = DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR, (&raw const black).cast(), size);
        }
        // The box is left out of the taskbar, and what they all start with is the same.
        open.window().with_winit_window(|window| {
            window.set_skip_taskbar(false);
            window.set_minimized(false);
        });
        unsafe { _ = SetForegroundWindow(window) };
        if unsafe { GetForegroundWindow() } != window {
            windows_list::bring_to_front(window);
        }
    });
}

/// Where such a window opens, on the monitor the mouse is on.
pub fn put_in_the_middle(window: &slint::Window, (width, height): (f32, f32)) {
    let (area, scale) = monitor(None);
    let (left, top) = corner(Place::Middle, area, ((width * scale) as i32, (height * scale) as i32), 0);
    window.set_position(PhysicalPosition::new(left, top));
    let (room, most) = ((area.right - area.left) as f32 / scale, (area.bottom - area.top) as f32 / scale - 40.0);
    if width > room || height > most {
        window.set_size(slint::LogicalSize::new(width.min(room), height.min(most)));
    }
}

/// The room on the monitor at this point, or on the one the mouse is on, and how much larger than usual things
/// are there.
pub fn monitor(at: Option<(i32, i32)>) -> (RECT, f32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let (mut dpi, mut dpi_y, mut mouse) = (96, 96, POINT::default());
    unsafe {
        _ = GetCursorPos(&mut mouse);
        let at = at.map_or(mouse, |(x, y)| POINT { x, y });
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

/// Where the box goes. It never leaves the screen, and one that's too tall keeps its top there.
pub fn corner(place: Place, area: RECT, (width, height): (i32, i32), gap: i32) -> (i32, i32) {
    let top = match place {
        Place::Top => area.top + gap,
        Place::Middle => area.top + (area.bottom - area.top - height) / 2,
        Place::Bottom => area.bottom - height - gap,
        Place::At(_, y) if y < (area.top + area.bottom) / 2 => y,
        Place::At(_, y) => y - height,
    };
    let middle = if let Place::At(x, _) = place { x } else { (area.left + area.right) / 2 };
    let inside = |at: i32, least: i32, most: i32| at.min(most).max(least);
    (inside(middle - width / 2, area.left, area.right - width), inside(top, area.top, area.bottom - height))
}

/// The place setting that puts the box right here, as far as that's on the screen.
fn spot(there: RECT) -> String {
    let middle = ((there.left + there.right) / 2, (there.top + there.bottom) / 2);
    let Place::At(x, y) = edge(there, monitor(Some(middle)).0) else { return String::new() };
    format!("{x},{y}")
}

/// The edge that's closer to the edge of the screen, because the box grows and shrinks at the other one.
fn edge(there: RECT, area: RECT) -> Place {
    let (width, height) = (there.right - there.left, there.bottom - there.top);
    let left = there.left.min(area.right - width).max(area.left);
    let top = there.top.min(area.bottom - height).max(area.top);
    let is_low = top + height / 2 >= (area.top + area.bottom) / 2;
    // The last line of a screen, not the first of one below it.
    Place::At(left + width / 2, if is_low { (top + height).min(area.bottom - 1) } else { top })
}

/// The commands to show under what's typed.
fn hints(typed: &str) -> ModelRc<Hint> {
    let hints = commands::starting_with(typed).into_iter();
    ModelRc::new(VecModel::from_iter(hints.map(|(_, name, about)| Hint { name: name.into(), about: about.into() })))
}

impl Open {
    fn submit(&self, request: &str) {
        if request.is_empty() || worker::is_busy() {
            return;
        }
        match commands::starting_with(request)[..] {
            [] => {}
            [(command, ..)] => {
                match command {
                    Command::History => history_window::open(),
                    Command::Notes => {
                        // In whatever the user opens text files with.
                        let opened = settings::notes().ok_or_else(String::new).and_then(|path| {
                            notes::start(&path)?;
                            apps::run(&path.to_string_lossy())
                        });
                        if let Err(problem) = opened {
                            return kitesurf::note!("problem", "the notes don't open: {problem}");
                        }
                    }
                    Command::Settings => settings_window::open(),
                }
                return close();
            }
            // Only the start of several. Claude couldn't do anything with it either.
            _ => return,
        }
        self.closing.stop();
        self.view.set_typed("".into());
        self.forget_status();
        self.steady.borrow_mut().say("Thinking");
        self.show_status();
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

    /// Shows the next line now, or as soon as the one before was there for long enough.
    fn show_status(&self) {
        let next = self.steady.borrow_mut().take(Instant::now());
        if let Some(line) = next {
            self.view.set_status(line.into());
        } else if let Some(wait) = self.steady.borrow().wait(Instant::now()) {
            self.pacing.start(slint::TimerMode::SingleShot, wait, || _ = current().map(|open| open.show_status()));
        }
    }

    fn forget_status(&self) {
        self.pacing.stop();
        self.steady.take();
    }

    /// Gives the box the look from the settings.
    fn dress(&self) {
        let settings = self.settings.borrow();
        dress(&self.view, &settings);
        self.place_later();
    }

    /// After the layout is done, or it would still have the old size.
    fn place_later(&self) {
        Timer::single_shot(Duration::ZERO, || _ = current().map(|open| open.place()));
    }

    /// Where the settings say, usually just above the taskbar, on the monitor the mouse was on when it opened.
    fn place(&self) {
        if self.held.get().is_some() {
            return; // The user is just putting it somewhere.
        }
        let settings = self.settings.borrow();
        let at = if let Place::At(x, y) = settings.box_place { Some((x, y)) } else { None };
        let (area, scale) = monitor(at);
        let larger = settings.box_size as f32 / 100.0;
        // Before the height, which depends on it.
        let width = fitting(settings.box_width as f32 * larger, area.right - area.left, scale);
        self.view.set_box_width(width);
        let size = ((width * scale) as i32, (self.view.get_content_height() * scale) as i32);
        let (left, top) = corner(settings.box_place, area, size, (GAP * larger * scale) as i32);
        self.view.window().set_position(PhysicalPosition::new(left, top));
    }

    /// Follows the mouse, and stays where it's let go.
    fn drag(&self, what: Drag) {
        let (mut mouse, mut now) = (POINT::default(), RECT::default());
        let Some(window) = self.native() else { return };
        unsafe {
            _ = GetCursorPos(&mut mouse);
            _ = GetWindowRect(window, &mut now);
        }
        if what == Drag::Start {
            self.held.set(Some((mouse, now)));
            return;
        }
        let Some((from, first)) = self.held.get() else { return };
        self.view.window().set_position(PhysicalPosition::new(first.left + mouse.x - from.x, first.top + mouse.y - from.y));
        if what == Drag::End {
            self.held.set(None);
            unsafe { _ = GetWindowRect(window, &mut now) };
            // A click isn't a drag.
            if (now.left - first.left).abs().max((now.top - first.top).abs()) > 2 {
                _ = save("box_place", &spot(now));
                self.settings.replace(Settings::load());
            }
            self.place_later();
        }
    }

    fn style_frame(&self) {
        let Some(window) = self.native() else { return };
        // The box draws its own border and corners.
        let (line, corners) = (DWMWA_COLOR_NONE, DWMWCP_DONOTROUND);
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

    use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
    use slint::platform::{Platform, WindowAdapter, WindowEvent};
    use slint::{PhysicalSize, PlatformError};

    pub struct Picture {
        pub width: usize,
        pub height: usize,
        pub pixels: Vec<PremultipliedRgbaColor>,
    }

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
            let (width, height) = (area.width as usize, area.height as usize);
            let mut pixels = vec![PremultipliedRgbaColor::default(); width * height];
            self.0.request_redraw();
            self.0.draw_if_needed(|renderer| _ = renderer.render(&mut pixels, width));
            Picture { width, height, pixels }
        }
    }

    /// With `KITESURF_PICTURES` set to a folder, pictures are twice as sharp and kept there.
    fn sharp() -> bool {
        std::env::var_os("KITESURF_PICTURES").is_some()
    }

    /// As raw red, green, blue and alpha, with the size in the name.
    pub fn save(picture: &Picture, name: &str) {
        if let Some(folder) = std::env::var_os("KITESURF_PICTURES") {
            let bytes: Vec<u8> = picture.pixels.iter().flat_map(|p| [p.red, p.green, p.blue, p.alpha]).collect();
            let file = format!("{name}-{}x{}.rgba", picture.width, picture.height);
            std::fs::write(std::path::Path::new(&folder).join(file), bytes).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::drawn::{NoScreen, Picture, save};
    use super::*;

    /// The box as a picture.
    fn picture(screen: &NoScreen, view: &KitesurfBox, settings: &Settings) -> Picture {
        dress(view, settings);
        let width = settings.box_width as f32 * settings.box_size as f32 / 100.0;
        view.set_box_width(width);
        // What's in the box is only made when it's drawn, and its height is only known after that.
        screen.picture(width as u32, 400);
        screen.picture(width as u32, view.get_content_height().ceil() as u32)
    }

    fn asking() -> KitesurfBox {
        let view = KitesurfBox::new().unwrap();
        view.set_status("Click \"Send\"?".into());
        view.set_reason("It sends something.".into());
        view.set_mode(Mode::Asking);
        view.show().unwrap();
        view
    }

    #[test]
    fn what_it_said_last_comes_back() {
        let _screen = NoScreen::start();
        let again = |outcome: Outcome| {
            let view = KitesurfBox::new().unwrap();
            Said::of(&outcome)?.show(&view);
            Some((view.get_status().to_string(), view.get_mode(), view.get_has_question()))
        };
        assert_eq!(again(Outcome::Done("It's wide".into())), Some(("It's wide".into(), Mode::Finished, false)));
        assert_eq!(again(Outcome::Question("Which one?".into())), Some(("Which one?".into(), Mode::Finished, true)));
        assert_eq!(again(Outcome::Failed("No internet".into())), Some(("No internet".into(), Mode::Failed, false)));
        assert_eq!(again(Outcome::Done(String::new())), None);
        assert_eq!(again(Outcome::Stopped), None);

        let said = Said::of(&Outcome::Done("Hi".into())).unwrap();
        let after = |seconds| said.seen + Duration::from_secs(seconds);
        assert!(said.is_recent(after(0), 1800) && said.is_recent(after(1799), 1800));
        assert!(!said.is_recent(after(1800), 1800) && !said.is_recent(after(0), 0), "0 turns it off");
    }

    #[test]
    fn a_long_command_is_cut_until_it_is_clicked() {
        let screen = NoScreen::start();
        let view = asking();
        let normal = Settings::default();
        let height = |check: &Check, open: bool, name: &str| {
            show_check(&view, check);
            view.set_detail_open(open);
            let picture = picture(&screen, &view, &normal);
            save(&picture, name);
            picture.height
        };
        let long = r#"powershell -c "mv "$HOME\Downloads\www.youtube.com_watch.png" ([Environment]::GetFolderPath('MyPictures')); ii ([Environment]::GetFolderPath('MyPictures'))""#;
        let what = "This command moves the screenshot from Downloads to your Pictures folder.";
        let check = |text: &str| Check { what: what.into(), text: text.into(), why: String::new() };
        let (short, cut) = (height(&check("calc.exe"), false, "command-short"), height(&check(long), false, "command-cut"));
        assert_eq!(short, cut, "one line, however long it is");
        let open = height(&check(long), true, "command-open");
        assert!(open > cut + 10, "{open} {cut}");
        let huge = height(&check(&long.repeat(200)), true, "command-huge");
        assert!(huge > open && huge < cut + 600, "it's scrolled: {huge}");
        let message =
            Check { why: "In \"Message #general\".".into(), what: "Send this message?".into(), ..check("Hi all\nSee you") };
        height(&message, false, "command-message");
        // The next question starts out cut again.
        show_check(&view, &check(long));
        assert!(!view.get_detail_open());
    }

    /// The real way: with the mouse, where the command is.
    #[test]
    fn clicking_a_command_shows_all_of_it() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let screen = NoScreen::start();
        let view = asking();
        let text = "echo one two three; ".repeat(20);
        show_check(&view, &Check { what: "It counts.".into(), text, why: String::new() });
        let normal = Settings::default();
        let before = picture(&screen, &view, &normal);
        let position = slint::LogicalPosition::new(200.0, before.height as f32 / screen_scale() - 70.0);
        for _ in 0..2 {
            let was = view.get_detail_open();
            screen.0.dispatch_event(WindowEvent::PointerPressed { position, button: PointerEventButton::Left });
            screen.0.dispatch_event(WindowEvent::PointerReleased { position, button: PointerEventButton::Left });
            assert_ne!(view.get_detail_open(), was);
            picture(&screen, &view, &normal);
        }
    }

    fn screen_scale() -> f32 {
        if std::env::var_os("KITESURF_PICTURES").is_some() { 2.0 } else { 1.0 }
    }

    #[test]
    fn the_whole_box_grows_with_its_text() {
        let screen = NoScreen::start();
        let view = asking();
        // Where the last bright pixels are, from the left and from the top.
        let bright = |picture: &Picture| {
            let lit = picture.pixels.iter().enumerate().filter(|(_, pixel)| pixel.red > 200 && pixel.blue > 200);
            let places: Vec<_> = lit.map(|(at, _)| (at % picture.width, at / picture.width)).collect();
            (places.iter().map(|at| at.0).max().unwrap() as f32, places.iter().map(|at| at.1).max().unwrap() as f32)
        };
        let [normal, large, wide] = [(100, 560), (200, 560), (100, 900)]
            .map(|(box_size, box_width)| picture(&screen, &view, &Settings { box_size, box_width, ..Settings::default() }));
        // Letters don't grow by exactly the same as everything else.
        assert!((large.height as f32 / normal.height as f32 - 2.0).abs() < 0.1);
        let (small, big) = (bright(&normal), bright(&large));
        assert!((big.0 / small.0 - 2.0).abs() < 0.1 && (big.1 / small.1 - 2.0).abs() < 0.1, "{small:?} {big:?}");
        assert_eq!((wide.width * 560, wide.height), (normal.width * 900, normal.height), "wider, but no larger");
    }

    #[test]
    fn larger_text_leaves_the_width_alone() {
        let screen = NoScreen::start();
        let view = asking();
        let [small, normal, large] = [80, 100, 140].map(|text_size| {
            let picture = picture(&screen, &view, &Settings { text_size, ..Settings::default() });
            save(&picture, &format!("box-text-{text_size}"));
            (picture.width, picture.height)
        });
        assert!(small.0 == normal.0 && normal.0 == large.0, "{small:?} {normal:?} {large:?}");
        assert!(small.1 < normal.1 && normal.1 < large.1, "{small:?} {normal:?} {large:?}");
    }

    /// Every kind of box there is, also for looking at them.
    #[test]
    fn can_look_different() {
        let screen = NoScreen::start();
        let view = asking();
        let normal = Settings::default();
        for (name, mode, status) in [
            ("ready", Mode::Ready, ""),
            ("working", Mode::Working, "Drawing the sun"),
            ("asking", Mode::Asking, "Click \"Send\"?"),
            ("finished", Mode::Finished, "I drew a little house in the middle of your screen, with a blue door."),
            ("failed", Mode::Failed, "Claude didn't answer for a minute."),
        ] {
            view.set_mode(mode);
            view.set_status(status.into());
            save(&picture(&screen, &view, &normal), &format!("box-{name}"));
        }
        view.set_mode(Mode::Ready);
        let without = picture(&screen, &view, &normal);
        view.set_typed("/".into());
        view.set_hints(hints("/"));
        let with = picture(&screen, &view, &normal);
        save(&with, "box-commands");
        assert!(with.height > without.height + 50, "a line for each command");
        view.set_typed("".into());
        view.set_hints(hints(""));
        assert_eq!(picture(&screen, &view, &normal).height, without.height);

        view.set_mode(Mode::Working);
        view.set_status("Drawing the sun".into());
        let settings = |text: &str| Settings::parse(text);
        let corner = |picture: &Picture| picture.pixels[0].alpha;
        let middle = |picture: &Picture| picture.pixels[picture.width * (picture.height - 6) + picture.width / 2];
        let light = |picture: &Picture| picture.pixels.iter().filter(|p| p.red > 200 && p.blue > 200).count();

        let black = picture(&screen, &view, &normal);
        assert_eq!((corner(&black), middle(&black).alpha, middle(&black).red), (0, 255, 0), "round, and black");
        let square = picture(&screen, &view, &settings("box_corners = 0"));
        assert_eq!(corner(&square), 255);
        let white = picture(&screen, &view, &settings("box_color = white"));
        assert_eq!(middle(&white).red, 245, "the white of drawings");
        let dark = white.pixels.iter().filter(|p| p.alpha == 255 && p.red < 60).count();
        assert!(dark > 200, "the text and the kite are black on white: {dark}");
        let glass = picture(&screen, &view, &settings("box_opacity = 50"));
        assert!((120..=135).contains(&middle(&glass).alpha));
        let tall = picture(&screen, &view, &settings("box_height = 200"));
        assert_eq!(tall.height * 560, tall.width * 200);
        let bare = picture(&screen, &view, &settings("box_icon = off"));
        assert!(light(&bare) < light(&black), "no kite");
        let framed = picture(&screen, &view, &settings("box_border = 4\nbox_border_color = red\nbox_corners = 28"));
        assert!(framed.pixels[framed.width * 2 + framed.width / 2].red > 200);
        let blue = picture(&screen, &view, &settings("box_color = #0a2a6a\nbox_text = #ffd27d\nbox_corners = 8"));
        for (name, picture) in [("white", white), ("glass", glass), ("tall", tall), ("framed", framed), ("blue", blue)] {
            save(&picture, &format!("look-{name}"));
        }
    }

    #[test]
    fn the_box_stays_on_the_screen() {
        let area = RECT { left: 100, top: 0, right: 2020, bottom: 1040 };
        assert_eq!(corner(Place::Bottom, area, (560, 100), 24), (780, 916));
        assert_eq!(corner(Place::Top, area, (560, 100), 24), (780, 24));
        assert_eq!(corner(Place::Middle, area, (560, 100), 24), (780, 470));
        assert_eq!(corner(Place::Bottom, area, (560, 1200), 24).1, 0, "too tall");
        assert_eq!(corner(Place::At(-500, 30), area, (560, 100), 24), (100, 30), "from a screen that's gone");
        assert_eq!(corner(Place::At(9000, 9000), area, (560, 100), 24), (1460, 940));
        assert_eq!(fitting(560.0, 1920, 1.0), 560.0);
        assert_eq!(fitting(6000.0, 1920, 1.5), 1232.0);
    }

    /// The edge near the edge of the screen stays where it is when the box grows.
    #[test]
    fn a_box_that_was_moved_stays_there() {
        let area = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let there = |left: i32, top: i32| RECT { left, top, right: left + 560, bottom: top + 56 };
        for (left, top) in [(300, 100), (300, 480), (300, 700), (0, 0)] {
            let place = edge(there(left, top), area);
            assert_eq!(corner(place, area, (560, 56), 24), (left, top), "{place:?}");
        }
        let (low, high) = (edge(there(300, 700), area), edge(there(300, 100), area));
        assert_eq!(corner(low, area, (560, 200), 24), (300, 556), "grows up");
        assert_eq!(corner(high, area, (560, 200), 24), (300, 100), "grows down");
        assert_eq!(edge(there(-90, 1030), area), Place::At(280, 1039), "back onto the screen");
    }
}
