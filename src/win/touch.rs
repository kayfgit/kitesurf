//! The windows with the drawings and the frame around the one under the mouse, and what the user does there. Windows
//! only sends the mouse to a see-through window where something is painted, so everything around still gets its clicks.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::menu::{self, Entry};
use super::overlay::{Through, now, stage};
use super::surface::{Surface, put};
use super::windows_list::is_ours;
use crate::ink::{Edit, Grip, Handle, Handles, Hold, Point, called, part, whole};
use crate::screen::Rect;

/// The menu of a drawing was closed, with what was picked.
pub const PICKED: u32 = WM_APP + 3;
const TICK: usize = 1;
// What's held down while the mouse moves; not worth a whole feature of the `windows` crate.
const MK_LBUTTON: u32 = 1;
const MK_SHIFT: u32 = 4;
/// How often the mouse is looked at, in milliseconds: while there's a frame, and while the drawings can't notice it.
const WATCHING: u32 = 80;
const RESTING: u32 = 150;
/// How long the frame stays when the mouse leaves the drawing for the empty part of its frame, so that its cross and
/// corners can be reached.
const STAYS: Duration = Duration::from_millis(900);

/// Whether the user can take hold of the drawings.
static TOUCHABLE: AtomicBool = AtomicBool::new(true);
/// How many of Claude's clicks and drags are going on, which have to go through.
static THROUGH: AtomicU32 = AtomicU32::new(0);

/// Lets the mouse through where it should be.
pub fn set_through(drawing: HWND, frame: HWND) {
    // One after the other, or two of them could leave it half done.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // Never called by the thread of these windows once they're known: it has to answer for each of them.
    let claude = THROUGH.load(SeqCst) > 0;
    for (window, through) in [(drawing, claude || !TOUCHABLE.load(SeqCst)), (frame, claude)] {
        if window.is_invalid() {
            continue;
        }
        unsafe {
            let (before, bit) = (GetWindowLongPtrW(window, GWL_EXSTYLE), WS_EX_TRANSPARENT.0 as isize);
            let after = if through { before | bit } else { before & !bit };
            if after != before {
                SetWindowLongPtrW(window, GWL_EXSTYLE, after);
            }
        }
    }
}

pub fn set_touchable(can: bool) {
    TOUCHABLE.store(can, SeqCst);
}

pub fn claude_clicks(starts: bool) {
    if starts {
        THROUGH.fetch_add(1, SeqCst)
    } else {
        THROUGH.fetch_sub(1, SeqCst)
    };
}

/// What the mouse is on.
struct Over {
    /// A whole drawing, or a part of one after a double click.
    name: String,
    handles: Handles,
    since: Instant,
}

/// The mouse button is down on this.
enum Held {
    Grip(Grip),
    Cross,
}

pub struct Show {
    pub drawing: HWND,
    pub frame: HWND,
    pub is_moving: bool,
    surface: Option<Surface>,
    over: Option<Over>,
    held: Option<Held>,
    /// While the menu is open: what it's for, and the part that was under the mouse.
    menu: Option<(String, String)>,
    /// What was just let go, which gets its frame back once it's painted.
    again: Option<String>,
}

impl Show {
    pub fn new(drawing: HWND, frame: HWND) -> Self {
        Self { drawing, frame, is_moving: false, surface: None, over: None, held: None, menu: None, again: None }
    }

    /// Paints everything as it is now.
    pub fn tick(&mut self) {
        let now = now();
        let mut stage = stage();
        let (moving, marks, space, reach) = (stage.is_moving(now), stage.marks(now), stage.space, stage.reach());
        drop(stage);
        match reach {
            Some(part) => put(self.drawing, &mut self.surface, &marks, part, space),
            None => unsafe { _ = ShowWindow(self.drawing, SW_HIDE) },
        }
        self.is_moving = moving;
        if moving && self.held.is_none() && self.menu.is_none() {
            self.leave();
        }
        if !moving && self.held.is_none() {
            // Windows keeps a copy of its own.
            self.surface = None;
            if let Some(name) = self.again.take() {
                self.show(name);
            }
        }
        self.watch(false);
    }

    /// Looks at what the mouse is on. `surely` is for when Windows said that it's on a drawing.
    pub fn watch(&mut self, surely: bool) {
        let mut at = POINT::default();
        unsafe { _ = GetCursorPos(&mut at) };
        if !self.is_moving && self.held.is_none() && self.menu.is_none() {
            self.look_under(at, surely);
        }
        let there = !self.is_moving && !stage().is_empty();
        unsafe {
            match (&self.over, there) {
                (Some(_), _) => _ = SetTimer(Some(self.drawing), TICK, WATCHING, None),
                (None, true) if !TOUCHABLE.load(SeqCst) => _ = SetTimer(Some(self.drawing), TICK, RESTING, None),
                // Windows says when the mouse comes back.
                _ => _ = KillTimer(Some(self.drawing), TICK),
            }
        }
    }

