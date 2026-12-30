//! The real PC, for the runner.

use std::sync::atomic::Ordering::SeqCst;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Accessibility::IUIAutomationElement;
use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, WindowFromPoint};

use super::apps::{Installed, run};
use super::guard::{self, STOP};
use super::reader::{Reader, place};
use super::windows_list as open_windows;
use super::{hands, overlay, picture};
use crate::action::{Action, Direction, Press, Spot};
use crate::apps::{find, web_address};
use crate::ink::Change;
use crate::risk::{Target, off_limits, pressed};
use crate::runner::Desk;
use crate::screen::{Observation, Picture, Rect, tidy};
use crate::settings::Settings;
use crate::trail::{Path, Style};
use crate::watch::{self, SMALL};

pub struct WinDesk {
    reader: Reader,
    off_limits: Vec<String>,
    /// Kitesurf's own box.
    ours: Option<HWND>,
    /// Filled the first time an app is opened.
    installed: Option<Installed>,
    elements: Vec<IUIAutomationElement>,
    windows: Vec<HWND>,
    /// The window that was read, until an action may have changed which one is in front.
    expected: Option<HWND>,
    /// What the screen looked like, in small, when it was last read.
    known: Vec<u8>,
    /// Browser windows that turned out to have no page to wait for.
    pageless: Vec<HWND>,
    /// Where the mouse was before Claude used it, and where Claude left it.
    mouse: Option<((i32, i32), (i32, i32))>,
    trail: Option<Style>,
    /// How long the mouse takes to cross the screen.
    glide: Duration,
    puts_mouse_back: bool,
}

impl WinDesk {
    pub fn new(settings: &Settings, ours: Option<HWND>) -> Result<Self, String> {
        let reader = Reader::new().map_err(|error| format!("Windows doesn't let Kitesurf read the screen: {error}"))?;
        let (elements, windows) = (Vec::new(), Vec::new());
        overlay::set_speed(settings.drawing_speed);
        Ok(Self {
            reader,
            off_limits: settings.off_limits.clone(),
            ours,
            installed: None,
            elements,
            windows,
            expected: None,
            known: Vec::new(),
            pageless: Vec::new(),
            mouse: None,
            trail: settings.trail(),
            glide: Duration::from_millis(settings.mouse_glide.into()),
            puts_mouse_back: settings.mouse_return,
        })
    }

    /// Reads the window in front once, for nothing: browsers, and the many apps built on one, only list what's
    /// on a page after someone has asked.
    pub fn wake(&mut self) {
        if let Some(window) = open_windows::front()
            && !self.is_off_limits(window)
        {
            self.reader.page_is_listed(window);
        }
    }

    fn wait_for_page(&mut self, window: HWND) {
        const LONGEST: Duration = Duration::from_millis(1000);
        if self.pageless.contains(&window) || !open_windows::class(window).starts_with("Chrome_WidgetWin") {
            return;
        }
        if !self.reader.page_is_listed(window) {
            if wait_for(LONGEST, || self.reader.page_is_listed(window)) {
                // The rest of the page comes right after its start.
                sleep(Duration::from_millis(80));
            } else {
                self.pageless.push(window);
            }
        }
    }

    fn is_off_limits(&self, window: HWND) -> bool {
        off_limits(&open_windows::program(window), &self.off_limits)
    }

    fn open(&mut self, name: &str) -> Result<(), String> {
        let before = in_front();
        if let Some(address) = web_address(name) {
            run(&address)?;
        } else {
            let installed = self.installed.get_or_insert_with(Installed::list);
            let index = find(name, &installed.names).ok_or("no installed app has that name")?;
            installed.open(index)?;
        }
        // It may already be in front with the same title, so not finding a change isn't a failure.
        wait_for(Duration::from_secs(6), || in_front() != before);
        Ok(())
    }

