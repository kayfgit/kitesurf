//! Working next to the user on a real screen: while their window stays in front and covers everything, Kitesurf
//! presses, types and looks in the one behind it. It opens windows for a few seconds, so it only runs when asked
//! for: `cargo test --test own -- --ignored --test-threads=1`.
#![cfg(windows)]

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use kitesurf::action::{Action, Chord, Press, Room, Spot, parse_line};
use kitesurf::apps::SETTINGS;
use kitesurf::brain::{ClaudeCode, Launch};
use kitesurf::held::Held;
use kitesurf::runner::{Check, Desk, Needs, Outcome, Person, Runner};
use kitesurf::screen::Rect;
use kitesurf::settings::Settings;
use kitesurf::win::picture::pixels;
use kitesurf::win::{Com, apps, desk::WinDesk, guard, hands, monitors, overlay, windows_list};

/// Set as an argument, this test's own exe shows this window, because Kitesurf never touches its own.
const SHOW: &str = "KITESURF_TEST_WINDOW";
/// Starts like the class of a window that listens to messages.
const CLASS: PCWSTR = w!("WindowsForms10.Kitesurf");
const PLUS: usize = 1;

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_COMMAND if (wparam.0 & 0xFFFF) == PLUS => _ = SetWindowTextW(window, w!("Pressed plus")),
            WM_LBUTTONDOWN => _ = SetWindowTextW(window, w!("Pressed the empty part")),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

/// Like a game: it paints everything itself, asks Windows where the mouse really is, and takes long to answer.
unsafe extern "system" fn on_game_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_TIMER => {
                let mut at = POINT::default();
                _ = GetCursorPos(&mut at);
                if GetAsyncKeyState(VK_LBUTTON.0.into()) < 0 && WindowFromPoint(at) == window {
                    _ = SetWindowTextW(window, w!("Game: hit"));
                }
                if GetAsyncKeyState(b'J'.into()) < 0 && GetForegroundWindow() == window {
                    _ = SetWindowTextW(window, w!("Game: jumped"));
                }
            }
            WM_GETOBJECT => {
                sleep(Duration::from_millis(15));
                return DefWindowProcW(window, message, wparam, lparam);
            }
            WM_LBUTTONDOWN => {}
            // It never comes back from this.
            WM_RBUTTONDOWN => sleep(Duration::from_secs(60)),
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