    fn look_under(&mut self, at: POINT, surely: bool) {
        if THROUGH.load(SeqCst) > 0 {
            return self.leave(); // That's Claude's mouse.
        }
        let stage = stage();
        let at = local(at, stage.space);
        if let Some(over) = &mut self.over
            && over.handles.find(at).is_some()
        {
            over.since = Instant::now();
            return;
        }
        let found = stage.hit(at, surely).map(|name| whole(name).to_owned());
        drop(stage);
        match (&mut self.over, found) {
            (Some(over), Some(found)) if whole(&over.name) == found => over.since = Instant::now(),
            (_, Some(found)) => self.show(found),
            (Some(over), None) if over.handles.surrounds(at) && over.since.elapsed() < STAYS => {}
            _ => self.leave(),
        }
    }

    /// Puts the frame around something.
    fn show(&mut self, name: String) {
        let stage = stage();
        let (frame, space) = (stage.frame(&name), stage.space);
        drop(stage);
        let Some(frame) = frame else { return self.leave() };
        let handles = Handles::new(frame, space, !TOUCHABLE.load(SeqCst));
        let whole = Rect { left: 0, top: 0, right: space.width(), bottom: space.height() };
        put(self.frame, &mut None, &handles.marks(), handles.reach().overlap(whole), space);
        unsafe { _ = SetWindowPos(self.frame, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        self.over = Some(Over { name, handles, since: Instant::now() });
    }

    fn leave(&mut self) {
        if self.over.take().is_some() {
            unsafe { _ = ShowWindow(self.frame, SW_HIDE) };
        }
    }

    /// The mouse did something on one of the two windows. False if it's not about that.
    pub fn on_mouse(&mut self, message: &MSG) -> bool {
        let buttons = message.wParam.0 as u32;
        match message.message {
            WM_MOUSEMOVE => self.moved(message.pt, buttons),
            WM_LBUTTONDOWN => self.take(message.pt),
            WM_LBUTTONUP => self.let_go(message.pt),
            WM_LBUTTONDBLCLK => self.take_part(message.pt),
            WM_RBUTTONUP if self.held.is_none() => self.open_menu(message.pt),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => self.pass_on(message),
            _ => return false,
        }
        true
    }

    fn moved(&mut self, at: POINT, buttons: u32) {
        match &mut self.held {
            Some(_) if buttons & MK_LBUTTON == 0 => self.let_go(at),
            Some(Held::Grip(grip)) => {
                let mut stage = stage();
                let at = local(at, stage.space);
                let is_there = stage.pull(grip, at, buttons & MK_SHIFT != 0);
                drop(stage);
                if !is_there {
                    self.held = None;
                } else if grip.moved {
                    // The frame comes back when it's let go.
                    self.leave();
                }
                self.is_moving = true;
            }
            Some(Held::Cross) => {}
            None => {
                self.watch(true);
                unsafe { SetCursor(LoadCursorW(None, self.shape(at)).ok()) };
            }
        }
    }

    /// How the mouse looks there.
    fn shape(&self, at: POINT) -> PCWSTR {
        let handles = self.over.as_ref().map(|over| over.handles);
        match handles.and_then(|handles| handles.find(local(at, stage().space)).zip(Some(handles.frame.angle))) {
            Some((Handle::Hold(Hold::Size(x, y)), angle)) => {
                let direction = (y.atan2(x).to_degrees() + angle).rem_euclid(180.0);
                [IDC_SIZEWE, IDC_SIZENWSE, IDC_SIZENS, IDC_SIZENESW][(direction / 45.0).round() as usize % 4]
            }
            Some((Handle::Cross | Handle::Hold(Hold::Turn), _)) => IDC_HAND,
            _ => IDC_SIZEALL,
        }
    }

    fn take(&mut self, at: POINT) {
        // Also while it's still moving, when there's no frame.
        self.look_under(at, true);
        let Some(over) = &self.over else { return };
        let stage = stage();
        let at = local(at, stage.space);
        self.held = match over.handles.find(at) {
            Some(Handle::Cross) => Some(Held::Cross),
            Some(Handle::Hold(hold)) => stage.grab(&over.name, hold, at).map(Held::Grip),
            None => stage.grab(&over.name, Hold::Move, at).map(Held::Grip),
        };
        drop(stage);
        // From now on the mouse is ours wherever it goes. Not with the frame, which hides meanwhile.
        unsafe { SetCapture(self.drawing) };
    }

    fn let_go(&mut self, at: POINT) {
        let Some(held) = self.held.take() else { return };
        unsafe { _ = ReleaseCapture() };
        match held {
            Held::Grip(grip) if grip.moved => {
                self.again = Some(grip.name.clone());
                stage().let_go(grip);
                // Paints it once more, and brings the frame back.
                self.is_moving = true;
            }
            Held::Grip(_) => {}
            Held::Cross => {
                let at = local(at, stage().space);
                if let Some(over) = self.over.as_ref().filter(|over| over.handles.find(at) == Some(Handle::Cross)) {
                    self.edit(&over.name.clone(), Edit::Delete);
                }
            }
        }
    }

    /// A double click takes one part of a drawing, and another one all of it again.
    fn take_part(&mut self, at: POINT) {
        let stage = stage();
        let name = stage.hit(local(at, stage.space), true).map(|name| part(name).to_owned());
        drop(stage);
        let is_part = self.over.as_ref().is_some_and(|over| over.name.contains('.'));
        if let Some(name) = name {
            self.show(if is_part { whole(&name).into() } else { name });
        }
    }

    /// Scrolls what's below.
    fn pass_on(&self, &MSG { message, wParam: wheel, lParam: place, pt, .. }: &MSG) {
        // On another thread, because this one has to answer when its windows change.
        _ = thread::Builder::new().name("scroll".into()).spawn(move || {
            let _through = Through::start();
            let below = unsafe { WindowFromPoint(pt) };
            if !below.is_invalid() && !is_ours(below) {
                unsafe { _ = PostMessageW(Some(below), message, wheel, place) };
            }
        });
    }

    fn open_menu(&mut self, at: POINT) {
        if self.menu.is_some() {
            return;
        }
        self.look_under(at, true);
        let Some(over) = &self.over else { return };
        let stage = stage();
        let under = stage.hit(local(at, stage.space), true).map_or(over.name.as_str(), part).to_owned();
        let name = over.name.clone();
        let is_part = name.contains('.');
        let (parts, others) = (stage.parts(whole(&name)), stage.parts("all") > stage.parts(whole(&name)));
        let mut entries = vec![Entry::new(COPY, "Make a copy"), Entry::new(FLIP, "Flip")];
        if others || is_part {
            entries.extend([Entry::new(FRONT, "Bring to the front"), Entry::new(BACK, "Send to the back")]);
        }
        if is_part {
            entries.push(Entry::new(WHOLE, format!("Take all of {}", called(whole(&name)))));
        } else if parts > 1 && under.contains('.') {
            entries.push(Entry::new(PART, format!("Take only {}\tDouble-click", called(&under))));
        }
        if stage.can_undo() {
            entries.push(Entry::new(UNDO, "Undo"));
        }
        entries.extend([Entry::line(), Entry::new(DELETE, format!("Delete {}", called(&name)))]);
        if others {
            entries.push(Entry::new(DELETE_ALL, "Delete all drawings"));
        }
        drop(stage);
        // On a thread of its own, so that drawings and the cursor go on meanwhile.
        let drawing = self.drawing.0 as isize;
        let pick = move || {
            let picked = menu::pick_alone(&entries);
            unsafe { _ = PostMessageW(Some(HWND(drawing as *mut _)), PICKED, WPARAM(picked), LPARAM(0)) };
        };
        if thread::Builder::new().name("menu".into()).spawn(pick).is_ok() {
            self.menu = Some((name, under));
        }
    }

    pub fn picked(&mut self, what: usize) {
        let Some((name, under)) = self.menu.take() else { return };
        match what {
            COPY => self.edit(&name, Edit::Copy),
            FLIP => self.edit(&name, Edit::Flip),
            FRONT => self.edit(&name, Edit::Front),
            BACK => self.edit(&name, Edit::Back),
            DELETE => self.edit(&name, Edit::Delete),
            DELETE_ALL => self.edit(&name, Edit::DeleteAll),
            UNDO => {
                stage().undo(now());
                self.changed();
            }
            PART => self.show(under),
            WHOLE => self.show(whole(&name).into()),
            _ => self.watch(false),
        }
    }

    fn edit(&mut self, name: &str, edit: Edit) {
        stage().edit(name, edit, now());
        self.changed();
    }

    fn changed(&mut self) {
        self.leave();
        self.is_moving = true;
    }
}

/// Puts the drawings over everything else, except for Kitesurf's own box: its buttons have to work.
pub fn raise(drawing: HWND) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    unsafe {
        _ = SetWindowPos(drawing, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let mut last = None;
        while let Ok(next) = FindWindowExW(None, last, PCWSTR::null(), w!("Kitesurf")) {
            if is_ours(next) && IsWindowVisible(next).as_bool() {
                _ = SetWindowPos(next, Some(HWND_TOPMOST), 0, 0, 0, 0, flags | SWP_ASYNCWINDOWPOS);
            }
            last = Some(next);
        }
    }
}

const COPY: usize = 1;
const FLIP: usize = 2;
const FRONT: usize = 3;
const BACK: usize = 4;
const PART: usize = 5;
const WHOLE: usize = 6;
const UNDO: usize = 7;
const DELETE: usize = 8;
const DELETE_ALL: usize = 9;

/// A point of all monitors, counted from the corner of the one with the drawings.
fn local(at: POINT, space: Rect) -> Point {
    Point { x: (at.x - space.left) as f32, y: (at.y - space.top) as f32 }
}
