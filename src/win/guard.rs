//! Watches the real mouse and keyboard while Claude is working, so that the user always comes first:
//! Escape stops everything, and touching anything else pauses it, if the settings say so. Runs only during a task.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::thread::{self, JoinHandle, sleep};
use std::time::Duration;

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::windows_list::is_ours;

/// Set to stop the task; nothing more is clicked or typed after that.
pub static STOP: AtomicBool = AtomicBool::new(false);

static MOUSE: Touches = Touches::new();
static KEYBOARD: Touches = Touches::new();
static ASKING: AtomicBool = AtomicBool::new(false);
static ANSWER: AtomicU8 = AtomicU8::new(NONE);

const NONE: u8 = 0;
const YES: u8 = 1;
const NO: u8 = 2;

/// How long after the last touch the user counts as finished, in milliseconds.
const QUIET: u64 = 1000;
/// A mouse can tremble this much on its own, in pixels.
const TREMBLE: i32 = 12;

const ESCAPE: u32 = 0x1B;
const ENTER: u32 = 0x0D;
const CTRL: i32 = 0x11;

fn now() -> u64 {
    unsafe { GetTickCount64() }
}

/// What the user did with the mouse or with the keyboard.
struct Touches {
    last: AtomicU64,
    /// Of those that weren't only moving the mouse.
    pressed: AtomicU64,
    /// Clicks, keys and scrolling since `forget`. Moving the mouse changes nothing on the screen.
    presses: AtomicU32,
}

impl Touches {
    const fn new() -> Self {
        Self { last: AtomicU64::new(0), pressed: AtomicU64::new(0), presses: AtomicU32::new(0) }
    }

    fn touched(&self, pressed: bool, now: u64) {
        self.last.store(now, SeqCst);
        if pressed {
            self.pressed.store(now, SeqCst);
            self.presses.fetch_add(1, SeqCst);
        }
    }

    /// Whether the last touch was less than `quiet` milliseconds ago.
    fn is_recent(&self, now: u64, quiet: u64) -> bool {
        now.saturating_sub(self.last.load(SeqCst)) < quiet
    }

    /// The same for the last click or key.
    fn was_pressed(&self, now: u64, quiet: u64) -> bool {
        now.saturating_sub(self.pressed.load(SeqCst)) < quiet
    }
}

/// What Claude waits for, from the settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause {
    pub mouse: bool,
    /// Moving it is enough, without a click.
    pub moving: bool,
    pub keyboard: bool,
    /// How long after the last touch it goes on.
    pub quiet: Duration,
}

impl Pause {
    /// Only what the user wants it to pause for. The rest counts as if nothing happened.
    fn counts<'a>(self, mouse: &'a Touches, keyboard: &'a Touches) -> impl Iterator<Item = &'a Touches> {
        [(self.mouse, mouse), (self.keyboard, keyboard)].into_iter().filter_map(|(counts, touches)| counts.then_some(touches))
    }

    fn must_wait(self, mouse: &Touches, keyboard: &Touches, now: u64) -> bool {
        let quiet = self.quiet.as_millis() as u64;
        self.counts(mouse, keyboard)
            .any(|touches| if self.moving { touches.is_recent(now, quiet) } else { touches.was_pressed(now, quiet) })
    }

    fn may_have_changed(self, mouse: &Touches, keyboard: &Touches) -> bool {
        self.counts(mouse, keyboard).any(|touches| touches.presses.load(SeqCst) != 0)
    }
}

pub struct Guard {
    thread: Option<JoinHandle<()>>,
    id: u32,
}

