//! The real PC, for the runner.

use std::sync::atomic::Ordering::SeqCst;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Accessibility::{IUIAutomationElement, IUIAutomationValuePattern};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetForegroundWindow, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, WindowFromPoint,
};

use super::apps::{Installed, owner, run};
use super::command;
use super::eyes::Eyes;
use super::guard::{self, STOP};
use super::own::{self, Offer};
use super::picture::Source;
use super::reader::{Reader, place};
use super::windows_list as open_windows;
use super::{art, hands, monitors, overlay, picture};
use crate::action::{Action, Chord, Direction, Press, Room, Spot, Stop};
use crate::apps::{SETTINGS, find, is_of, settings_page, web_address};
use crate::film::Missed;
use crate::held::Held;
use crate::ink::{Art, Change, Draft, Image, Kind};
use crate::note;
use crate::risk::{Target, off_limits, pressed};
use crate::runner::{Desk, Needs, Ran};
use crate::screen::{Control, Monitors, Observation, Picture, Rect, Role, tidy};
use crate::settings::Settings;
use crate::trail::{Path, Style};
use crate::watch;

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
    /// The monitor Claude asked to see all of, and the one it saw last.
    around: Option<Rect>,
    seen_around: Option<Rect>,
    /// What the screen looked like, in small, when it was last read.
    known: Vec<u8>,
    /// Something was done since then, and how long a wait may go on when nothing came of it.
    acted: bool,
    patience: Option<Duration>,
    /// How long a command may take, and how the last one went.
    command_time: Duration,
    ran: Option<Ran>,
    /// The last wait ended because of that.
    frozen: bool,
    eyes: Eyes,
    /// Browser windows that turned out to have no page to wait for.
    pageless: Vec<HWND>,
    blank: Option<Blank>,
    /// Where the mouse was before Claude used it, and where Claude left it.
    mouse: Option<((i32, i32), (i32, i32))>,
    /// How the cursor and its tail look.
    look: Style,
    /// How long the mouse takes to cross the screen.
    glide: Duration,
    puts_mouse_back: bool,
    /// It aimed in a game, where putting the mouse back would turn the view once more.
    has_aimed: bool,
    /// The longest something may be held, and whether that ends when the user clicks or types.
    hold_longest: Duration,
    gives_way: bool,
    /// None if it only uses the user's mouse.
    own: Option<Own>,
    monitors: Monitors,
    /// Whether what it opens goes to a monitor the user isn't on.
    elsewhere: bool,
    /// Where the user's mouse was when they asked.
    user: (i32, i32),
}

/// What it takes to work next to the user.
#[derive(Default)]
struct Own {
    /// The window Claude works in, wherever the user goes, and its program.
    window: Option<HWND>,
    process: u32,
    /// The one that was in front before the first action since the last look.
    front: Option<HWND>,
    /// Its cursor stays there once it's done.
    stays: bool,
    /// What gets the text that's typed next.
    field: Option<IUIAutomationElement>,
    /// How the next action will be done.
    way: Option<Way>,
    /// The user's window, while Claude's had to be in front.
    lent: Option<HWND>,
    /// Going back to it wouldn't close anything, as it could with a menu that was just opened.
    can_go_back: bool,
}

/// What a window listed that takes long to answer and has nothing to say, such as a game: only its title bar.
struct Blank {
    window: HWND,
    title: String,
    area: Rect,
    controls: Vec<Control>,
    elements: Vec<IUIAutomationElement>,
    until: Instant,
    /// How often in a row it was asked in vain.
    times: u32,
}

/// How an action gets done.
#[derive(Clone)]
enum Way {
    /// It touches nothing the user could be using.
    Nothing,
    /// A control is pressed the way screen readers do it.
    Offer(Offer),
    /// Only remembers which field is meant, because it takes its text at once.
    Remember,
    Fill(IUIAutomationValuePattern),
    /// Messages to this part of the window.
    Messages(HWND),
    /// With the user's mouse and keyboard, in front of everything else.
    Hands,
}

/// How long an app may be busy before Claude hears that it doesn't respond.
const PATIENCE: Duration = Duration::from_secs(3);

/// Whether a window lists nothing but its title bar.
fn is_blank(window: HWND, controls: &[Control]) -> bool {
    let inside = open_windows::inside(window);
    controls.iter().all(|control| control.rect.overlap(inside).is_empty())
}

impl WinDesk {
    pub fn new(settings: &Settings, ours: Option<HWND>) -> Result<Self, String> {
        let reader = Reader::new().map_err(|error| format!("Windows doesn't let Kitesurf read the screen: {error}"))?;
        let (elements, windows) = (Vec::new(), Vec::new());
        overlay::set_speed(settings.drawing_speed);
        overlay::set_touchable(settings.drawing_touch);
        if !settings.keeps_cursor() {
            overlay::forget_cursor();
        }
        Ok(Self {
            reader,
            off_limits: settings.off_limits.clone(),
            ours,
            installed: None,
            elements,
            windows,
            expected: None,
            around: None,
            seen_around: None,
            known: Vec::new(),
            acted: false,
            command_time: Duration::from_secs(settings.command_time.into()),
            ran: None,
            patience: Some(Duration::from_secs(settings.wait_still.into())).filter(|patience| !patience.is_zero()),
            frozen: false,
            eyes: Eyes::new(settings.film_pictures, ours),
            pageless: Vec::new(),
            blank: None,
            mouse: None,
            look: settings.cursor(),
            glide: Duration::from_millis(settings.mouse_glide.into()),
            puts_mouse_back: settings.mouse_return,
            has_aimed: false,
            hold_longest: Duration::from_secs(settings.hold_longest.into()),
            gives_way: settings.pause_mouse || settings.pause_keyboard,
            own: settings.own_mouse.then(|| Own { stays: settings.cursor_stays, ..Own::default() }),
            monitors: Monitors::default(),
            elsewhere: settings.other_monitor,
            user: hands::cursor(),
        })
    }

    /// Reads the window in front once, for nothing: browsers, and the many apps built on one, only list what's
    /// on a page after someone has asked.
    pub fn wake(&mut self) {
        if let Some(window) = open_windows::front()
            && !self.is_off_limits(window)
            && open_windows::responds(window, open_windows::MOMENT)
        {
            self.reader.page_is_listed(window);
        }
    }