fn show_game() {
    const GAME: PCWSTR = w!("WindowsForms10.Window.Game");
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_game_message), lpszClassName: GAME, ..Default::default() });
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let window = CreateWindowExW(WS_EX_TOPMOST, GAME, w!("Game"), style, 100, 100, 600, 400, None, None, None, None).unwrap();
        // About thirty times a second.
        SetTimer(Some(window), 1, 33, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

/// The class of its window is one that listens to messages, but it doesn't.
#[test]
#[ignore = "uses the screen"]
fn plays_a_game_that_only_knows_the_real_mouse() {
    if std::env::var(SHOW).is_ok() {
        return show_game();
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let (_game, window) = Window::open("Game", "plays_a_game_that_only_knows_the_real_mouse");
    windows_list::bring_to_front(window);
    let mut desk = WinDesk::new(&Settings { own_mouse: true, ..Settings::default() }, None).unwrap();
    let seen = desk.observe(true).unwrap();
    assert!(seen.title.starts_with("Game"), "{}", seen.title);
    let began = Instant::now();
    let again = desk.observe(true).unwrap();
    let took = began.elapsed();
    assert_eq!(again.controls.len(), seen.controls.len());
    let press = parse_line("click 300,200 \"target\"").unwrap().unwrap().action;
    let needs = desk.needs(&press, &again);
    desk.target(&press, &again);
    desk.perform(&press, &again).unwrap();
    sleep(Duration::from_millis(200));
    println!("looking again took {took:?}, and it needed {needs:?}");
    assert_eq!(windows_list::title(window), "Game: hit");
    let jump = parse_line("key j").unwrap().unwrap().action;
    desk.needs(&jump, &again);
    desk.target(&jump, &again);
    desk.perform(&jump, &again).unwrap();
    sleep(Duration::from_millis(200));
    assert_eq!(windows_list::title(window), "Game: jumped");
    assert_ne!(needs, Needs::Nothing, "the user has to let go of the mouse for it");
    assert!(took < Duration::from_millis(350), "it doesn't ask that slow window again at once: {took:?}");
}

/// Like an app that stopped responding: nothing may wait for it, and Claude hears what's wrong.
#[test]
#[ignore = "uses the screen"]
fn a_frozen_app_freezes_nothing_else() {
    if let Ok(title) = std::env::var(SHOW) {
        return if title == "Game" { show_game() } else { show_window(&title) };
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let (_theirs, theirs) = Window::open("Theirs", "a_frozen_app_freezes_nothing_else");
    let (_game, window) = Window::open("Game", "a_frozen_app_freezes_nothing_else");
    windows_list::bring_to_front(window);
    let mut desk = WinDesk::new(&Settings { own_mouse: true, ..Settings::default() }, None).unwrap();
    let seen = desk.observe(true).unwrap();
    assert!(!seen.frozen && seen.title.starts_with("Game"), "{}", seen.title);
    unsafe { PostMessageW(Some(window), WM_RBUTTONDOWN, WPARAM(0), LPARAM(0)) }.unwrap();
    sleep(Duration::from_millis(300));

    let timed = |what: &str, began: Instant| {
        println!("{what}: {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_secs(5), "{what} waited for it");
    };
    let began = Instant::now();
    let seen = desk.observe(true).unwrap();
    timed("looking", began);
    assert!(seen.frozen && seen.picture.is_some() && seen.describe().contains("isn't responding"), "{}", seen.describe());
    for line in ["click 300,200 \"target\"", "type hello", "place front left", "place front away"] {
        let (action, began) = (parse_line(line).unwrap().unwrap().action, Instant::now());
        desk.needs(&action, &seen);
        desk.target(&action, &seen);
        println!("{:?}", desk.perform(&action, &seen));
        timed(line, began);
    }
    let began = Instant::now();
    windows_list::bring_to_front(theirs);
    windows_list::bring_to_front(window);
    timed("switching", began);
    let began = Instant::now();
    desk.observe(true).unwrap();
    drop(desk);
    timed("the end", began);
}

fn show_window(title: &str) {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: CLASS, ..Default::default() });
        // The user's window covers the other one.
        let (at, width, height) = if title == "Theirs" { (40, 900, 700) } else { (100, 460, 290) };
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let window =
            CreateWindowExW(WS_EX_TOPMOST, CLASS, &HSTRING::from(title), style, at, at, width, height, None, None, None, None)
                .unwrap();
        let child = |class: PCWSTR, name: PCWSTR, y: i32, id: usize| {
            let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP;
            let menu = Some(HMENU(id as *mut _));
            _ = CreateWindowExW(WS_EX_CLIENTEDGE, class, name, style, 20, y, 300, 40, Some(window), menu, None, None);
        };
        child(w!("EDIT"), w!(""), 20, 9);
        if title != "Theirs" {
            child(w!("BUTTON"), w!("Plus one"), 70, PLUS);
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

struct Window(Child);

impl Window {
    fn open(title: &str, test: &str) -> (Self, HWND) {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--ignored", "--exact", test, "--nocapture"]).env(SHOW, title).stdout(Stdio::null());
        (Self(command.spawn().unwrap()), find(title))
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

/// Closes a window of an app that isn't ours to stop.
struct Closes(HWND);

impl Drop for Closes {
    fn drop(&mut self) {
        unsafe { _ = PostMessageW(Some(self.0), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    }
}

fn find(title: &str) -> HWND {
    let window = (0..150).find_map(|_| {
        sleep(Duration::from_millis(100));
        windows_list::open().into_iter().find(|window| windows_list::title(*window).starts_with(title))
    });
    window.unwrap_or_else(|| panic!("{title} opens"))
}

/// Never touches the PC, and remembers when that would have been needed.
#[derive(Default)]
struct Busy(Vec<Needs>);

impl Person for Busy {
    fn show(&mut self, _: &str, _: &str) {}
    fn confirm(&mut self, _: &Check) -> bool {
        true
    }
    fn step_aside(&mut self, needs: Needs) -> bool {
        self.0.push(needs);
        false
    }
}

/// What the stand-in for Claude answers is done in `window` while `theirs` is in front.
fn work(answers: &str, window: HWND, theirs: HWND) -> (Vec<Needs>, WinDesk) {
    assert!(windows_list::bring_to_front(window), "Claude's window is in front first");
    let mut desk = WinDesk::new(&Settings { own_mouse: true, mouse_trail_recorded: true, ..Settings::default() }, None).unwrap();
    desk.observe(false).unwrap();
    assert!(windows_list::bring_to_front(theirs), "and then the user goes elsewhere");
    unsafe { std::env::set_var("KITESURF_TEST_ANSWERS", answers) };
    let program = PathBuf::from(env!("CARGO_BIN_EXE_kitesurf")).with_file_name("examples").join("fake-claude.exe");
    let mut brain = ClaudeCode::start(&Launch { program: program.into(), model: "m".into(), system: "s".into() }).unwrap();
    let (mut person, before) = (Busy::default(), hands::cursor());
    let outcome =
        Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &guard::STOP, ask_before: &[] }.run("test");
    assert_eq!(outcome, Outcome::Done("ok".into()));
    sleep(Duration::from_millis(300));
    assert_eq!(hands::cursor(), before, "the user's mouse wasn't touched");
    assert_eq!(windows_list::front(), Some(theirs), "and neither was their window");
    (person.0, desk)
}

/// As a BMP, which needs nothing but its header, to look at it.
fn keep(pixels: &[u8], width: u32, height: i32) {
    let mut file = b"BM".to_vec();
    for number in [54 + pixels.len() as u32, 0, 54, 40, width, -height as u32, 0x20_0001, 0, 0, 0, 0, 0, 0] {
        file.extend(number.to_le_bytes());
    }
    file.extend(pixels);
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("screen");
    _ = std::fs::create_dir_all(&folder);
    _ = std::fs::write(folder.join("own-cursor.bmp"), file);
}

#[test]
#[ignore = "uses the screen"]
fn works_behind_the_users_window() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let (_claudes, window) = Window::open("Claudes", "works_behind_the_users_window");
    let (_theirs, theirs) = Window::open("Theirs", "works_behind_the_users_window");
    let (needs, mut desk) = work(r#"click 1;type "olá, 100% ok";click 2 "Plus one"|look|done ok"#, window, theirs);
    assert_eq!(needs, [Needs::Nothing; 3]);
    let seen = desk.observe(true).unwrap();
    assert_eq!(seen.title, "Pressed plus");
    // Its cursor stands on the button, black with a white edge, over the user's window.
    let (x, y) = seen.control(2).unwrap().rect.center();
    let around = Rect { left: x - 60, top: y - 40, right: x + 60, bottom: y + 40 };
    let on_screen = pixels(around, 120, 80).unwrap();
    let at = |dx: i32, dy: i32| on_screen[(((40 + dy) * 120 + 60 + dx) * 4) as usize];
    keep(&on_screen, 120, 80);
    assert!(at(3, 12) < 40, "black inside: {}", at(3, 12));
    assert!((-2..4).any(|dx| at(dx, 12) > 200), "and white around it");
    assert_eq!(seen.control(1).unwrap().value, "olá, 100% ok", "{}", seen.describe());
    let picture = seen.picture.as_ref().expect("a picture of the covered window");
    assert!(picture.width < 500, "of that window, and not of theirs: {}", picture.width);
    let field = &seen.control(1).unwrap().rect;
    let (x, y) = (field.left - picture.area.left + 200, field.top - picture.area.top + 20);
    assert!(picture.light[(y * picture.width + x) as usize] > 200, "with its white field in it");
    // Once it's done, the cursor stays until the user puts Kitesurf away, and then comes back to the same place.
    drop(desk);
    let (x, y) = seen.control(2).unwrap().rect.center();
    let is_there = |wanted: bool| {
        let shade = || pixels(Rect { left: x + 3, top: y + 12, right: x + 4, bottom: y + 13 }, 1, 1).unwrap()[0];
        (0..40).any(|_| {
            sleep(Duration::from_millis(50));
            (shade() < 40) == wanted
        })
    };
    sleep(Duration::from_millis(500));
    assert!(is_there(true), "it stays");
    overlay::put_cursor_away();
    assert!(is_there(false), "it's put away");
    overlay::bring_cursor_back();
    assert!(is_there(true), "it's back");
    drop(WinDesk::new(&Settings { own_mouse: true, cursor_stays: false, ..Settings::default() }, None));
    assert!(is_there(false), "not if the user doesn't want that");
    overlay::bring_cursor_back();
    sleep(Duration::from_millis(200));
    assert!(is_there(false));
    // An empty part is only known by its place.
    let answer = format!("look|click {},{} \"nothing\"|done ok", 400, 200);
    let (needs, _) = work(&answer, window, theirs);
    assert_eq!((needs, windows_list::title(window).as_str()), (vec![Needs::Nothing], "Pressed the empty part"));
}

/// The whole of Kitesurf, with a stand-in for Claude: its cursor stays when it's done, and the shortcut takes it away
/// with the box and brings it back.
#[test]
#[ignore = "uses the screen and the keyboard"]
fn the_shortcut_puts_the_cursor_away_and_back() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let folder = std::env::temp_dir().join(format!("kitesurf-stays-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("Kitesurf")).unwrap();
    let settings = "hotkey = ctrl+alt+shift+f11\nown_mouse = on\nmouse_trail_recorded = on\nbox_seconds = 0\npause_time = 0\n";
    std::fs::write(folder.join("Kitesurf").join("kitesurf.ini"), settings).unwrap();
    let stand_in = PathBuf::from(env!("CARGO_BIN_EXE_kitesurf")).with_file_name("examples").join("fake-claude.exe");
    std::fs::copy(stand_in, folder.join("claude.exe")).unwrap();

    let (_claudes, window) = Window::open("Claudes", "the_shortcut_puts_the_cursor_away_and_back");
    assert!(windows_list::bring_to_front(window));
    sleep(Duration::from_millis(500));
    // Around the button, whose own words are dark too.
    let area = windows_list::bounds(window);
    let dark = || {
        let part = Rect { left: area.left + 130, top: area.top + 90, right: area.left + 230, bottom: area.top + 160 };
        let is_dark = |[blue, green, red, _]: &&[u8; 4]| *blue.max(green).max(red) < 25;
        pixels(part, 100, 70).unwrap().as_chunks::<4>().0.iter().filter(is_dark).count()
    };
    let without = dark();
    let is_there = || dark() > without + 40;
    let path =
        std::env::join_paths([folder.clone()].into_iter().chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())));
    let mut app = Command::new(env!("CARGO_BIN_EXE_kitesurf"));
    // The lower half of the screen, where the box is.
    let Rect { right, bottom, .. } = monitors::all()[0].area;
    let answers = format!("click 2 \"Plus one\"|draw card rect 0,{} {right},{bottom} red fill red;done ok", bottom / 2);
    // Next to the user's own Kitesurf, and only ever its own windows.
    app.env("KITESURF_ALONGSIDE", "1").env("APPDATA", &folder).env("PATH", path.unwrap());
    let app = Window(app.env("KITESURF_TEST_ANSWERS", answers).spawn().unwrap());
    let find_box = || {
        let (mut last, mut process) = (None, 0);
        while let Ok(next) = unsafe { FindWindowExW(None, last, PCWSTR::null(), w!("Kitesurf")) } {
            unsafe { GetWindowThreadProcessId(next, Some(&mut process)) };
            if process == app.0.id() && unsafe { IsWindowVisible(next) }.as_bool() {
                return Some(next);
            }
            last = Some(next);
        }
        None
    };
    let becomes = |what: &str, is_so: &dyn Fn() -> bool| {
        let waited = (0..100).any(|_| {
            sleep(Duration::from_millis(50));
            is_so()
        });
        assert!(waited, "{what}");
    };
    becomes("the box opens", &|| find_box().is_some());
    sleep(Duration::from_millis(1000)); // Until it's painted, and in its place.
    let ours = find_box().unwrap();
    let (x, y) = windows_list::bounds(ours).center();
    hands::press(Press::Click, x, y).unwrap();
    sleep(Duration::from_millis(300));
    assert_eq!(unsafe { GetForegroundWindow() }, ours, "or this would be typed somewhere else");
    hands::type_text("press it\n", || true).unwrap();
    becomes("it presses the button", &|| windows_list::title(window) == "Pressed plus");

    let shortcut = || hands::chord(Chord::parse("ctrl+alt+shift+f11").unwrap()).unwrap();
    sleep(Duration::from_millis(1500));
    assert!(is_there(), "its cursor stays once it's done");
    let on_top = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
    assert_eq!(on_top, find_box().unwrap(), "its buttons can be clicked, also when a drawing is there");
    // The box doesn't have the keyboard after a request, so the first time only gives it back.
    for _ in 0..2 {
        if find_box().is_some() {
            shortcut();
            sleep(Duration::from_millis(700));
        }
    }
    becomes("the box closes", &|| find_box().is_none());
    becomes("and takes the cursor with it", &|| !is_there());
    shortcut();
    becomes("the box opens again", &|| find_box().is_some());
    becomes("and the cursor is back", &is_there);
    drop(app);
    let gone = (0..100).any(|_| {
        sleep(Duration::from_millis(50));
        std::fs::remove_dir_all(&folder).is_ok()
    });
    assert!(gone, "the stand-in closes with Kitesurf");
}

/// One for each of them, as nearly everyone with two monitors would do it. Without a second one, there's nothing to
/// test: CI has none.
#[test]
#[ignore = "uses the screen"]
fn works_on_another_monitor() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let all = monitors::all();
    let [main, second, ..] = all.as_slice() else { return eprintln!("there's only one monitor here") };
    println!("{all:?}");
    let (_claudes, window) = Window::open("Claudes", "works_on_another_monitor");
    let (_theirs, theirs) = Window::open("Theirs", "works_on_another_monitor");

    assert_eq!(monitors::of(window), *main);
    let answers = r#"place W2 M2|click 1;type "there";click 2 "Plus one"|look|done ok"#;
    let (needs, mut desk) = work(answers, window, theirs);
    assert_eq!(needs, [Needs::Nothing; 4]);
    let seen = desk.observe(true).unwrap();
    assert_eq!((seen.title.as_str(), monitors::of(window)), ("Pressed plus", second.clone()));
    assert_eq!((seen.monitors.front, seen.monitors.all.len()), (1, all.len()));
    assert!(seen.describe().contains("on M2"), "{}", seen.describe());
    let area = seen.picture.as_ref().unwrap().area;
    assert_eq!(area.overlap(second.area), area, "all of it is on that monitor");
    let (x, y) = seen.control(2).unwrap().rect.center();
    let around = Rect { left: x - 60, top: y - 40, right: x + 60, bottom: y + 40 };
    let on_screen = pixels(around, 120, 80).unwrap();
    let (dx, dy) = (3 * second.percent / 100, 12 * second.percent / 100);
    let shade = on_screen[(((40 + dy) * 120 + 60 + dx) * 4) as usize];
    assert!(shade < 40, "its cursor is there too: {shade}");

    // Borrowed for a moment, and then the user has theirs back.
    let keys = Action::Key(Chord::parse("ctrl+a").unwrap());
    assert_eq!(desk.needs(&keys, &seen), Needs::Moment);
    desk.target(&keys, &seen);
    desk.perform(&keys, &seen).unwrap();
    assert_eq!(windows_list::front(), Some(window));
    desk.observe(false).unwrap();
    assert_eq!(windows_list::front(), Some(theirs));
    drop(desk);

    // One that fills its monitor fills the other one too.
    unsafe { _ = ShowWindow(window, SW_MAXIMIZE) };
    sleep(Duration::from_millis(400));
    monitors::put(window, main).unwrap();
    sleep(Duration::from_millis(400));
    assert_eq!((windows_list::bounds(window).width(), monitors::of(window)), (main.room.width(), main.clone()));
}

/// Two windows next to each other, everything on the screen in one picture, and a part of it back on the screen.
#[test]
#[ignore = "uses the screen"]
fn arranges_windows_and_shows_what_it_saw() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let (_claudes, window) = Window::open("Claudes", "arranges_windows_and_shows_what_it_saw");
    let (_theirs, theirs) = Window::open("Theirs", "arranges_windows_and_shows_what_it_saw");
    let room = monitors::of(window).room;
    let mut desk = WinDesk::new(&Settings { own_mouse: true, ..Settings::default() }, None).unwrap();
    let give = |desk: &mut WinDesk, line: &str| {
        let seen = desk.observe(true).unwrap();
        let line = ["Claudes", "Theirs"].iter().fold(line.to_owned(), |line, title| {
            let number = seen.windows.iter().position(|window| window == title).map_or(0, |index| index + 1);
            line.replace(title, &format!("W{number}"))
        });
        let action = parse_line(&line).unwrap().unwrap().action;
        desk.needs(&action, &seen);
        desk.target(&action, &seen);
        desk.perform(&action, &seen).unwrap_or_else(|problem| panic!("{line}: {problem}"));
    };
    give(&mut desk, "place Claudes left");
    give(&mut desk, "place Theirs right 30");
    let (one, other) = (windows_list::bounds(window), windows_list::bounds(theirs));
    let near = |a: i32, b: i32| (a - b).abs() <= 3;
    assert!(near(one.left, room.left) && near(one.width(), room.width() / 2) && near(one.height(), room.height()), "{one:?}");
    assert!(near(other.right, room.right) && near(other.width(), room.width() * 3 / 10), "{other:?}");
    assert_eq!(desk.observe(false).unwrap().title, "Claudes", "it stays in its window");
    give(&mut desk, "place Claudes away");
    assert!(windows_list::is_minimized(window));
    give(&mut desk, "place Claudes full");
    assert!(near(windows_list::bounds(window).width(), room.width()));
    give(&mut desk, "place Claudes 40,40 640,540");
    let one = windows_list::bounds(window);
    assert!(near(one.width(), 600) && near(one.height(), 500), "{one:?}");

    // A point in the other window goes on there.
    desk.look_around(None).unwrap();
    let seen = desk.observe(true).unwrap();
    desk.looked_around();
    let picture = seen.picture.as_ref().unwrap();
    assert!(seen.shows_all && picture.area.width() >= room.width());
    let on_picture = |x: i32, y: i32| (x * picture.width / picture.area.width(), y * picture.height / picture.area.height());
    let (x, y) = on_picture(other.center().0 - picture.area.left, other.center().1 - picture.area.top);
    assert!(desk.light(picture).is_some());
    let press = parse_line(&format!("click {x},{y} \"empty\"")).unwrap().unwrap().action;
    desk.needs(&press, &seen);
    desk.target(&press, &seen);
    desk.perform(&press, &seen).unwrap();
    sleep(Duration::from_millis(200));
    assert_eq!(windows_list::title(theirs), "Pressed the empty part");

    // What's in the picture can stay on the screen.
    let ((x1, y1), (x2, y2)) = (on_picture(one.left + 20, one.top + 20), on_picture(one.left + 220, one.top + 120));
    let show = format!("draw seen image 700,300 1100,500 from p{x1},{y1} p{x2},{y2}");
    desk.perform(&parse_line(&show).unwrap().unwrap().action, &seen).unwrap();
    sleep(Duration::from_millis(900));
    let now = desk.observe(false).unwrap();
    assert!(now.drawing.contains("draw seen image"), "{}", now.drawing);
    let (was, is) =
        (pixels(Rect { left: one.left + 20, top: one.top + 20, right: one.left + 220, bottom: one.top + 120 }, 20, 10), {
            let corner = monitors::of(window).area;
            pixels(
                Rect { left: corner.left + 700, top: corner.top + 300, right: corner.left + 1100, bottom: corner.top + 500 },
                20,
                10,
            )
        });
    let (was, is) = (was.unwrap(), is.unwrap());
    let off = was.iter().zip(&is).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>() / was.len() as u64;
    assert!(off < 25, "it looks like what it was cut from: {off}");
    desk.perform(&parse_line("erase all").unwrap().unwrap().action, &seen).unwrap();

    // What's off limits stays so.
    let program = windows_list::program(theirs);
    drop(desk);
    let mut desk = WinDesk::new(&Settings { own_mouse: true, off_limits: vec![program], ..Settings::default() }, None).unwrap();
    desk.observe(false).unwrap();
    desk.look_around(None).unwrap();
    let seen = desk.observe(true).unwrap();
    let picture = seen.picture.unwrap();
    let (x, y) = on_picture_of(&picture, other.center());
    let light = picture.light[(y * picture.width + x) as usize];
    assert!(light < 8, "{light}");
}

/// On a picture of everything, also what isn't an app's window: from one window to another, and the taskbar.
#[test]
#[ignore = "uses the screen"]
fn reaches_everything_on_the_screen() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let (_claudes, window) = Window::open("Claudes", "reaches_everything_on_the_screen");
    let (_theirs, theirs) = Window::open("Theirs", "reaches_everything_on_the_screen");
    let monitor = monitors::of(window);
    for (window, across) in [(window, -1), (theirs, 1)] {
        let goal = monitor.part(Room::Side { across, down: 0, percent: 40 }).unwrap();
        monitors::arrange(window, goal, monitor.room).unwrap();
    }
    for own_mouse in [true, false] {
        unsafe { _ = SetWindowTextW(window, w!("Claudes")) };
        unsafe { _ = SetWindowTextW(theirs, w!("Theirs")) };
        // Neither of them is the one it starts in when that's the other.
        windows_list::bring_to_front(theirs);
        let mut desk = WinDesk::new(&Settings { own_mouse, mouse_glide: 0, ..Settings::default() }, None).unwrap();
        desk.observe(false).unwrap();
        desk.look_around(None).unwrap();
        let seen = desk.observe(true).unwrap();
        desk.looked_around();
        let on = |at: (i32, i32)| on_picture_of(seen.picture.as_ref().unwrap(), at);
        let (from, to) = (on(windows_list::bounds(window).center()), on(windows_list::bounds(theirs).center()));
        let taskbar = on((monitor.area.center().0, (monitor.room.bottom + monitor.area.bottom) / 2));
        let lines =
            [format!("drag {},{} {},{}", from.0, from.1, to.0, to.1), format!("hover {},{} \"taskbar\"", taskbar.0, taskbar.1)];
        // Where the left button was let go.
        let watcher = std::thread::spawn(|| {
            let (began, mut held) = (Instant::now(), None);
            loop {
                let is_down = unsafe { GetAsyncKeyState(VK_LBUTTON.0.into()) } < 0;
                match held {
                    Some(at) if !is_down => return Some(at),
                    None if began.elapsed() > Duration::from_secs(10) => return None,
                    _ => held = is_down.then(hands::cursor),
                }
                sleep(Duration::from_millis(2));
            }
        });
        for line in lines.iter().take(if monitor.room.bottom < monitor.area.bottom { 2 } else { 1 }) {
            let action = parse_line(line).unwrap().unwrap().action;
            desk.needs(&action, &seen);
            desk.target(&action, &seen);
            desk.perform(&action, &seen).unwrap_or_else(|problem| panic!("{line}, own mouse {own_mouse}: {problem}"));
        }
        sleep(Duration::from_millis(200));
        assert_eq!(windows_list::title(window), "Pressed the empty part", "own mouse {own_mouse}");
        let (x, y) = watcher.join().unwrap().expect("something was dragged");
        let goal = windows_list::bounds(theirs).center();
        assert!((x - goal.0).abs() <= 3 && (y - goal.1).abs() <= 3, "dropped at {x},{y} and not at {goal:?}, {own_mouse}");
    }
}

fn on_picture_of(picture: &kitesurf::screen::Picture, (x, y): (i32, i32)) -> (i32, i32) {
    let area = picture.area;
    ((x - area.left) * picture.width / area.width(), (y - area.top) * picture.height / area.height())
}

/// It may be in front already, or Windows doesn't let it come there, so there's nothing new to wait for.
#[test]
#[ignore = "uses the screen"]
fn goes_on_in_an_app_that_is_open_already() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let settings = || windows_list::every().into_iter().find(|window| apps::owner(*window).eq_ignore_ascii_case(SETTINGS));
    if settings().is_some() {
        return eprintln!("the user has the settings open, and may be using them");
    }
    let (_theirs, theirs) = Window::open("Theirs", "goes_on_in_an_app_that_is_open_already");
    // Windows lets a click bring a window to the front, whatever is there.
    let go_back = || {
        let (x, y) = windows_list::bounds(theirs).center();
        hands::press(Press::Click, x, y).unwrap();
        sleep(Duration::from_millis(300));
        assert_eq!(windows_list::front(), Some(theirs), "the user is in their own window first");
    };
    // It comes up only after Claude has looked, so Claude still works in the other window and opens it once more.
    go_back();
    let mut desk = WinDesk::new(&Settings { own_mouse: true, ..Settings::default() }, None).unwrap();
    let seen = desk.observe(false).unwrap();
    let shortcut = Action::Key(Chord::parse("win+i").unwrap());
    desk.needs(&shortcut, &seen);
    desk.perform(&shortcut, &seen).unwrap();
    desk.settle();
    let seen = desk.observe(false).unwrap();
    let was_open = settings().is_some();
    sleep(Duration::from_millis(1500));
    println!("open: {was_open}, then {}, in front: {:?}", settings().is_some(), windows_list::front().map(windows_list::title));
    let began = Instant::now();
    let opened = desk.perform(&Action::Open("settings".into(), None), &seen);
    let opening = began.elapsed();
    let now_in = desk.observe(false).unwrap().title;
    drop(desk);
    let Some(window) = settings() else { return eprintln!("there are no settings here") };
    let _closes = Closes(window);
    println!("{opened:?} after {opening:?}, now in {now_in}");

    let tries = [true, false].map(|own_mouse| {
        ["settings", "ms-settings:about"].map(|name| {
            go_back();
            let mut desk = WinDesk::new(&Settings { own_mouse, ..Settings::default() }, None).unwrap();
            let seen = desk.observe(false).unwrap();
            let began = Instant::now();
            let done = desk.perform(&Action::Open(name.into(), None), &seen);
            let took = began.elapsed();
            (name, own_mouse, done, took, desk.observe(false).unwrap().title)
        })
    });
    let title = windows_list::title(window);
    println!("{tries:?}");
    assert_eq!((opened, now_in.as_str()), (Ok(()), title.as_str()), "after the shortcut");
    assert!(opening < Duration::from_secs(3), "after the shortcut, took {opening:?}");
    for (name, own_mouse, done, took, now_in) in tries.into_iter().flatten() {
        assert_eq!((done, now_in.as_str()), (Ok(()), title.as_str()), "{name}, own_mouse: {own_mouse}");
        assert!(took < Duration::from_secs(3), "{name}, own_mouse: {own_mouse}, took {took:?}");
    }
}

/// Most apps are one of these inside. They stop updating once nothing of them can be seen.
#[test]
#[ignore = "uses the screen"]
fn works_in_a_browser_behind() {
    if let Ok(title) = std::env::var(SHOW) {
        return show_window(&title);
    }
    let edge = std::env::var("ProgramFiles(x86)").unwrap() + r"\Microsoft\Edge\Application\msedge.exe";
    if !std::path::Path::new(&edge).exists() {
        return eprintln!("there's no Edge here");
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let folder = std::env::temp_dir().join(format!("kitesurf-own-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let page = folder.join("page.html");
    // The dropdown takes a moment to open, as on a slow page.
    let html = "<!doctype html><title>Page</title><body style='background:#fff'><button id=b>Press me</button><button id=n>count 0</button>
        <form onsubmit='s.push(at(\"t\").value);at(\"t\").value=\"\";show();return false'><input id=t aria-label=Name></form><select id=d aria-label=Day><option>None<option>Friday<option>Saturday<option>Sunday</select><script>let c=0,s=[];const at=i=>document.getElementById(i);
        function show(){at('n').textContent='count '+c;document.title=`Page ${c} ${s} ${at('d').value}`}at('b').onclick=()=>{c++;show()};at('d').onchange=show;
        at('d').onmousedown=()=>{const end=Date.now()+300;while(Date.now()<end);}</script>";
    std::fs::write(&page, html).unwrap();
    let mut command = Command::new(edge);
    command.arg(format!("--user-data-dir={}", folder.join("profile").display()));
    command.args(["--no-first-run", "--no-default-browser-check", "--disable-sync", "--window-position=600,60"]);
    let address = page.display().to_string().replace('\\', "/");
    let mut edge = command.args(["--window-size=700,400".into(), format!("--app=file:///{address}")]).spawn().unwrap();
    let window = find("Page");
    let reader = WinDesk::new(&Settings { own_mouse: false, ..Settings::default() }, None);
    let loaded = |desk: &mut WinDesk| {
        let listed = desk.observe(false).is_ok_and(|seen| seen.controls.iter().any(|control| control.name == "Press me"));
        listed && windows_list::front() == Some(window)
    };
    if let Ok(mut desk) = reader {
        windows_list::bring_to_front(window);
        (0..50).any(|_| {
            loaded(&mut desk) || {
                sleep(Duration::from_millis(100));
                false
            }
        });
    }
    let (_theirs, theirs) = Window::open("Theirs", "works_in_a_browser_behind");
    sleep(Duration::from_millis(1500));

    let answers = r#"click 1 "Press me";click 3 "Name";type "olá you\nmilk\neggs\nbread\n1\n2\n3\n4\n5\n6\nlast";key enter;click 4 "Day";type "Saturday\n"|done ok"#;
    let lines = "olá you,milk,eggs,bread,1,2,3,4,5,6,last";
    let partly = std::panic::catch_unwind(|| work(answers, window, theirs).0);
    let title = windows_list::title(window);
    // And now all of it. The user's window is an ordinary one here, so that the other can come in front of it.
    let area = windows_list::bounds(window);
    unsafe {
        let (left, top) = (area.left - 60, area.top - 50);
        _ = SetWindowPos(theirs, Some(HWND_NOTOPMOST), left, top, area.width() + 150, area.height() + 120, SWP_NOACTIVATE);
    }
    let wholly = std::panic::catch_unwind(|| {
        assert!(windows_list::bring_to_front(window));
        let mut desk = WinDesk::new(&Settings { own_mouse: true, ..Settings::default() }, None).unwrap();
        let seen = desk.observe(false).unwrap();
        assert!(windows_list::bring_to_front(theirs));
        sleep(Duration::from_millis(1200));
        assert!(windows_list::is_hidden(window));
        let button = seen.controls.iter().position(|control| control.name == "Press me").unwrap() + 1;
        let press = Action::Press(Press::Click, Spot::Control(button), Held::default());
        assert_eq!(desk.needs(&press, &seen), Needs::Nothing);
        desk.perform(&press, &seen).unwrap();
        sleep(Duration::from_millis(300));
        assert_eq!(windows_list::front(), Some(theirs), "pressing it leaves the user's window in front");
        // It has to come to the front to be read, and then the user gets theirs back.
        let names = desk.observe(false).unwrap().controls.into_iter().map(|control| control.name).collect::<Vec<_>>();
        assert!(names.contains(&"count 2".to_owned()), "the list isn't an old one: {names:?}");
        assert_eq!(windows_list::front(), Some(window));
        drop(desk);
        sleep(Duration::from_millis(300));
        assert_eq!(windows_list::front(), Some(theirs));
    });
    let then = windows_list::title(window);
    // The same with the user's own mouse.
    let by_hand = std::panic::catch_unwind(|| {
        assert!(windows_list::bring_to_front(window));
        sleep(Duration::from_millis(500));
        let mut desk = WinDesk::new(&Settings { own_mouse: false, ..Settings::default() }, None).unwrap();
        let seen = desk.observe(false).unwrap();
        let day = seen.controls.iter().position(|control| control.name == "Day").unwrap() + 1;
        for action in [Action::Press(Press::Click, Spot::Control(day), Held::default()), Action::Type("Sunday\n".into())] {
            desk.perform(&action, &seen).unwrap();
        }
        sleep(Duration::from_millis(500));
        windows_list::title(window)
    });
    _ = edge.kill();
    _ = edge.wait();
    for _ in 0..40 {
        sleep(Duration::from_millis(100));
        if std::fs::remove_dir_all(&folder).is_ok() {
            break;
        }
    }
    assert_eq!((title, partly.unwrap()), (format!("Page 1 {lines} Saturday"), vec![Needs::Nothing; 6]));
    wholly.unwrap();
    assert_eq!(then, format!("Page 2 {lines} Saturday"));
    assert_eq!(by_hand.unwrap(), format!("Page 2 {lines} Sunday"));
}