impl Guard {
    /// None if Windows refuses. Then nothing may run, because Escape wouldn't stop it.
    pub fn start() -> Option<Self> {
        STOP.store(false, SeqCst);
        ANSWER.store(NONE, SeqCst);
        ASKING.store(false, SeqCst);
        nobody_touched();
        let (ready, is_ready) = channel();
        let thread = thread::Builder::new().name("guard".into()).stack_size(256 * 1024).spawn(move || unsafe {
            let module = GetModuleHandleW(None).ok().map(Into::into);
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0);
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
            _ = ready.send((keyboard.is_ok() && mouse.is_ok()).then(|| GetCurrentThreadId()));
            if keyboard.is_ok() && mouse.is_ok() {
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
            }
            for hook in [keyboard, mouse].into_iter().flatten() {
                _ = UnhookWindowsHookEx(hook);
            }
        });
        let thread = thread.ok()?;
        let id = is_ready.recv().ok().flatten()?;
        Some(Self { thread: Some(thread), id })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        unsafe { _ = PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
}

/// Whether the user is using the mouse or keyboard right now.
pub fn in_use() -> bool {
    let now = now();
    MOUSE.is_recent(now, QUIET) || KEYBOARD.is_recent(now, QUIET)
}

/// Whether the user clicked or typed since `forget`.
pub fn has_pressed() -> bool {
    MOUSE.presses.load(SeqCst) + KEYBOARD.presses.load(SeqCst) != 0
}

/// What the user did until now is on the screen that's about to be read.
pub fn forget() {
    MOUSE.presses.store(0, SeqCst);
    KEYBOARD.presses.store(0, SeqCst);
}

fn nobody_touched() {
    for touches in [&MOUSE, &KEYBOARD] {
        touches.last.store(0, SeqCst);
        touches.pressed.store(0, SeqCst);
    }
    forget();
}

/// Waits until the user has finished with the mouse and keyboard, as far as it should pause for them. True if
/// they clicked or typed since `forget`, so the screen may have changed. `paused` runs once, if there's a wait.
pub fn step_aside(pause: Pause, paused: impl FnOnce()) -> bool {
    let busy = || pause.must_wait(&MOUSE, &KEYBOARD, now()) && !STOP.load(SeqCst);
    if busy() {
        paused();
        while busy() {
            sleep(Duration::from_millis(40));
        }
    }
    pause.may_have_changed(&MOUSE, &KEYBOARD)
}

/// Waits for `answer`, or for Ctrl+Enter or Escape.
pub fn ask() -> bool {
    ANSWER.store(NONE, SeqCst);
    ASKING.store(true, SeqCst);
    let answer = loop {
        let answer = ANSWER.load(SeqCst);
        if STOP.load(SeqCst) {
            break NO;
        } else if answer != NONE {
            break answer;
        }
        sleep(Duration::from_millis(30));
    };
    ASKING.store(false, SeqCst);
    // Answering isn't using the PC for something else.
    nobody_touched();
    answer == YES
}

pub fn answer(yes: bool) {
    ANSWER.store(if yes { YES } else { NO }, SeqCst);
}

thread_local! {
    /// The key whose release is swallowed too, because its press was.
    static SWALLOWED: Cell<u32> = const { Cell::new(0) };
    static RESTING: Cell<(POINT, u64)> = const { Cell::new((POINT { x: 0, y: 0 }, 0)) };
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if !event.flags.contains(LLKHF_INJECTED) && take_key(event.vkCode, event.flags.contains(LLKHF_UP)) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// True if other apps shouldn't get the key.
fn take_key(key: u32, up: bool) -> bool {
    if up {
        return SWALLOWED.replace(0) == key;
    }
    let asking = ASKING.load(SeqCst);
    let swallow = match key {
        ESCAPE if asking => {
            answer(false);
            true
        }
        ESCAPE => {
            STOP.store(true, SeqCst);
            true
        }
        ENTER if asking && unsafe { GetAsyncKeyState(CTRL) } < 0 => {
            answer(true);
            true
        }
        // Shift, Ctrl, Alt and Windows do nothing by themselves.
        0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 => {
            KEYBOARD.touched(false, now());
            false
        }
        _ => {
            KEYBOARD.touched(true, now());
            false
        }
    };
    if swallow {
        SWALLOWED.set(key);
    }
    swallow
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if event.flags & LLMHF_INJECTED == 0 {
            match wparam.0 as u32 {
                WM_MOUSEMOVE => {
                    let (from, since) = RESTING.get();
                    let far = (event.pt.x - from.x).abs().max((event.pt.y - from.y).abs()) > TREMBLE;
                    if now().saturating_sub(since) > 400 {
                        RESTING.set((event.pt, now()));
                    } else if far {
                        MOUSE.touched(false, now());
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {}
                // The buttons on Kitesurf's own box.
                _ if is_ours(unsafe { WindowFromPoint(event.pt) }) => {}
                _ => MOUSE.touched(true, now()),
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOTH: Pause = Pause { mouse: true, moving: true, keyboard: true, quiet: Duration::from_millis(1000) };

    #[test]
    fn waits_until_both_are_quiet() {
        let (mouse, keyboard) = (Touches::new(), Touches::new());
        assert!(!BOTH.must_wait(&mouse, &keyboard, 50_000) && !BOTH.may_have_changed(&mouse, &keyboard));
        mouse.touched(false, 50_000);
        keyboard.touched(true, 50_400);
        assert!(BOTH.must_wait(&mouse, &keyboard, 51_300));
        assert!(!BOTH.must_wait(&mouse, &keyboard, 51_400));
        assert!(BOTH.may_have_changed(&mouse, &keyboard), "a key was pressed");
    }

    #[test]
    fn only_waits_for_what_it_should() {
        let (mouse, keyboard) = (Touches::new(), Touches::new());
        mouse.touched(true, 50_000);
        let only_keyboard = Pause { mouse: false, ..BOTH };
        assert!(!only_keyboard.must_wait(&mouse, &keyboard, 50_001) && !only_keyboard.may_have_changed(&mouse, &keyboard));
        keyboard.touched(false, 50_000);
        assert!(only_keyboard.must_wait(&mouse, &keyboard, 50_001));
        let never = Pause { mouse: false, keyboard: false, ..BOTH };
        assert!(!never.must_wait(&mouse, &keyboard, 50_001) && !never.may_have_changed(&mouse, &keyboard));
    }

    /// With a cursor of its own, only clicking and typing get in its way.
    #[test]
    fn moving_the_mouse_can_be_fine() {
        let (mouse, keyboard) = (Touches::new(), Touches::new());
        let relaxed = Pause { moving: false, ..BOTH };
        mouse.touched(false, 50_000);
        assert!(BOTH.must_wait(&mouse, &keyboard, 50_001) && !relaxed.must_wait(&mouse, &keyboard, 50_001));
        mouse.touched(true, 50_100);
        assert!(relaxed.must_wait(&mouse, &keyboard, 50_101) && relaxed.may_have_changed(&mouse, &keyboard));
    }

    /// Without any wait, the screen is still read again after a click.
    #[test]
    fn the_wait_can_have_any_length() {
        let (mouse, keyboard) = (Touches::new(), Touches::new());
        mouse.touched(true, 50_000);
        let (none, long) = (Pause { quiet: Duration::ZERO, ..BOTH }, Pause { quiet: Duration::from_secs(5), ..BOTH });
        assert!(!none.must_wait(&mouse, &keyboard, 50_000) && none.may_have_changed(&mouse, &keyboard));
        assert!(long.must_wait(&mouse, &keyboard, 54_999) && !long.must_wait(&mouse, &keyboard, 55_000));
    }
}
