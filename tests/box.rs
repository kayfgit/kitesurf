//! The real box on the real screen: is it round, does it stay where it's dragged, and does Claude still know the
//! last request after closing Kitesurf? It uses the mouse and keyboard for a few seconds, so it only runs when
//! asked for: `cargo test --test box -- --ignored`. It keeps what it saw in
//! `target/screen`.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::Duration;

use kitesurf::screen::Rect;
use kitesurf::win::hands::{move_to, type_text};
use kitesurf::win::picture::pixels;
use kitesurf::win::windows_list::whole_screen;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, mouse_event};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetForegroundWindow, GetWindowRect, IsWindowVisible};
use windows::core::w;

/// Kitesurf with settings of its own, closed at the end whatever happens.
struct Running(Child, PathBuf);

impl Running {
    fn start(folder: &Path) -> Self {
        // A stand-in for Claude Code goes there, if there is one.
        let path =
            std::env::join_paths([folder.into()].into_iter().chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())));
        let mut app = Command::new(env!("CARGO_BIN_EXE_kitesurf"));
        app.env("APPDATA", folder).env("PATH", path.unwrap()).env("KITESURF_TEST_ANSWERS", "set box_width 700;done It's wide");
        let app = app.spawn().expect("Kitesurf starts");
        Self(app, folder.join("Kitesurf").join("kitesurf.ini"))
    }

    fn window(&self) -> HWND {
        for _ in 0..200 {
            if let Ok(window) = unsafe { FindWindowW(None, w!("Kitesurf")) }
                && unsafe { IsWindowVisible(window) }.as_bool()
            {
                sleep(Duration::from_millis(1000)); // Until it's painted, and in its place.
                return window;
            }
            sleep(Duration::from_millis(50));
        }
        panic!("the box opens");
    }

    fn setting(&self, name: &str) -> String {
        let text = std::fs::read_to_string(&self.1).expect("the settings");
        let line = text.lines().find_map(|line| line.strip_prefix(name)?.trim().strip_prefix('='));
        line.expect("every setting is in there").trim().into()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

fn place(window: HWND) -> Rect {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window, &mut rect) }.expect("it's there");
    Rect::from(rect)
}

struct Seen(Rect, Vec<u8>);

impl Seen {
    fn now() -> Self {
        let all = whole_screen();
        Self(all, pixels(all, all.width(), all.height()).expect("the screen can be read"))
    }

    fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let at = (((y - self.0.top) * self.0.width() + x - self.0.left) * 4) as usize;
        [self.1[at], self.1[at + 1], self.1[at + 2]]
    }

    /// As a BMP, which needs nothing but its header.
    fn keep(&self, name: &str) {
        let (width, height) = (self.0.width(), self.0.height());
        let mut file = b"BM".to_vec();
        for number in [54 + self.1.len() as u32, 0, 54, 40, width as u32, -height as u32, 0x20_0001, 0, 0, 0, 0, 0, 0] {
            file.extend(number.to_le_bytes());
        }
        file.extend(&self.1);
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("screen");
        _ = std::fs::create_dir_all(&folder);
        _ = std::fs::write(folder.join(name), file);
    }
}

#[test]
#[ignore = "uses the screen and the mouse"]
fn is_round_and_stays_where_it_is_dragged() {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::temp_dir().join(format!("kitesurf-box-{}", std::process::id()));
    let ini = folder.join("Kitesurf");
    std::fs::create_dir_all(&ini).unwrap();
    std::fs::write(ini.join("kitesurf.ini"), "hotkey = ctrl+alt+shift+f11\n").unwrap();
    let before = Seen::now();

    let app = Running::start(&folder);
    let window = app.window();
    let first = place(window);
    let seen = Seen::now();
    seen.keep("box.bmp");
    assert_eq!(seen.at(first.left + 1, first.top + 1), before.at(first.left + 1, first.top + 1), "see-through corners");
    assert_eq!(seen.at(first.center().0, first.top + 6), [0, 0, 0], "a black box");

    // By its icon, in small steps, like a hand does it.
    let (x, y) = (first.left + 32, first.center().1);
    let (right, down) = (-90, -330);
    move_to(x, y).unwrap();
    sleep(Duration::from_millis(200));
    unsafe { mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0) };
    for step in 1..=30 {
        sleep(Duration::from_millis(15));
        move_to(x + right * step / 30, y + down * step / 30).unwrap();
    }
    sleep(Duration::from_millis(100));
    unsafe { mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0) };
    sleep(Duration::from_millis(600));
    let moved = place(window);
    Seen::now().keep("box-moved.bmp");
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    assert!(near(moved.left, first.left + right) && near(moved.top, first.top + down), "{first:?} to {moved:?}");
    assert_eq!((moved.width(), moved.height()), (first.width(), first.height()));
    assert_ne!(app.setting("box_place"), "bottom");

    drop(app);
    let app = Running::start(&folder);
    let again = place(app.window());
    assert!(near(again.left, moved.left) && near(again.top, moved.top), "it opens there: {moved:?}, {again:?}");
    drop(app);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
#[ignore = "uses the screen and the keyboard"]
fn knows_the_last_request_after_it_was_closed() {
    let folder = std::env::temp_dir().join(format!("kitesurf-again-{}", std::process::id()));
    let ours = folder.join("Kitesurf");
    std::fs::create_dir_all(&ours).unwrap();
    std::fs::write(ours.join("kitesurf.ini"), "hotkey = ctrl+alt+shift+f11\n").unwrap();
    let stand_in = Path::new(env!("CARGO_BIN_EXE_kitesurf")).with_file_name("examples").join("fake-claude.exe");
    std::fs::copy(stand_in, folder.join("claude.exe")).unwrap();

    let ask = |request: &str| {
        let app = Running::start(&folder);
        let window = app.window();
        assert_eq!(unsafe { GetForegroundWindow() }, window, "or this would be typed somewhere else");
        type_text(&format!("{request}\n"), || true).unwrap();
        let memory = || std::fs::read_to_string(ours.join("memory.json")).unwrap_or_default();
        let done = (0..100).any(|_| {
            sleep(Duration::from_millis(100));
            memory().contains(request)
        });
        assert!(done, "it's written down: {}", memory());
    };
    ask("make it wide");
    ask("and back");

    let logs = std::fs::read_dir(ours.join("logs")).unwrap().map(|entry| entry.unwrap().path());
    let log = |request: &str| {
        let folder = logs.filter(|path| path.to_string_lossy().ends_with(request)).last().expect("its log");
        std::fs::read_to_string(folder.join("log.txt")).unwrap()
    };
    let second = log("and back");
    assert!(second.contains("The user's request: and back"), "{second}");
    assert!(second.contains("\"make it wide\". What you did: Change Kitesurf's box_width from 560 to 700."), "{second}");
    std::fs::remove_dir_all(folder).unwrap();
}
