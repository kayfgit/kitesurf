//! Keeps looking at the window Claude works in, also while Claude is thinking or something is held down.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{JoinHandle, park_timeout};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;

use super::picture::{self, Source};
use super::windows_list::{bounds, front, is_covered, process};
use crate::film::{Film, Missed, Shot, TALLEST, WIDEST};
use crate::watch::Look;

/// Five times a second is enough to see where something goes, and takes about a hundredth of the processor.
const PAUSE: Duration = Duration::from_millis(200);

/// What the thread and the desk share. Windows are kept as numbers, because their handles stay on one thread.
#[derive(Default)]
struct Shared {
    film: Mutex<Film>,
    window: Mutex<Option<isize>>,
    ended: AtomicBool,
}

pub struct Eyes {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Kitesurf's own box, which says something new all the time.
    ours: Option<HWND>,
    /// How many small pictures Claude gets of what it missed.
    most: usize,
}

fn open<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Eyes {
    pub fn new(most: u32, ours: Option<HWND>) -> Self {
        let shared = Arc::new(Shared::default());
        let thread = (most > 0).then(|| {
            let (shared, ours) = (shared.clone(), ours.map(|ours| ours.0 as isize));
            std::thread::spawn(move || {
                let handle = |number: isize| HWND(number as _);
                while !shared.ended.load(SeqCst) {
                    park_timeout(PAUSE);
                    let window = open(&shared.window).map(handle);
                    // Whoever waits for something looks too, and more often.
                    let is_fresh = open(&shared.film).looked().is_some_and(|looked| looked.elapsed() < PAUSE.mul_f32(0.8));
                    if let Some(window) = window.filter(|window| !is_fresh && is_alone(*window)) {
                        look(&shared, window, ours.map(handle), &Source::Screen(None), true);
                    }
                }
            })
        });
        Self { shared, thread, ours, most: most as usize }
    }

    /// Which window to keep an eye on by itself, if any.
    pub fn follow(&self, window: Option<HWND>) {
        *open(&self.shared.window) = window.map(|window| window.0 as isize);
    }

    /// To see whether anything changes. It only becomes part of the film if it may.
    pub fn look(&self, window: Option<HWND>, source: &Source, may_remember: bool) -> Look {
        let Some(window) = window else { return Look::default() };
        let mut seen = look(&self.shared, window, self.ours, source, may_remember && self.most > 0);
        // Two windows can look alike.
        seen.small.extend((window.0 as usize).to_le_bytes().iter().flat_map(|byte| [byte & 0xF0, byte << 4]));
        seen
    }

    pub fn still_for(&self) -> Option<Duration> {
        open(&self.shared.film).still_for(Instant::now())
    }

    pub fn missed(&self) -> Option<Missed> {
        let sheet = open(&self.shared.film).take(self.most, Instant::now())?;
        Some(Missed { picture: picture::encode(&sheet.shot)?, ago: sheet.ago })
    }
}

impl Drop for Eyes {
    fn drop(&mut self) {
        self.shared.ended.store(true, SeqCst);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            _ = thread.join();
        }
    }
}

/// Whether the screen shows nothing of another app in its place. That would be none of Claude's business, and could be
/// something private.
fn is_alone(window: HWND) -> bool {
    front().is_some_and(|front| process(front) == process(window)) || !is_covered(window)
}

fn look(shared: &Shared, window: HWND, ours: Option<HWND>, source: &Source, remember: bool) -> Look {
    let area = bounds(window);
    let remember = remember && (!matches!(source, Source::Screen(_)) || is_alone(window));
    let (width, height) = picture::fit(area.width(), area.height(), WIDEST, TALLEST);
    let from_screen = matches!(source, Source::Screen(_));
    let pixels = match source {
        _ if area.is_empty() => None,
        Source::Screen(_) => picture::pixels(area, width, height),
        Source::Windows(windows) => picture::printed(windows, area, width, height),
    };
    // It may have come up just now.
    let remember = remember && (!from_screen || is_alone(window));
    let Some(mut pixels) = pixels else { return Look::default() };
    let covered = ours.filter(|_| from_screen).map(|ours| bounds(ours).overlap(area)).unwrap_or_default();
    if !covered.is_empty() {
        let part = |at: i32, size: i32, whole: i32| (at * size).div_euclid(whole);
        let left = part(covered.left - area.left, width, area.width()).max(0);
        let right = (part(covered.right - area.left, width, area.width()) + 1).min(width);
        let bottom = (part(covered.bottom - area.top, height, area.height()) + 1).min(height);
        for y in part(covered.top - area.top, height, area.height()).max(0)..bottom {
            pixels[((y * width + left) * 4) as usize..((y * width + right) * 4) as usize].fill(0);
        }
    }
    let shot = Shot { width, height, pixels };
    let look = shot.look();
    if remember {
        open(&shared.film).add(area, shot, look.clone(), Instant::now());
    }
    look
}
