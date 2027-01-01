//! The real box on the real screen: is it round, does it stay where it's dragged, does Claude still know the last
//! request after closing Kitesurf, is the menu of its icon black, and do its commands open their windows? It uses the mouse and keyboard for a few
//! seconds, so it only runs when asked for: `cargo test --test box -- --ignored`. It keeps what it saw in
//! `target/screen`.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::Duration;

use kitesurf::action::Chord;
use kitesurf::screen::Rect;
use kitesurf::win::hands::{chord, move_to, type_text};
use kitesurf::win::picture::pixels;
use kitesurf::win::windows_list::{self, whole_screen};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, mouse_event};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_APP,
    WM_CANCELMODE, WM_RBUTTONUP,
};
use windows::core::{PCWSTR, w};

/// Kitesurf with settings of its own, closed at the end whatever happens.
struct Running(Child, PathBuf);

impl Running {
    fn start(folder: &Path) -> Self {
        Self::answering(folder, "set box_width 700;done It's wide")
    }

    fn answering(folder: &Path, answers: &str) -> Self {
        // A stand-in for Claude Code goes there, if there is one.
        let path =
            std::env::join_paths([folder.into()].into_iter().chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())));
        let mut app = Command::new(env!("CARGO_BIN_EXE_kitesurf"));
        // Or it would open the box of the user's own Kitesurf.
        app.env("KITESURF_ALONGSIDE", "1");
        app.env("APPDATA", folder).env("PATH", path.unwrap()).env("KITESURF_TEST_ANSWERS", answers);
        let app = app.spawn().expect("Kitesurf starts");
        Self(app, folder.join("Kitesurf").join("kitesurf.ini"))
    }

    fn window(&self) -> HWND {
        for _ in 0..200 {
            if let Some(window) = self.visible(w!("Kitesurf")) {
                sleep(Duration::from_millis(1000)); // Until it's painted, and in its place.
                return window;
            }
            sleep(Duration::from_millis(50));
        }
        panic!("the box opens");
    }

    /// A window of this Kitesurf. The user's own may be open too, and nothing here may click or type there.
    fn visible(&self, title: PCWSTR) -> Option<HWND> {
        let is_there = |window: &HWND| unsafe { IsWindowVisible(*window) }.as_bool();
        windows_of(&self.0, PCWSTR::null(), title).into_iter().find(is_there)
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

/// Windows doesn't always give the keyboard to an app that another one starts. A click does.
fn type_into(window: HWND, text: &str) {
    let (x, y) = place(window).center();
    move_to(x, y).unwrap();
    unsafe { mouse_event(MOUSEEVENTF_LEFTDOWN | MOUSEEVENTF_LEFTUP, 0, 0, 0, 0) };
    sleep(Duration::from_millis(300));
    assert_eq!(unsafe { GetForegroundWindow() }, window, "or this would be typed somewhere else");
    type_text(text, || true).unwrap();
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

fn windows_of(app: &Child, class: PCWSTR, title: PCWSTR) -> Vec<HWND> {
    let (mut found, mut window) = (Vec::new(), None);
    while let Ok(next) = unsafe { FindWindowExW(None, window, class, title) } {
        let mut process = 0;
        unsafe { GetWindowThreadProcessId(next, Some(&mut process)) };
        if process == app.id() {
            found.push(next);
        }
        window = Some(next);
    }
    found
}

/// The window that Kitesurf's icon by the clock talks to.
fn shell(of: &Child) -> HWND {
    *windows_of(of, w!("KitesurfShell"), PCWSTR::null()).first().expect("it has an icon")
}

#[test]
#[ignore = "uses the screen and the mouse"]
fn the_menu_of_the_icon_is_black() {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::temp_dir().join(format!("kitesurf-menu-{}", std::process::id()));
    let ours = folder.join("Kitesurf");
    std::fs::create_dir_all(ours.join("logs")).unwrap();
    std::fs::write(ours.join("kitesurf.ini"), "hotkey = ctrl+alt+shift+f11\n").unwrap();
    let app = Running::start(&folder);
    app.window();
    let screen = whole_screen();
    let (x, y) = screen.center();
    move_to(x, y).unwrap();
    // A right click on the icon: WM_APP + 1 is what the icon sends.
    let icon = shell(&app.0);
    unsafe { PostMessageW(Some(icon), WM_APP + 1, WPARAM(0), LPARAM(WM_RBUTTONUP as isize)) }.unwrap();
    let open = (0..60).find_map(|_| {
        sleep(Duration::from_millis(50));
        windows_of(&app.0, w!("#32768"), PCWSTR::null()).into_iter().find(|menu| unsafe { IsWindowVisible(*menu) }.as_bool())
    });
    let menu = open.expect("the menu is open");
    sleep(Duration::from_millis(400)); // Until it has faded in.
    let area = place(menu);
    // Onto the first line, to see that too.
    move_to(area.left + 40, area.top + 20).unwrap();
    sleep(Duration::from_millis(300));
    let seen = Seen::now();
    seen.keep("menu.bmp");
    unsafe { PostMessageW(Some(icon), WM_CANCELMODE, WPARAM(0), LPARAM(0)) }.unwrap();
    let edges = (area.top + 12..area.bottom - 12).flat_map(|y| [(area.left, y), (area.left + 1, y), (area.right - 1, y)]);
    let light = |(x, y): &(i32, i32)| seen.at(*x, *y).iter().any(|part| *part > 0x50);
    assert_eq!(edges.clone().find(light), None, "no light line around it, {area:?}");
    // Without the round corners, where the desktop shows.
    let inside = (area.top + 8..area.bottom - 8).flat_map(|y| (area.left + 1..area.right - 1).map(move |x| (x, y)));
    let all = inside.map(|(x, y)| seen.at(x, y)).collect::<Vec<_>>();
    let share = |is_it: fn(&[u8; 3]) -> bool| all.iter().filter(|pixel| is_it(pixel)).count() * 100 / all.len();
    assert!(share(|pixel| *pixel == [0, 0, 0]) > 60, "black, {area:?}");
    assert!(share(|pixel| pixel.iter().all(|part| *part < 0x50)) > 90, "with nothing light around it, {area:?}");
    assert!(all.iter().any(|pixel| pixel.iter().all(|part| *part > 0xe0)), "and white text");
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
        type_into(window, &format!("{request}\n"));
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
    // The stand-in closes a moment after Kitesurf, and Windows keeps a program's file until then.
    let gone = (0..100).any(|_| {
        sleep(Duration::from_millis(50));
        std::fs::remove_dir_all(&folder).is_ok()
    });
    assert!(gone, "the stand-in closes with Kitesurf");
}

/// The notes open in the user's editor. What Claude notes about that app is written down, and there the next time.
#[test]
#[ignore = "uses the screen and the keyboard"]
fn notes_open_and_are_remembered() {
    let folder = std::env::temp_dir().join(format!("kitesurf-notes-box-{}", std::process::id()));
    let ours = folder.join("Kitesurf");
    std::fs::create_dir_all(&ours).unwrap();
    std::fs::write(ours.join("kitesurf.ini"), "hotkey = ctrl+alt+shift+f11\n").unwrap();
    let stand_in = Path::new(env!("CARGO_BIN_EXE_kitesurf")).with_file_name("examples").join("fake-claude.exe");
    std::fs::copy(stand_in, folder.join("claude.exe")).unwrap();
    let within_seconds = |is_so: &dyn Fn() -> bool| {
        (0..150).any(|_| {
            sleep(Duration::from_millis(100));
            is_so()
        })
    };
    let notes = || std::fs::read_to_string(ours.join("notes.txt")).unwrap_or_default();
    let shows_notes = |window: &HWND| windows_list::title(*window).contains("notes.txt");
    assert!(!windows_list::open().iter().any(shows_notes), "close your own notes first");

    let app = Running::start(&folder);
    type_into(app.window(), "/notes\n");
    assert!(within_seconds(&|| windows_list::front().as_ref().is_some_and(shows_notes)), "an editor opens with them");
    assert!(notes().starts_with("# What Kitesurf found out"), "{}", notes());
    let editor = windows_list::front().unwrap();
    let program = windows_list::program(editor);
    drop(app);

    let app = Running::answering(&folder, "note Ctrl+W closes a tab;done Noted");
    type_into(app.window(), "remember how to close a tab\n");
    let is_noted = within_seconds(&|| notes().contains(&format!("## {program}\n- Ctrl+W closes a tab\n")));
    drop(app);
    let app = Running::answering(&folder, "done ok");
    type_into(app.window(), "what now\n");
    let was_told = within_seconds(&|| {
        let logs = std::fs::read_dir(ours.join("logs")).into_iter().flatten().flatten().map(|entry| entry.path());
        let log = logs.filter(|path| path.to_string_lossy().ends_with("what now")).last();
        let log = log.and_then(|folder| std::fs::read_to_string(folder.join("log.txt")).ok()).unwrap_or_default();
        log.contains(&format!("Your notes about {program} from earlier")) && log.contains("N1 \"Ctrl+W closes a tab\"")
    });
    drop(app);

    // Only this tab. Notepad also brings back the ones the user had open.
    if windows_list::bring_to_front(editor) && windows_list::front().as_ref().is_some_and(shows_notes) {
        chord(Chord::parse("ctrl+w").unwrap()).unwrap();
        sleep(Duration::from_millis(700));
    }
    assert!(is_noted, "about {program}: {}", notes());
    assert!(was_told, "the next Claude gets it");
    _ = within_seconds(&|| std::fs::remove_dir_all(&folder).is_ok());
}

/// The shortcut closes the box and opens it again, and it's as tall as before, because its message is still there.
#[test]
#[ignore = "uses the screen and the keyboard"]
fn keeps_its_last_message() {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::temp_dir().join(format!("kitesurf-keeps-{}", std::process::id()));
    let ours = folder.join("Kitesurf");
    std::fs::create_dir_all(&ours).unwrap();
    let stand_in = Path::new(env!("CARGO_BIN_EXE_kitesurf")).with_file_name("examples").join("fake-claude.exe");
    std::fs::copy(stand_in, folder.join("claude.exe")).unwrap();
    for (keeps, comes_back) in [(600, true), (0, false)] {
        let settings = format!("hotkey = ctrl+alt+shift+f11\nbox_seconds = 0\nbox_keeps = {keeps}\n");
        std::fs::write(ours.join("kitesurf.ini"), settings).unwrap();
        let app = Running::start(&folder);
        let window = app.window();
        let empty = place(window).height();
        type_into(window, "make it wide\n");
        sleep(Duration::from_millis(2500));
        let said = place(window).height();
        Seen::now().keep("said.bmp");
        assert!(said > empty, "it says something: {empty} {said}");
        // A click, because the shortcut only closes a box that has the keyboard.
        type_into(window, "");
        let shortcut = Chord::parse("ctrl+alt+shift+f11").unwrap();
        chord(shortcut).unwrap();
        let closed = (0..40).any(|_| {
            sleep(Duration::from_millis(50));
            app.visible(w!("Kitesurf")).is_none()
        });
        assert!(closed, "the shortcut closes it");
        chord(shortcut).unwrap();
        let again = place(app.window()).height();
        Seen::now().keep("said-again.bmp");
        assert_eq!(again, if comes_back { said } else { empty }, "{keeps}");
    }
    let gone = (0..100).any(|_| {
        sleep(Duration::from_millis(50));
        std::fs::remove_dir_all(&folder).is_ok()
    });
    assert!(gone, "the stand-in closes with Kitesurf");
}

#[test]
#[ignore = "uses the screen and the keyboard"]
fn commands_open_their_windows() {
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::temp_dir().join(format!("kitesurf-commands-{}", std::process::id()));
    let ours = folder.join("Kitesurf");
    std::fs::create_dir_all(&ours).unwrap();
    std::fs::write(ours.join("kitesurf.ini"), "hotkey = ctrl+alt+shift+f11\n").unwrap();
    for hour in 10..15 {
        let _log = kitesurf::log::begin(&ours.join("logs"), &format!("2026-12-30 {hour}.00.00"), "play", false);
        kitesurf::note!("request", "play the game, try number {hour}");
        kitesurf::note!("Claude", "say I'll take the shot.");
        kitesurf::note!("did", "Drag on the window: worked");
        kitesurf::note!("end", "Done(\"The aim turned, but it didn't shoot.\")");
    }
    let within_seconds = |is_so: &dyn Fn() -> bool| {
        (0..100).any(|_| {
            sleep(Duration::from_millis(50));
            is_so()
        })
    };
    for (typed, title, name) in
        [("/history", w!("Kitesurf history"), "history"), ("/settings", w!("Kitesurf settings"), "settings")]
    {
        let app = Running::start(&folder);
        let window = app.window();
        type_into(window, "/");
        sleep(Duration::from_millis(400));
        Seen::now().keep("commands.bmp");
        type_text(&typed[1..], || true).unwrap();
        sleep(Duration::from_millis(100));
        type_text("\n", || true).unwrap();
        assert!(within_seconds(&|| app.visible(title).is_some()), "{typed} opens its window");
        let opened = app.visible(title).unwrap();
        assert!(within_seconds(&|| app.visible(w!("Kitesurf")).is_none()), "and closes the box");
        sleep(Duration::from_millis(800)); // Until it's painted.
        let area = place(opened);
        let seen = Seen::now();
        seen.keep(&format!("{name}.bmp"));
        let inside = (area.top + 40..area.bottom - 12).flat_map(|y| (area.left + 12..area.right - 12).map(move |x| (x, y)));
        let all = inside.map(|(x, y)| seen.at(x, y)).collect::<Vec<_>>();
        assert!(all.iter().filter(|pixel| **pixel == [0, 0, 0]).count() * 100 / all.len() > 60, "black, {area:?}");
        assert!(all.iter().filter(|pixel| pixel.iter().all(|part| *part > 0xe0)).count() > 300, "with white text");
        assert_eq!(unsafe { GetForegroundWindow() }, opened, "it has the keyboard");
        chord(Chord::parse("escape").unwrap()).unwrap();
        assert!(within_seconds(&|| app.visible(title).is_none()), "Escape closes it");
    }
    std::fs::remove_dir_all(folder).unwrap();
}