    /// What a window lists. One that took long to say nothing isn't asked again at once, and then less and less often.
    fn list(&mut self, window: HWND, area: Rect, alone: bool) -> (Vec<Control>, Vec<IUIAutomationElement>) {
        const LONG: Duration = Duration::from_millis(250);
        const MOST: u32 = 5;
        let title = open_windows::title(window);
        let known =
            self.blank.take().filter(|blank| alone && (blank.window, blank.area) == (window, area) && blank.title == title);
        if let Some(blank) = known.as_ref().filter(|blank| Instant::now() < blank.until) {
            let listed = (blank.controls.clone(), blank.elements.clone());
            self.blank = known;
            return listed;
        }
        let began = Instant::now();
        let (controls, elements) = self.reader.read(window);
        if alone && began.elapsed() > LONG && is_blank(window, &controls) {
            let times = known.map_or(0, |blank| blank.times + 1).min(MOST);
            let until = Instant::now() + Duration::from_secs(3) * (times + 1);
            let (controls, elements) = (controls.clone(), elements.clone());
            self.blank = Some(Blank { window, title, area, controls, elements, until, times });
        }
        (controls, elements)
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

    /// The window Claude works in: the one in front, or the one it started in if it has a cursor of its own.
    fn window(&self) -> Option<HWND> {
        let own = self.own.as_ref().and_then(|own| own.window).filter(|window| open_windows::is_open(*window));
        own.or_else(open_windows::front)
    }

    /// Goes along when an action opened another window, but not when the user did.
    fn choose_window(&mut self) {
        let user_acted = guard::has_pressed();
        let Some(own) = &mut self.own else { return };
        let (front, before) = (open_windows::front(), own.front.take());
        let is_gone = own.window.is_none_or(|window| !open_windows::is_open(window));
        let opened = !user_acted && before.is_some() && front != before && front.is_some();
        if is_gone || opened {
            // Some apps start with a window that soon makes way for another. The user may be in front already.
            let next = || open_windows::open().into_iter().find(|window| open_windows::process(*window) == own.process);
            let next = if is_gone && own.process != 0 { next().or(front) } else { front };
            (own.window, own.field) = (next, None);
        }
        own.process = own.window.map_or(0, open_windows::process);
    }

    /// The user goes on in their window as soon as Claude's doesn't need the keyboard anymore, if both can be seen.
    fn give_back(&mut self) {
        let window = self.window();
        let Some((own, window)) = self.own.as_mut().zip(window) else { return };
        let Some(theirs) = own.lent.filter(|_| own.can_go_back && open_windows::front() == Some(window)) else { return };
        if apart(theirs, window) && open_windows::popups(window).is_empty() && open_windows::is_open(theirs) {
            open_windows::bring_to_front(theirs);
            own.lent = None;
        }
    }

    /// Where pictures of the window come from.
    fn source(&self) -> Source {
        match self.window().filter(|window| self.own.is_some() && open_windows::is_covered(*window)) {
            Some(window) => Source::Windows(open_windows::popups(window).into_iter().chain([window]).collect()),
            None => Source::Screen(self.ours),
        }
    }

    fn way(&self, action: &Action, seen: &Observation) -> Way {
        let Some((own, main)) = self.own.as_ref().zip(self.window()) else { return Way::Hands };
        let browser = own::is_browser(main);
        // Only messages need that: what's offered to screen readers also works unseen.
        let listens = !(browser && open_windows::is_hidden(main));
        // One that paints everything itself has nothing in it that would listen for it.
        let is_deaf = |to: HWND| to == main && !browser && is_blank(main, &seen.controls);
        let messages = |to: Option<HWND>| to.filter(|to| listens && !is_deaf(*to)).map(Way::Messages);
        if uses_window(action) && !open_windows::responds(main, open_windows::MOMENT) {
            return Way::Hands;
        }
        let way = match action {
            Action::Switch(_) | Action::Place(..) | Action::Wait(_) => Some(Way::Nothing),
            // Messages can't hold a key, and only the real mouse has a middle button everywhere.
            Action::Press(press, spot, held) if held.is_empty() && *press != Press::Middle => {
                let control = if let Spot::Control(number) = spot { seen.control(*number) } else { None };
                let element = control.and_then(|control| self.elements.get(control.source));
                let is_field = control.is_some_and(|control| control.role == Role::Edit);
                // Browsers unfold a dropdown for screen readers without giving it the keyboard.
                let only_unfolds = browser && listens && control.is_some_and(|control| control.role == Role::Combo);
                let offer = element.filter(|_| *press == Press::Click && !is_field && !only_unfolds);
                let at = self.spot(*spot, seen).ok();
                offer
                    .and_then(|element| Offer::of(element, browser).map(Way::Offer))
                    .or_else(|| messages(at.and_then(|at| own::listener(main, at))))
                    .or_else(|| element.filter(|_| is_field).and_then(own::fillable).map(|_| Way::Remember))
            }
            Action::Scroll(_, _, held) if held.is_empty() => messages(own::listener(main, scrolled(main))),
            // Without knowing what gets it, it could be a password field.
            Action::Type(text) => own.field.as_ref().and_then(|field| {
                let fill = || own::fillable(field).filter(|_| !text.contains(['\n', '\t'])).map(Way::Fill);
                messages(own::typing_in(main)).or_else(fill)
            }),
            Action::Key(chord) if own.field.is_some() && own::is_plain(*chord) && !takes_picture(*chord) => {
                messages(own::typing_in(main))
            }
            // Browsers let Windows do the dragging, and that looks at the real mouse.
            _ => None,
        };
        way.unwrap_or(Way::Hands)
    }

    /// Brings Claude's window to the front, for what only works there.
    fn come_forward(&mut self) -> Result<(), String> {
        let Some(window) = self.window().filter(|_| self.own.is_some()) else { return Ok(()) };
        let front = open_windows::front();
        if front == Some(window) {
            return Ok(());
        }
        if !open_windows::bring_to_front(window) {
            return Err("Windows didn't let its window come to the front".into());
        }
        if let Some(own) = &mut self.own {
            own.lent = own.lent.or(front);
        }
        sleep(Duration::from_millis(80));
        Ok(())
    }

    /// A browser stops updating a page that nobody can see, so both the list and the picture would be old ones. It
    /// comes to the front before it's read, once the user has a moment.
    fn uncover(&mut self) -> Result<(), String> {
        let is_old = |window: &HWND| own::is_browser(*window) && open_windows::is_hidden(*window);
        let shown = |window: &HWND| !self.is_off_limits(*window);
        if self.own.is_none() || self.window().filter(shown).filter(is_old).is_none() {
            return Ok(());
        }
        while guard::in_use() && !STOP.load(SeqCst) {
            sleep(Duration::from_millis(40));
        }
        if STOP.load(SeqCst) {
            return Ok(());
        }
        note!("own", "comes to the front, because a page that's covered isn't updated");
        self.come_forward()?;
        sleep(Duration::from_millis(250)); // Until it's painted.
        Ok(())
    }

    /// Kitesurf's own cursor goes there, out of its box the first time.
    fn go(&self, to: (i32, i32)) -> Result<(), String> {
        let glide =
            if self.window().is_some_and(|main| !open_windows::popups(main).is_empty()) { Duration::ZERO } else { self.glide };
        let start = || self.ours.map_or_else(hands::cursor, |ours| open_windows::bounds(ours).center());
        let path = Path::new(overlay::cursor_at().unwrap_or_else(start), to, glide);
        overlay::cursor(path, self.look);
        while path.done(Instant::now()) < 1.0 {
            if STOP.load(SeqCst) {
                return Err("it was interrupted partway".into());
            }
            sleep(Duration::from_millis(7));
        }
        Ok(())
    }

    /// The field or dropdown at this place, if that's what it is.
    fn field_at(&self, spot: Spot, seen: &Observation) -> Option<IUIAutomationElement> {
        let control = match spot {
            Spot::Control(number) => seen.control(number),
            Spot::Point(x, y) => seen.at(x, y),
            Spot::Named => None,
        };
        let control = control.filter(|control| matches!(control.role, Role::Edit | Role::Combo))?;
        self.elements.get(control.source).cloned()
    }

    fn perform_alone(&mut self, way: Way, action: &Action, seen: &Observation) -> Result<(), String> {
        let go_on = || !STOP.load(SeqCst);
        note!(
            "own",
            "{}",
            match &way {
                Way::Messages(to) => format!("messages to {}", about(*to)),
                Way::Offer(_) => "pressed the way screen readers do".into(),
                Way::Fill(_) | Way::Remember => "filled in at once".into(),
                Way::Nothing | Way::Hands => "nothing".into(),
            }
        );
        match (action, way) {
            (Action::Press(press, spot, _), way) => {
                let (at, field) = (self.spot(*spot, seen)?, self.field_at(*spot, seen));
                let main = self.window().filter(|main| own::is_browser(*main));
                let control = if let Spot::Control(number) = spot { seen.control(*number) } else { None };
                let unfolds = main.filter(|_| control.is_some_and(|control| control.role == Role::Combo));
                let lists = || unfolds.map_or(0, |main| open_windows::popups(main).len());
                let before = lists();
                self.go(at)?;
                match way {
                    Way::Offer(offer) => offer.take()?,
                    Way::Messages(to) => own::press(to, *press, at)?,
                    _ => {}
                }
                if unfolds.is_some() {
                    // What's typed before its list is open gets lost. Some have none, or close the one they had.
                    wait_for(Duration::from_millis(800), || lists() != before);
                    sleep(Duration::from_millis(60));
                }
                if let Some(own) = &mut self.own {
                    own.field = field;
                }
                Ok(())
            }
            (Action::Scroll(direction, steps, _), Way::Messages(to)) => {
                let at = self.window().map(scrolled).ok_or("no window is open")?;
                self.go(at)?;
                own::scroll(to, at, *direction, *steps)
            }
            (Action::Type(text), Way::Messages(to)) => own::type_text(to, text, go_on),
            (Action::Type(text), Way::Fill(field)) => own::fill(&field, text),
            (Action::Key(chord), Way::Messages(to)) => {
                const TAB: u16 = 0x09;
                if let Some(own) = self.own.as_mut().filter(|_| chord.key == TAB) {
                    own.field = None;
                }
                own::press_key(to, chord.key)
            }
            _ => Err("that can't be done this way".into()),
        }
    }

    fn is_off_limits(&self, window: HWND) -> bool {
        off_limits(&open_windows::program(window), &self.off_limits)
    }

    /// Gets a picture to put on the screen. What's cut out of Claude's own is as sharp as it is on the screen.
    fn image(&self, art: &Art, seen: &Observation) -> Result<Image, String> {
        let (a, b) = match art {
            Art::File(path) => return art::load(path),
            Art::Clipboard => return art::copied(),
            Art::Ready(image) => return Ok(image.clone()),
            Art::Cut(a, b) => (a, b),
        };
        let picture = seen.picture.as_ref().ok_or("points with p only work right after a look")?;
        let corner = |x: f32, y: f32| {
            let inside = |at: f32, size: i32| (at.round() as i32).clamp(0, size - 1);
            picture.to_screen(inside(x, picture.width), inside(y, picture.height)).ok_or("that's outside the picture")
        };
        let ((left, top), (right, bottom)) = (corner(a.x.min(b.x), a.y.min(b.y))?, corner(a.x.max(b.x), a.y.max(b.y))?);
        let part = Rect { left, top, right, bottom };
        if part.width() < 4 || part.height() < 4 {
            return Err("there's nothing between those two corners".into());
        }
        let size = (part.width(), part.height());
        let source = if self.seen_around == Some(picture.area) { Source::Screen(self.ours) } else { self.source() };
        let pixels = picture::around(part, &source, size, || self.private()).ok_or("Windows didn't give a picture of it")?;
        Ok(art::solid(size.0, size.1, pixels))
    }

    /// Where windows are that Claude may never see.
    fn private(&self) -> Vec<Rect> {
        let windows = open_windows::all().into_iter().filter(|window| self.is_off_limits(*window));
        windows.map(open_windows::bounds).collect()
    }

    /// In a picture of everything, Claude points at other windows too. It goes on in the one that's there.
    fn pointed_at(&self, action: &Action, seen: &Observation) -> Option<HWND> {
        let spot = match action {
            Action::Press(_, spot, _) | Action::Hover(spot) => *spot,
            Action::Drag(stops, _) => stops.first()?.spot,
            _ => return None,
        };
        let picture = seen.picture.as_ref().filter(|picture| self.seen_around == Some(picture.area))?;
        let Spot::Point(x, y) = spot else { return None };
        let (x, y) = picture.to_screen(x, y)?;
        let window = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        let main = self.window();
        let is_part = main.is_some_and(|main| open_windows::process(main) == open_windows::process(window));
        (!is_part && open_windows::every().contains(&window)).then_some(window)
    }

    /// What's where. With a single monitor there's nothing to tell apart.
    fn look_at_monitors(&self, front: Option<HWND>) -> Monitors {
        let all = monitors::all();
        if all.len() < 2 {
            return Monitors::default();
        }
        let index = |monitor| all.iter().position(|other| *other == monitor).unwrap_or(0);
        let windows = self.windows.iter().map(|window| index(monitors::of(*window))).collect();
        // Without a cursor of its own, Kitesurf may have moved the user's.
        let user = index(monitors::at(if self.own.is_some() { hands::cursor() } else { self.user }));
        Monitors { windows, front: front.map_or(0, |window| index(monitors::of(window))), user, all }
    }

    fn place(&mut self, number: Option<usize>, room: Room, monitor: Option<usize>) -> Result<(), String> {
        let window = match number {
            Some(number) => number.checked_sub(1).and_then(|index| self.windows.get(index)).copied(),
            None => self.window(),
        };
        let window = window.ok_or("there's no window with that number")?;
        let monitor = match monitor {
            Some(number) => self.monitors.get(number)?.clone(),
            None => monitors::of(window),
        };
        if self.is_off_limits(window) {
            return Err("that window is off limits".into());
        }
        if !open_windows::responds(window, PATIENCE) {
            return Err("the app isn't responding".into());
        }
        let theirs = open_windows::front();
        match room {
            Room::Same => monitors::put(window, &monitor)?,
            Room::Full => monitors::fill(window, &monitor)?,
            Room::Away => {
                monitors::put_away(window)?;
                if let Some(own) = self.own.as_mut().filter(|own| own.window == Some(window)) {
                    // On to whatever is in front now.
                    (own.window, own.process, own.field) = (None, 0, None);
                }
                return Ok(());
            }
            room => {
                let goal = monitor.part(room).ok_or("that's no place for a window")?;
                let current = self.window();
                monitors::arrange(window, goal, monitor.room)?;
                if current.is_some_and(|current| current != window && apart(current, window)) {
                    // It was only put next to the one Claude works in.
                    return Ok(());
                }
            }
        }
        note!("place", "{} is at {:?}", about(window), open_windows::bounds(window));
        self.go_on_in(window, theirs)
    }

    /// Works in this window from now on. With a cursor of its own, the user keeps the one they had in front.
    fn go_on_in(&mut self, window: HWND, theirs: Option<HWND>) -> Result<(), String> {
        let Some(own) = &mut self.own else {
            let came = open_windows::front() == Some(window) || open_windows::bring_to_front(window);
            return if came { Ok(()) } else { Err("Windows didn't let it come to the front".into()) };
        };
        (own.window, own.process, own.field, own.front) = (Some(window), open_windows::process(window), None, None);
        // On top of each other, theirs would hide what Claude works in.
        let left = |theirs: &HWND| *theirs != window && open_windows::front() != Some(*theirs) && apart(*theirs, window);
        if let Some(theirs) = theirs.filter(left) {
            open_windows::bring_to_front(theirs);
        }
        Ok(())
    }

    fn open(&mut self, name: &str, monitor: Option<usize>) -> Result<(), String> {
        let chosen = monitor.map(|number| self.monitors.get(number)).transpose()?.cloned();
        let (before, theirs, known) = (in_front(), open_windows::front(), open_windows::every());
        let (address, settings) = (web_address(name), settings_page(name));
        // Which app it is, if that's known.
        let mut id = if settings.is_some() { SETTINGS.to_owned() } else { String::new() };
        // A page may open in a window that's there already, which then has another title.
        let is_page = address.is_some();
        if let Some(address) = address {
            note!("open", "the web address {address}");
            run(&address)?;
        } else if let Some(page) = &settings {
            note!("open", "the settings, {page}");
            run(page)?;
        } else {
            let installed = self.installed.get_or_insert_with(Installed::list);
            let index = find(name, &installed.names).or_else(|| installed.by_program(name));
            let index = index.ok_or("no installed app has that name")?;
            note!("open", "the app {}", installed.names[index]);
            installed.open(index)?;
            id = installed.id(index).to_owned();
        }
        // One that's open already may be in front too, or not be let there, and then nothing new comes up.
        let open = known.iter().copied().find(|window| is_of(&id, &owner(*window), &open_windows::program(*window)));
        let longest = match open {
            Some(_) if id.eq_ignore_ascii_case(SETTINGS) => Duration::from_millis(300),
            // It may still open another window, and then that's the one to work in.
            Some(_) => Duration::from_secs(3),
            None => Duration::from_secs(6),
        };
        // It may already be in front with the same title, so not finding a change isn't a failure.
        // While the user types, Windows may leave their window in front of the new one.
        let new = || open_windows::every().into_iter().find(|window| !known.contains(window));
        let has_come = || open_windows::front() != theirs || is_page && in_front() != before;
        let changed = wait_for(longest, || new().is_some() || has_come());
        let (new, front) = (new(), open_windows::front());
        let open = open.filter(|_| !changed);
        let Some(window) = new.or(open).or(front) else { return Ok(()) };
        let is_new = new.is_some();
        if open.is_some() {
            note!("open", "it was open already, {}", about(window));
            if open_windows::is_minimized(window) {
                unsafe { _ = ShowWindow(window, SW_SHOWNOACTIVATE) };
            }
        }
        let goal = chosen.clone().or_else(|| self.monitors.other().filter(|_| self.elsewhere && is_new).cloned());
        let Some(goal) = goal else {
            if open.is_some() {
                return self.go_on_in(window, theirs);
            }
            if is_new {
                // It opened, whatever Windows leaves in front. It could also be a picture that's shown until the app is ready.
                _ = self.go_on_in(window, theirs);
            }
            return Ok(());
        };
        if !changed && open.is_none() {
            return Err("no new window came up, so nothing was moved to that monitor".into());
        }
        sleep(Duration::from_millis(150)); // Many go back to where they were last, right after they open.
        monitors::put(window, &goal)?;
        self.go_on_in(window, theirs)
    }

    /// Whether what's under the mouse is what Claude meant: a part of its window, or in a picture of everything also
    /// the desktop and the taskbar.
    fn may_touch(&self, under: HWND, main: HWND) -> Result<(), String> {
        let is_main = !main.is_invalid() && open_windows::process(under) == open_windows::process(main);
        if is_main || self.seen_around.is_some() && open_windows::is_shell(under) {
            return Ok(());
        }
        let title = open_windows::title(under);
        Err(match title.as_str() {
            "" if open_windows::is_shell(under) => "that's the desktop or the taskbar; for those, look screen first".into(),
            _ => format!("the window \"{title}\" is in the way"),
        })
    }

    fn press(&mut self, press: Press, spot: Spot, held: Held, seen: &Observation) -> Result<(), String> {
        let (x, y) = self.spot(spot, seen)?;
        let main = self.expected.or_else(open_windows::front).unwrap_or_default();
        let before = hands::cursor();
        // Passing over an open menu could open another part of it.
        let glide = if open_windows::popups(main).is_empty() { self.glide } else { Duration::ZERO };
        self.travel((x, y), glide)?;
        let under = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        let covered_by_us = open_windows::is_ours(under);
        note!("mouse", "at {x},{y}, on {}", about(under));
        if !covered_by_us {
            self.may_touch(under, main)?;
        }
        let step_out = covered_by_us.then_some(under);
        show(step_out, false);
        let pressed = hands::Holding::of(held).and_then(|_held| {
            if !held.is_empty() {
                sleep(Duration::from_millis(30));
            }
            let pressed = hands::press(press, x, y);
            if !held.is_empty() {
                sleep(Duration::from_millis(30));
            }
            pressed
        });
        if step_out.is_some() {
            sleep(Duration::from_millis(60));
        }
        show(step_out, true);
        self.moved_mouse(before);
        pressed
    }

    /// Leaves the mouse there. The box stays, so what's under it can't be pointed at.
    fn hover(&mut self, spot: Spot, seen: &Observation) -> Result<(), String> {
        let (x, y) = self.spot(spot, seen)?;
        let main = self.expected.or_else(open_windows::front).unwrap_or_default();
        let under = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        if open_windows::is_ours(under) {
            return Err("your own box is over that place, and pointing doesn't work through it".into());
        }
        self.may_touch(under, main)?;
        let before = hands::cursor();
        let glide = if open_windows::popups(main).is_empty() { self.glide } else { Duration::ZERO };
        self.travel((x, y), glide)?;
        // Some only notice a mouse that moves over them.
        hands::move_to(x + 1, y)?;
        sleep(Duration::from_millis(30));
        hands::move_to(x, y)?;
        self.moved_mouse(before);
        // Most tips and menus take about this long to show up.
        sleep(Duration::from_millis(500));
        Ok(())
    }

    /// Where on the screen it is right now.
    fn spot(&self, spot: Spot, seen: &Observation) -> Result<(i32, i32), String> {
        match spot {
            Spot::Point(x, y) => {
                let picture = seen.picture.as_ref().ok_or("points only work right after a look")?;
                Ok(picture.to_screen(x, y).ok_or("that's outside the picture")?)
            }
            Spot::Control(number) => {
                let control = seen.control(number).ok_or("there's no control with that number")?;
                Ok(self.elements.get(control.source).and_then(place).ok_or("it's not there anymore")?)
            }
            Spot::Named => Err("it isn't there yet".into()),
        }
    }

    /// Holds the left button from the first place to the last. The box hides if it's in the way.
    fn drag(&mut self, stops: &[Stop], held: Held, seen: &Observation) -> Result<(), String> {
        let points = stops.iter().map(|stop| self.spot(stop.spot, seen)).collect::<Result<Vec<_>, _>>()?;
        let ([first, .., last], main) = (points.as_slice(), self.expected.or_else(open_windows::front)) else {
            return Err("it needs a start and an end".into());
        };
        let main = main.unwrap_or_default();
        let part = |at: &(i32, i32)| Rect { left: at.0, top: at.1, right: at.0 + 1, bottom: at.1 + 1 };
        let road = points.iter().fold(part(first), |road, at| road.union(part(at)));
        let in_the_way = self.ours.filter(|ours| !open_windows::bounds(*ours).overlap(road).is_empty());
        let before = hands::cursor();
        show(in_the_way, false);
        let done = self.hold_along(&points, (*first, *last), held, main);
        show(in_the_way, true);
        self.moved_mouse(before);
        done
    }

    fn hold_along(
        &self,
        points: &[(i32, i32)],
        (first, last): ((i32, i32), (i32, i32)),
        held: Held,
        main: HWND,
    ) -> Result<(), String> {
        let at = |(x, y): (i32, i32)| unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        self.travel(first, self.glide)?;
        let (from, to) = (at(first), at(last));
        note!("mouse", "drags from {first:?} on {} to {last:?} on {}", about(from), about(to));
        self.may_touch(from, main)?;
        if self.is_off_limits(to) {
            return Err("the window it would end on is off limits".into());
        }
        sleep(Duration::from_millis(30));
        let _held = hands::Holding::of(held.with_a_button())?;
        // Some apps only start dragging after a moment, and only notice a mouse that moves in steps.
        sleep(Duration::from_millis(80));
        for (from, to) in points.iter().zip(&points[1..]) {
            const SLOWEST: Duration = Duration::from_millis(500);
            let far = f64::from(to.0 - from.0).hypot(f64::from(to.1 - from.1));
            // A drawn line has many short pieces, and shouldn't take forever.
            let least = Duration::from_millis(if points.len() > 2 { 20 } else { 200 });
            self.follow(Path { takes: SLOWEST.mul_f64((far / 1500.0).min(1.0)).max(least), ..Path::new(*from, *to, SLOWEST) })?;
        }
        // Where it's dropped has to notice it too.
        sleep(Duration::from_millis(120));
        Ok(())
    }

    /// Moves the mouse by these amounts from wherever it is, at the pace of a hand or over this long, and holds
    /// something meanwhile.
    fn aim(&mut self, moves: &[(i32, i32)], held: Held, takes: Option<u32>, until_still: bool) -> Result<(), String> {
        /// So that a game with few pictures a second notices the button, and where the mouse ended.
        const NOTICED: Duration = Duration::from_millis(120);
        let main = self.expected.or_else(open_windows::front).ok_or("no window is open")?;
        let wanted = takes.map(|takes| Duration::from_millis(takes.into()));
        if wanted.is_some() && self.hold_longest.is_zero() {
            return Err("the user doesn't want keys to be held (hold_longest is 0)".into());
        }
        let takes = wanted.map(|wanted| wanted.min(self.hold_longest));
        let (x, y) = hands::cursor();
        let under = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
        note!("mouse", "moves by {moves:?} from {x},{y} on {}, holding {:?} for {takes:?}", about(under), held.name());
        let mut in_the_way = None;
        if held.button.is_some() {
            in_the_way = open_windows::is_ours(under).then_some(under);
            if in_the_way.is_none() && open_windows::process(under) != open_windows::process(main) {
                let title = open_windows::title(under);
                return Err(format!("the mouse is on the window \"{title}\", so click into the game once first"));
            }
        }
        self.has_aimed |= !moves.is_empty();
        show(in_the_way, false);
        let done = self.move_holding(moves, held, takes, until_still, main);
        // Where it ended has to be noticed too, before anything else.
        sleep(NOTICED);
        show(in_the_way, true);
        if done? {
            note!("mouse", "nothing moved anymore, so it was let go early");
            return Ok(());
        }
        match takes.filter(|takes| wanted > Some(*takes)) {
            Some(takes) => Err(format!("it was let go after {} seconds, the longest the user allows", takes.as_secs())),
            None => Ok(()),
        }
    }

    /// True if it ended because the picture stood still.
    fn move_holding(
        &self,
        moves: &[(i32, i32)],
        held: Held,
        takes: Option<Duration>,
        until_still: bool,
        main: HWND,
    ) -> Result<bool, String> {
        /// So long after the start, and nothing has moved for so long.
        const STUCK: (Duration, Duration) = (Duration::from_millis(1000), Duration::from_millis(600));
        const STEP: Duration = Duration::from_millis(8);
        const NOTICED: Duration = Duration::from_millis(120);
        /// Like a keyboard: a key that stays down comes again after a moment, and then about 30 times a second.
        const REPEATS: (Duration, Duration) = (Duration::from_millis(500), Duration::from_millis(33));
        let _held = hands::Holding::of(held)?;
        let (pressed, mut repeated) = (Instant::now(), Duration::ZERO);
        let key = held.chords().last().map(|chord| chord.key);
        if held.button.is_some() {
            sleep(NOTICED);
        }
        let far = |(x, y): (i32, i32)| f64::from(x).hypot(f64::from(y));
        let all = moves.iter().copied().map(far).sum::<f64>();
        for by in if moves.is_empty() { &[(0, 0)] } else { moves } {
            let part = if all > 0.0 { far(*by) / all } else { 1.0 / moves.len().max(1) as f64 };
            let pace = || Duration::from_secs_f64((far(*by) / 1000.0).clamp(0.15, 2.0));
            let takes = takes.map_or_else(pace, |takes| takes.mul_f64(part));
            let (began, mut sent) = (Instant::now(), (0, 0));
            loop {
                let done = (began.elapsed().as_secs_f64() / takes.as_secs_f64().max(0.001)).min(1.0);
                let now = ((f64::from(by.0) * done).round() as i32, (f64::from(by.1) * done).round() as i32);
                if now != sent {
                    hands::move_by(now.0 - sent.0, now.1 - sent.1)?;
                    sent = now;
                }
                if done >= 1.0 {
                    break;
                }
                sleep(STEP);
                if STOP.load(SeqCst) {
                    return Err("it was interrupted partway".into());
                }
                if self.gives_way && guard::has_pressed() {
                    return Err("the user used the PC meanwhile, so it was let go early".into());
                }
                // Or it would be held down in there.
                if open_windows::front().is_some_and(|front| open_windows::process(front) != open_windows::process(main)) {
                    return Err("another window came to the front, so it was let go early".into());
                }
                if until_still
                    && pressed.elapsed() > STUCK.0
                    && self.eyes.still_for().is_some_and(|still| still.min(pressed.elapsed()) >= STUCK.1)
                {
                    return Ok(true);
                }
                if let Some(key) = key.filter(|_| pressed.elapsed() > REPEATS.0 && pressed.elapsed() > repeated + REPEATS.1) {
                    repeated = pressed.elapsed();
                    hands::repeat(key)?;
                }
            }
        }
        if held.button.is_some() {
            sleep(NOTICED);
        }
        Ok(false)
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
        let from = hands::cursor();
        if from == to {
            return Ok(());
        }
        self.follow(Path::new(from, to, glide))
    }

    fn follow(&self, path: Path) -> Result<(), String> {
        const STEP: Duration = Duration::from_millis(7);
        overlay::trail(path, self.look);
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

    /// Presses keys that take a picture of the screen, without the box in it. Windows needs a moment until it has
    /// the picture, and then often shows a window of its own.
    fn screenshot(&self, chord: Chord) -> Result<(), String> {
        let before = open_windows::front();
        if let Some(ours) = self.ours {
            picture::leave_out(ours, true);
            // Until it's really gone.
            sleep(Duration::from_millis(50));
        }
        let pressed = hands::chord(chord);
        wait_for(Duration::from_millis(2500), || open_windows::front() != before);
        sleep(Duration::from_millis(150));
        if let Some(ours) = self.ours {
            picture::leave_out(ours, false);
        }
        pressed
    }

    fn moved_mouse(&mut self, before: (i32, i32)) {
        let first = self.mouse.map_or(before, |(first, left)| if left == before { first } else { before });
        self.mouse = Some((first, hands::cursor()));
    }

    /// What's in the window and on the screen right now.
    fn read(&mut self, picture: bool) -> Result<Observation, String> {
        self.windows = open_windows::open();
        self.elements.clear();
        self.expected = self.window();
        // Next to the user, it only looks when it needs to.
        self.eyes.follow(self.expected.filter(|window| self.own.is_none() && !self.is_off_limits(*window)));
        self.monitors = self.look_at_monitors(self.expected);
        let monitors = self.monitors.clone();
        let drawing = overlay::describe(self.expected);
        self.seen_around = self.around;
        let everything = self.around.and_then(|area| picture::take_around(area, &Source::Screen(self.ours), || self.private()));
        let Some(window) = self.expected else {
            let title = "nothing, only the desktop".into();
            let (picture, shows_all) = (everything, self.around.is_some());
            return Ok(Observation { title, drawing, monitors, picture, shows_all, ..Observation::default() });
        };
        // An off limits window's title can say a lot too.
        let shown = |window: &HWND| if self.is_off_limits(*window) { "(private)".into() } else { open_windows::title(*window) };
        let mut seen =
            Observation { drawing, monitors, windows: self.windows.iter().map(shown).collect(), ..Observation::default() };
        if self.is_off_limits(window) {
            (seen.shows_all, seen.off_limits, seen.picture) = (everything.is_some(), true, everything);
            return Ok(seen);
        }
        seen.app = open_windows::program(window);
        seen.title = open_windows::title(window);
        if !open_windows::responds(window, PATIENCE) {
            note!("window", "{} doesn't respond", about(window));
            let whole = || picture::take(open_windows::bounds(window), &Source::Screen(self.ours));
            (seen.frozen, seen.shows_all) = (true, everything.is_some());
            seen.picture = everything.or_else(whole);
            return Ok(seen);
        }
        self.wait_for_page(window);
        let popups = open_windows::popups(window);
        let area = popups.iter().fold(open_windows::bounds(window), |area, popup| area.union(open_windows::bounds(*popup)));
        let (controls, elements) = self.list(window, area, popups.is_empty());
        self.elements = elements;
        seen.controls = tidy(controls, area);
        seen.place = Some((window.0 as isize, area, popups.len()));
        if everything.is_some() {
            (seen.shows_all, seen.picture) = (true, everything);
        } else if picture || seen.is_bare() {
            seen.picture = picture::take(area, &self.source());
        }
        note!("window", "{}, from {},{} to {},{}", about(window), area.left, area.top, area.right, area.bottom);
        for popup in popups {
            note!("over it", "{}", about(popup));
        }
        Ok(seen)
    }
}

impl Drop for WinDesk {
    /// Puts the mouse back where the user had it, unless they've moved it since.
    fn drop(&mut self) {
        if let Some((first, left)) = self.mouse
            && self.puts_mouse_back
            && !self.has_aimed
            && hands::cursor() == left
        {
            _ = self.travel(first, Duration::ZERO);
        }
        if let Some(own) = &self.own {
            if own.stays {
                overlay::bring_cursor_back();
            } else {
                overlay::forget_cursor();
            }
            // The user gets their window back too, unless they've gone elsewhere since.
            if let Some(lent) = own.lent.filter(|_| self.puts_mouse_back && own.window == open_windows::front()) {
                open_windows::bring_to_front(lent);
            }
        }
    }
}

impl Desk for WinDesk {
    fn needs(&mut self, action: &Action, seen: &Observation) -> Needs {
        if matches!(action, Action::Run(_)) {
            return Needs::Nothing;
        }
        let pointed_at = self.pointed_at(action, seen);
        if let (Some(own), Some(window)) = (&mut self.own, pointed_at) {
            (own.window, own.process, own.field) = (Some(window), open_windows::process(window), None);
            self.expected = Some(window);
        }
        let way = self.way(action, seen);
        let is_theirs = self.window().is_some_and(|window| window == unsafe { GetForegroundWindow() });
        let needs = match way {
            Way::Hands if self.own.is_some() && !is_theirs => Needs::Moment,
            Way::Hands => Needs::Hands,
            Way::Nothing => Needs::Nothing,
            _ if is_theirs => Needs::Window,
            _ => Needs::Nothing,
        };
        if let Some(own) = &mut self.own {
            own.way = Some(way);
        }
        needs
    }

    fn observe(&mut self, picture: bool) -> Result<Observation, String> {
        self.choose_window();
        self.give_back();
        // Before `forget`, because the user may go on with something until then.
        self.uncover()?;
        guard::forget();
        self.read(picture)
    }

    /// What the user did meanwhile still counts, because the rest of the answer was written before it.
    fn glance(&mut self) -> Result<Observation, String> {
        let before = self.own.as_ref().map(|own| (own.window, own.front));
        self.choose_window();
        if let (Some(own), Some((window, front))) = (&mut self.own, before)
            && own.window == window
        {
            // What was done may still open another one, until the next look.
            own.front = front;
        }
        self.uncover()?;
        // It may be waiting for something to come up.
        self.blank = None;
        let seen_around = self.seen_around;
        let seen = self.read(false);
        // Claude still goes by the picture it has.
        self.seen_around = seen_around;
        seen
    }

    fn target(&mut self, action: &Action, seen: &Observation) -> Target {
        if let Some(window) = self.pointed_at(action, seen).filter(|_| self.own.is_none())
            && open_windows::bring_to_front(window)
        {
            self.expected = Some(window);
        }
        let way = self.own.as_ref().and_then(|own| own.way.clone()).unwrap_or(Way::Hands);
        if matches!(way, Way::Hands) && uses_window(action) {
            // What has the keyboard is only known there. If it doesn't work, `perform` says so.
            _ = self.come_forward();
        }
        let window = self.window().unwrap_or_default();
        let field = self.own.as_ref().and_then(|own| own.field.as_ref()).filter(|_| !matches!(way, Way::Hands));
        let focus = match action {
            _ if !open_windows::responds(window, open_windows::MOMENT) => Default::default(),
            _ if matches!(action, Action::Type(_) | Action::Key(_)) || action.held().chords().next().is_some() => {
                field.map_or_else(|| self.reader.focus(), |field| self.reader.focus_on(field))
            }
            _ => Default::default(),
        };
        // Where something is dropped decides what happens to it.
        let spot = match action {
            Action::Press(_, spot, _) => Some(*spot),
            Action::Drag(stops, _) => stops.last().map(|stop| stop.spot),
            _ => None,
        };
        let control = match spot {
            Some(Spot::Control(number)) => seen.control(number).and_then(pressed),
            // On a picture, whatever is listed at that point says what it is.
            Some(Spot::Point(x, y)) => seen.at(x, y).and_then(pressed),
            Some(Spot::Named) => None,
            None if action.held().button.is_some() => seen.at_screen(hands::cursor()).and_then(pressed),
            None => None,
        };
        Target {
            control,
            app: open_windows::program(window),
            class: open_windows::class(window),
            focus: focus.name,
            password: focus.password,
            text: focus.text,
            runs: open_windows::is_run_box(window),
            off_limits: self.is_off_limits(window),
        }
    }

    fn output(&mut self) -> Option<Ran> {
        self.ran.take()
    }

    fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String> {
        let way = self.own.as_mut().and_then(|own| own.way.take());
        if let Action::Run(command) = action {
            self.ran = Some(command::run(command, self.command_time, || !STOP.load(SeqCst))?);
            // It may have opened or closed a window.
            self.expected = None;
            return Ok(());
        }
        if let (Action::Type(_), Some(window)) = (action, self.window())
            && !open_windows::responds(window, PATIENCE)
        {
            // It would all come out later, wherever the keyboard is by then. Nobody knows either if it's a password field.
            return Err("the app isn't responding".into());
        }
        self.acted |= uses_window(action) || matches!(action, Action::Open(..) | Action::Switch(_) | Action::Place(..));
        if let Some(own) = &mut self.own {
            own.front = own.front.or_else(open_windows::front);
        }
        match way {
            Some(way @ (Way::Offer(_) | Way::Remember | Way::Fill(_) | Way::Messages(_))) => {
                let done = self.perform_alone(way, action, seen);
                sleep(Duration::from_millis(40));
                return done;
            }
            Some(Way::Hands) if uses_window(action) => {
                self.come_forward()?;
                overlay::put_cursor_away();
                if let Some(own) = &mut self.own {
                    own.field = None;
                    own.can_go_back = !matches!(action, Action::Press(..) | Action::Hover(_));
                }
            }
            _ => {}
        }
        // Drawings are the user's to touch, and not in Claude's way.
        let _through = uses_window(action).then(overlay::Through::start);
        if uses_window(action) && self.expected.is_some_and(|expected| open_windows::front() != Some(expected)) {
            return Err("another window came to the front".into());
        }
        if matches!(action, Action::Type(_) | Action::Key(_)) || !action.held().is_empty() {
            wait_for(Duration::from_secs(2), || !hands::modifier_is_down());
        }
        let go_on = || !STOP.load(SeqCst);
        let result = match action {
            Action::Open(name, monitor) => self.open(name, *monitor),
            Action::Place(window, room, monitor) => self.place(*window, *room, *monitor),
            Action::Switch(number) => {
                let window = number
                    .checked_sub(1)
                    .and_then(|index| self.windows.get(index))
                    .ok_or("there's no window with that number")?;
                if let Some(own) = &mut self.own {
                    // Nothing has to come to the front for that.
                    (own.window, own.field) = (Some(*window), None);
                    if open_windows::is_minimized(*window) {
                        unsafe { _ = ShowWindow(*window, SW_SHOWNOACTIVATE) };
                    }
                    own.front = None;
                    self.expected = None;
                    return Ok(());
                }
                if open_windows::bring_to_front(*window) { Ok(()) } else { Err("Windows didn't let it come to the front".into()) }
            }
            Action::Press(press, spot, held) => self.press(*press, *spot, *held, seen),
            Action::Hover(spot) => self.hover(*spot, seen),
            Action::Drag(stops, held) => self.drag(stops, *held, seen),
            Action::Aim(moves, held, takes, until_still) => self.aim(moves, *held, *takes, *until_still),
            Action::Type(text) => hands::type_text(text, go_on),
            Action::Key(chord) if takes_picture(*chord) => self.screenshot(*chord),
            Action::Key(chord) => hands::chord(*chord),
            Action::Scroll(direction, steps, held) => {
                let _held = hands::Holding::of(*held)?;
                self.scroll(*direction, *steps)
            }
            Action::Wait(seconds) => {
                let (window, source) = (self.window(), self.source());
                let may_remember = window.is_some_and(|window| !self.is_off_limits(window));
                let look = || self.eyes.look(window, &source, may_remember);
                let (longest, patience) = (Duration::from_secs((*seconds).into()), self.patience.filter(|_| self.acted));
                self.frozen = watch::wait_for_news(&self.known, longest, patience, look, || !go_on());
                return Ok(());
            }
            Action::Draw(Change::Draw(draft)) => {
                let control = |number: usize, name: Option<&str>| {
                    let number = name.map_or(Ok(number), |name| seen.meant(number, name))?;
                    seen.control(number).map(|control| control.rect).ok_or_else(|| "there's no control with that number".into())
                };
                let draft = match &draft.kind {
                    Kind::Image(art) => &Draft { kind: Kind::Image(Art::Ready(self.image(art, seen)?)), ..draft.clone() },
                    _ => draft,
                };
                return overlay::draw(draft, seen.picture.as_ref(), control);
            }
            Action::Draw(change) => return overlay::change(change),
            Action::Set(..)
            | Action::Settings
            | Action::Run(_)
            | Action::Forget
            | Action::Note(_)
            | Action::Unnote(_)
            | Action::Look
            | Action::LookAround(_)
            | Action::WaitFor(..)
            | Action::Say(_)
            | Action::Explain(_)
            | Action::Done(_)
            | Action::Ask(_) => return Ok(()),
        };
        self.expected = None;
        if self.own.is_some() && matches!(action, Action::Press(..) | Action::Hover(_) | Action::Drag(..)) {
            overlay::leave_cursor_at(hands::cursor(), self.look);
        }
        // So that the next action in the same answer finds the app ready.
        sleep(Duration::from_millis(40));
        result
    }

    fn loose(&mut self, names: &[String]) -> Vec<String> {
        overlay::loose(names)
    }

    fn settle(&mut self) -> bool {
        let mut last = Vec::new();
        let (window, source) = (self.window(), self.source());
        let may_remember = window.is_some_and(|window| !self.is_off_limits(window));
        let look = || {
            last = self.eyes.look(window, &source, may_remember).small;
            last.clone()
        };
        let still = watch::settle(look, || STOP.load(SeqCst));
        (self.known, self.acted) = (last, false);
        still
    }

    fn look_around(&mut self, monitor: Option<usize>) -> Result<(), String> {
        let monitor = match (monitor, self.window()) {
            (Some(number), _) => self.monitors.get(number)?.clone(),
            (None, Some(window)) => monitors::of(window),
            (None, None) => monitors::at(hands::cursor()),
        };
        self.around = Some(monitor.area);
        Ok(())
    }

    fn looked_around(&mut self) {
        self.around = None;
    }

    fn is_frozen(&mut self) -> bool {
        std::mem::take(&mut self.frozen)
    }

    fn missed(&mut self) -> Option<Missed> {
        self.eyes.missed()
    }

    fn light(&mut self, picture: &Picture) -> Option<Vec<u8>> {
        if self.seen_around == Some(picture.area) {
            let size = (picture.width, picture.height);
            return picture::around(picture.area, &Source::Screen(self.ours), size, || self.private())
                .map(|pixels| watch::light(&pixels));
        }
        picture::light_now(picture, &self.source())
    }
}

/// Where Kitesurf's own cursor scrolls: where it is, or in the middle if that's outside.
fn scrolled(window: HWND) -> (i32, i32) {
    let area = open_windows::bounds(window);
    let is_inside = |(x, y): &(i32, i32)| (area.left..area.right).contains(x) && (area.top..area.bottom).contains(y);
    overlay::cursor_at().filter(is_inside).unwrap_or_else(|| area.center())
}

/// Whether it happens inside the window that was read.
fn uses_window(action: &Action) -> bool {
    matches!(
        action,
        Action::Press(..)
            | Action::Hover(_)
            | Action::Drag(..)
            | Action::Aim(..)
            | Action::Type(_)
            | Action::Key(_)
            | Action::Scroll(..)
    )
}

/// PrintScreen in any form, or Win+Shift+S.
fn takes_picture(chord: Chord) -> bool {
    const PRINT_SCREEN: u16 = 0x2C;
    chord.key == PRINT_SCREEN || (chord.win && chord.shift && chord.key == u16::from(b'S'))
}

/// A window, for the log.
fn about(window: HWND) -> String {
    format!("\"{}\" ({}, {})", open_windows::title(window), open_windows::program(window), open_windows::class(window))
}

/// Neither of them covers any of the other.
fn apart(one: HWND, other: HWND) -> bool {
    open_windows::bounds(one).overlap(open_windows::bounds(other)).is_empty()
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
