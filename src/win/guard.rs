//! Watches the real mouse and keyboard while Claude is working, so that the user always comes first:
//! Escape stops everything, and touching anything else pauses it. Runs only during a task.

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

static LAST_TOUCH: AtomicU64 = AtomicU64::new(0);
/// Clicks, keys and scrolling since `forget`. Moving the mouse changes nothing on the screen.
static PRESSES: AtomicU32 = AtomicU32::new(0);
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

fn touched(pressed: bool) {
    LAST_TOUCH.store(now(), SeqCst);
    if pressed {
        PRESSES.fetch_add(1, SeqCst);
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
        LAST_TOUCH.store(0, SeqCst);
        forget();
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
    now().saturating_sub(LAST_TOUCH.load(SeqCst)) < QUIET
}

/// What the user did until now is on the screen that's about to be read.
pub fn forget() {
    PRESSES.store(0, SeqCst);
}

/// Waits until the user has finished with the mouse and keyboard. True if they clicked or typed since
/// `forget`, so the screen may have changed. `paused` runs once, if there's a wait.
pub fn step_aside(paused: impl FnOnce()) -> bool {
    let busy = || in_use() && !STOP.load(SeqCst);
    if busy() {
        paused();
        while busy() {
            sleep(Duration::from_millis(40));
        }
    }
    PRESSES.load(SeqCst) != 0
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
    LAST_TOUCH.store(0, SeqCst);
    forget();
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
            touched(false);
            false
        }
        _ => {
            touched(true);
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
                        touched(false);
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {}
                // The buttons on Kitesurf's own box.
                _ if is_ours(unsafe { WindowFromPoint(event.pt) }) => {}
                _ => touched(true),
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