    fn press(&mut self, press: Press, spot: Spot, seen: &Observation) -> Result<(), String> {
        let (x, y) = match spot {
            Spot::Point(x, y) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                picture.to_screen(x, y).ok_or("that's outside the picture")?
            }
            Spot::Control(number) => {
                let control = seen.control(number).ok_or("there's no control with that number")?;
                self.elements.get(control.source).and_then(place).ok_or("it's not there anymore")?
            }
        };
        let main = self.expected.or_else(open_windows::front).ok_or("no window is open")?;
        let before = hands::cursor();
        // Passing over an open menu could open another part of it.
        let glide = if open_windows::popups(main).is_empty() { self.glide } else { Duration::ZERO };
        self.travel((x, y), glide)?;
        let under = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        let covered_by_us = open_windows::is_ours(under);
        if !covered_by_us && open_windows::process(under) != open_windows::process(main) {
            return Err(format!("the window \"{}\" is in the way", open_windows::title(under)));
        }
        let step_out = covered_by_us.then_some(under);
        show(step_out, false);
        let pressed = hands::press(press, x, y);
        if step_out.is_some() {
            sleep(Duration::from_millis(60));
        }
        show(step_out, true);
        self.moved_mouse(before);
        pressed
    }

    fn scroll(&mut self, direction: Direction, steps: u32) -> Result<(), String> {
        let window = open_windows::front().ok_or("no window is open")?;
        let (area, before) = (open_windows::bounds(window), hands::cursor());
        let (x, y) = area.center();
        let inside = (area.left..area.right).contains(&before.0) && (area.top..area.bottom).contains(&before.1);
        if !inside {
            self.travel((x, y), self.glide)?;
        }
        self.moved_mouse(before);
        hands::scroll(direction, steps)
    }

    /// Moves the mouse so that the user can follow it.
    fn travel(&self, to: (i32, i32), glide: Duration) -> Result<(), String> {
        const STEP: Duration = Duration::from_millis(7);
        let from = hands::cursor();
        if from == to {
            return Ok(());
        }
        let path = Path::new(from, to, glide);
        if let Some(style) = self.trail {
            overlay::trail(path, style);
        }
        loop {
            let done = path.done(Instant::now());
            let (x, y) = path.at(done);
            hands::move_to(x, y)?;
            if done >= 1.0 {
                return Ok(());
            }
            sleep(STEP);
            if STOP.load(SeqCst) {
                return Err("it was interrupted partway".into());
            }
        }
    }

    fn moved_mouse(&mut self, before: (i32, i32)) {
        let first = self.mouse.map_or(before, |(first, left)| if left == before { first } else { before });
        self.mouse = Some((first, hands::cursor()));
    }
}

impl Drop for WinDesk {
    /// Puts the mouse back where the user had it, unless they've moved it since.
    fn drop(&mut self) {
        if let Some((first, left)) = self.mouse
            && self.puts_mouse_back
            && hands::cursor() == left
        {
            _ = self.travel(first, Duration::ZERO);
        }
    }
}

impl Desk for WinDesk {
    fn observe(&mut self, picture: bool) -> Result<Observation, String> {
        guard::forget();
        self.windows = open_windows::open();
        self.elements.clear();
        self.expected = open_windows::front();
        let drawing = overlay::describe(self.expected);
        let Some(window) = self.expected else {
            return Ok(Observation { title: "nothing, only the desktop".into(), drawing, ..Observation::default() });
        };
        // An off limits window's title can say a lot too.
        let shown = |window: &HWND| if self.is_off_limits(*window) { "(private)".into() } else { open_windows::title(*window) };
        let mut seen = Observation { drawing, windows: self.windows.iter().map(shown).collect(), ..Observation::default() };
        if self.is_off_limits(window) {
            seen.off_limits = true;
            return Ok(seen);
        }
        seen.app = open_windows::program(window);
        seen.title = open_windows::title(window);
        self.wait_for_page(window);
        let popups = open_windows::popups(window);
        let area = popups.iter().fold(open_windows::bounds(window), |area, popup| area.union(open_windows::bounds(*popup)));
        let (controls, elements) = self.reader.read(window);
        self.elements = elements;
        seen.controls = tidy(controls, area);
        if picture || seen.is_bare() {
            seen.picture = picture::take(area, self.ours);
        }
        Ok(seen)
    }

    fn target(&mut self, action: &Action, seen: &Observation) -> Target {
        let window = open_windows::front().unwrap_or_default();
        let focus = match action {
            Action::Type(_) | Action::Key(_) => self.reader.focus(),
            _ => Default::default(),
        };
        let control = match action {
            Action::Press(_, Spot::Control(number)) => seen.control(*number).and_then(pressed),
            // On a picture, whatever is listed at that point says what it is.
            Action::Press(_, Spot::Point(x, y)) => seen
                .picture
                .as_ref()
                .and_then(|picture| picture.to_screen(*x, *y))
                .and_then(|(x, y)| {
                    let at = |c: &&crate::screen::Control| {
                        (c.rect.left..c.rect.right).contains(&x) && (c.rect.top..c.rect.bottom).contains(&y)
                    };
                    seen.controls.iter().filter(at).min_by_key(|c| i64::from(c.rect.width()) * i64::from(c.rect.height()))
                })
                .and_then(pressed),
            _ => None,
        };
        Target {
            control,
            app: open_windows::program(window),
            class: open_windows::class(window),
            focus: focus.name,
            password: focus.password,
            off_limits: self.is_off_limits(window),
        }
    }

    fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String> {
        let uses_window = matches!(action, Action::Press(..) | Action::Type(_) | Action::Key(_) | Action::Scroll(..));
        if uses_window && self.expected.is_some_and(|expected| open_windows::front() != Some(expected)) {
            return Err("another window came to the front".into());
        }
        if matches!(action, Action::Type(_) | Action::Key(_)) {
            wait_for(Duration::from_secs(2), || !hands::modifier_is_down());
        }
        let go_on = || !STOP.load(SeqCst);
        let result = match action {
            Action::Open(name) => self.open(name),
            Action::Switch(number) => {
                let window = number
                    .checked_sub(1)
                    .and_then(|index| self.windows.get(index))
                    .ok_or("there's no window with that number")?;
                if open_windows::bring_to_front(*window) { Ok(()) } else { Err("Windows didn't let it come to the front".into()) }
            }
            Action::Press(press, spot) => self.press(*press, *spot, seen),
            Action::Type(text) => hands::type_text(text, go_on),
            Action::Key(chord) => hands::chord(*chord),
            Action::Scroll(direction, steps) => self.scroll(*direction, *steps),
            Action::Wait(seconds) => {
                let look = || small(self.ours);
                watch::wait_for_news(&self.known, Duration::from_secs((*seconds).into()), look, || !go_on());
                return Ok(());
            }
            Action::Draw(Change::Draw(draft)) => {
                let control = |number: usize, name: Option<&str>| {
                    let number = name.map_or(Ok(number), |name| seen.meant(number, name))?;
                    seen.control(number).map(|control| control.rect).ok_or_else(|| "there's no control with that number".into())
                };
                return overlay::draw(draft, seen.picture.as_ref(), control);
            }
            Action::Draw(change) => return overlay::change(change),
            Action::Set(..) | Action::Settings | Action::Look | Action::Say(_) | Action::Done(_) | Action::Ask(_) => {
                return Ok(());
            }
        };
        self.expected = None;
        // So that the next action in the same answer finds the app ready.
        sleep(Duration::from_millis(40));
        result
    }

    fn loose(&mut self, names: &[String]) -> Vec<String> {
        overlay::loose(names)
    }

    fn settle(&mut self) -> bool {
        let mut last = Vec::new();
        let look = || {
            last = small(self.ours);
            last.clone()
        };
        let still = watch::settle(look, || STOP.load(SeqCst));
        self.known = last;
        still
    }

    fn light(&mut self, picture: &Picture) -> Option<Vec<u8>> {
        picture::light_now(picture, self.ours)
    }
}

/// The window in front in small, to see whether anything changes. Kitesurf's own box is left out, because it
/// says something new all the time.
fn small(ours: Option<HWND>) -> Vec<u8> {
    let Some(window) = open_windows::front() else { return Vec::new() };
    let (area, (width, height)) = (open_windows::bounds(window), SMALL);
    let Some(mut pixels) = picture::pixels(area, width, height) else { return Vec::new() };
    let covered = ours.map(|ours| open_windows::bounds(ours).overlap(area)).unwrap_or_default();
    if !covered.is_empty() {
        for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as i32 % width, index as i32 / width);
            let left = area.left + x * area.width() / width;
            let top = area.top + y * area.height() / height;
            let cell = Rect { left, top, right: left + area.width() / width + 1, bottom: top + area.height() / height + 1 };
            if !cell.overlap(covered).is_empty() {
                *pixel = [0; 4];
            }
        }
    }
    // Two windows can look alike.
    pixels.extend((window.0 as usize).to_le_bytes().iter().flat_map(|byte| [byte & 0xF0, byte << 4]));
    pixels
}

fn in_front() -> Option<(usize, String)> {
    open_windows::front().map(|window| (window.0 as usize, open_windows::title(window)))
}

fn show(window: Option<HWND>, shown: bool) {
    if let Some(window) = window {
        unsafe { _ = ShowWindow(window, if shown { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
    }
}

fn wait_for(longest: Duration, done: impl Fn() -> bool) -> bool {
    let began = Instant::now();
    while !done() {
        if began.elapsed() > longest || STOP.load(SeqCst) {
            return false;
        }
        sleep(Duration::from_millis(30));
    }
    true
}
