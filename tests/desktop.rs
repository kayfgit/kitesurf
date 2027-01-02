//! The whole way on a real screen: a small window of our own, a stand-in for Claude Code, and the real
//! reading, clicking and typing. It uses the mouse and keyboard for a few seconds, so it only runs when
//! asked for: `cargo test --test desktop -- --ignored`.
#![cfg(windows)]

use std::cell::RefCell;
use std::mem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use kitesurf::action::{Action, Spot, Stop, parse_line};
use kitesurf::brain::{ClaudeCode, Launch};
use kitesurf::held::Held;
use kitesurf::runner::{Check, Outcome, Person, Runner};
use kitesurf::win::{Com, desk::WinDesk, guard, windows_list};

/// Set as an argument, this test's own exe shows the window. Kitesurf never touches windows of its own
/// process, so the window has to be in another one.
const SHOW_WINDOW: &str = "KITESURF_TEST_WINDOW";
const TITLE: PCWSTR = w!("Kitesurf test window");
const SLOW_FIELD: PCWSTR = w!("RichEditD2DPT");
const PLUS: usize = 1;
const SEND: usize = 2;
/// Opens a dialog, but not at once.
const MORE: usize = 3;
const SAVE: usize = 4;

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            // The title says what was pressed, so the test can see it.
            WM_COMMAND if (wparam.0 & 0xFFFF) == PLUS => _ = SetWindowTextW(window, w!("Pressed plus")),
            WM_COMMAND if (wparam.0 & 0xFFFF) == SEND => _ = SetWindowTextW(window, w!("Pressed send")),
            WM_COMMAND if (wparam.0 & 0xFFFF) == MORE => _ = SetTimer(Some(window), MORE, 700, None),
            WM_COMMAND if (wparam.0 & 0xFFFF) == SAVE => _ = SetWindowTextW(window, w!("Pressed save")),
            WM_TIMER => {
                _ = KillTimer(Some(window), MORE);
                show_dialog();
            }
            WM_MBUTTONDOWN => _ = SetWindowTextW(window, w!("Middle down")),
            WM_MBUTTONUP => {
                let (x, y) = at(lparam);
                let shift = if wparam.0 & 4 != 0 { " with shift" } else { "" };
                _ = SetWindowTextW(window, &HSTRING::from(format!("Middle up at {x},{y}{shift}")));
            }
            WM_MOUSEWHEEL if wparam.0 & 8 != 0 => _ = SetWindowTextW(window, w!("Zoomed")),
            WM_LBUTTONDOWN => {
                SetCapture(window);
                DRAGGED.with_borrow_mut(|path| *path = vec![at(lparam)]);
            }
            WM_MOUSEMOVE if wparam.0 & 1 != 0 => DRAGGED.with_borrow_mut(|path| path.push(at(lparam))),
            WM_LBUTTONUP => {
                _ = ReleaseCapture();
                let path = DRAGGED.take();
                let ((left, top), (right, bottom)) = (path.first().copied().unwrap_or_default(), at(lparam));
                let ctrl = if wparam.0 & 8 != 0 { " with ctrl" } else { "" };
                let steps = if path.len() > 10 { "many" } else { "few" };
                _ = SetWindowTextW(window, &HSTRING::from(format!("{left},{top} to {right},{bottom} in {steps} steps{ctrl}")));
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

thread_local! {
    /// Where the mouse was since its button was pressed.
    static DRAGGED: RefCell<Vec<(i32, i32)>> = const { RefCell::new(Vec::new()) };
}

fn at(lparam: LPARAM) -> (i32, i32) {
    (i32::from(lparam.0 as i16), i32::from((lparam.0 >> 16) as i16))
}

/// Windows 11's Notepad garbles letters that arrive faster than it draws. This field has the same class
/// name, and loses them all.
unsafe extern "system" fn on_slow_field(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if message == WM_CHAR {
            return LRESULT(0);
        }
        CallWindowProcW(mem::transmute::<isize, WNDPROC>(EDIT_PROC.load(SeqCst)), window, message, wparam, lparam)
    }
}

static EDIT_PROC: AtomicIsize = AtomicIsize::new(0);

fn show_dialog() {
    let (class, title, style) = (w!("KitesurfTest"), w!("Kitesurf test dialog"), WS_OVERLAPPEDWINDOW | WS_VISIBLE);
    unsafe {
        let window = CreateWindowExW(WS_EX_TOPMOST, class, title, style, 300, 250, 400, 200, None, None, None, None).unwrap();
        let (menu, style) = (HMENU(SAVE as *mut _), WS_CHILD | WS_VISIBLE | WS_TABSTOP);
        let (none, parent) = (WINDOW_EX_STYLE(0), Some(window));
        _ = CreateWindowExW(none, w!("BUTTON"), w!("Save"), style, 20, 60, 200, 40, parent, Some(menu), None, None);
    }
}

fn show_window() {
    unsafe {
        let mut slow = WNDCLASSW::default();
        GetClassInfoW(None, w!("EDIT"), &mut slow).unwrap();
        EDIT_PROC.store(slow.lpfnWndProc.unwrap() as usize as isize, SeqCst);
        slow.lpfnWndProc = Some(on_slow_field);
        slow.lpszClassName = SLOW_FIELD;
        RegisterClassW(&slow);
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: w!("KitesurfTest"), ..Default::default() };
        RegisterClassW(&class);
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let window =
            CreateWindowExW(WS_EX_TOPMOST, w!("KitesurfTest"), TITLE, style, 100, 100, 460, 340, None, None, None, None).unwrap();
        let child = |class: PCWSTR, name: PCWSTR, extra: u32, y: i32, id: usize| {
            let menu = HMENU(id as *mut _);
            let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(extra);
            _ = CreateWindowExW(WS_EX_CLIENTEDGE, class, name, style, 20, y, 300, 40, Some(window), Some(menu), None, None);
        };
        child(w!("EDIT"), w!(""), 0, 20, 9);
        child(w!("BUTTON"), w!("Plus one"), 0, 70, PLUS);
        child(w!("BUTTON"), w!("Send"), 0, 120, SEND);
        child(SLOW_FIELD, w!(""), ES_MULTILINE as u32, 170, 10);
        child(w!("BUTTON"), w!("More"), 0, 220, MORE);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            // Tab goes from one to the next, as in any dialog.
            if IsDialogMessageW(window, &message).as_bool() {
                continue;
            }
            _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

struct SaysNo(Vec<String>);

impl Person for SaysNo {
    fn show(&mut self, _: &str, _: &str) {}
    fn confirm(&mut self, check: &Check) -> bool {
        self.0.push(check.what.clone());
        false
    }
    fn step_aside(&mut self, _: kitesurf::runner::Needs) -> bool {
        false
    }
}

struct Window(std::process::Child);

impl Drop for Window {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

#[test]
#[ignore = "uses the screen, mouse and keyboard"]
fn reads_clicks_types_and_asks() {
    if std::env::var_os(SHOW_WINDOW).is_some() {
        return show_window();
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let test = std::env::current_exe().unwrap();
    let mut command = std::process::Command::new(test);
    command.args(["--ignored", "--exact", "reads_clicks_types_and_asks", "--nocapture"]).env(SHOW_WINDOW, "1");
    let _window = Window(command.stdout(std::process::Stdio::null()).spawn().unwrap());

    let (found, is_found) = channel();
    thread::spawn(move || {
        for _ in 0..100 {
            if let Ok(window) = unsafe { FindWindowW(w!("KitesurfTest"), &HSTRING::from("Kitesurf test window")) } {
                return found.send(window.0 as isize).unwrap();
            }
            thread::sleep(Duration::from_millis(100));
        }
    });
    let window = HWND(is_found.recv_timeout(Duration::from_secs(12)).expect("the test window opens") as *mut _);
    assert!(windows_list::bring_to_front(window), "the test window should come to the front");

    // The field is 1, the buttons 2 and 3.
    let answers = r#"click 1;type "olá, 100% ok";click 2;key tab;key tab;type "- café\nend"|click 3;type never|done"#;
    unsafe { std::env::set_var("KITESURF_TEST_ANSWERS", answers) };
    let mut program = PathBuf::from(env!("CARGO_BIN_EXE_kitesurf"));
    program.set_file_name("examples");
    program.push("fake-claude.exe");
    let mut brain = ClaudeCode::start(&Launch { program: program.into(), model: "m".into(), system: "s".into() }).unwrap();

    let mut desk = WinDesk::new(&kitesurf::settings::Settings { own_mouse: false, ..Default::default() }, None).unwrap();
    let mut person = SaysNo(Vec::new());
    let outcome =
        Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &guard::STOP, ask_before: &kitesurf::risk::ALL }
            .run("test");

    use kitesurf::runner::Desk;
    let seen = desk.observe(true).unwrap();
    let field = seen.control(1).expect("the field");
    assert_eq!(field.value, "olá, 100% ok", "{}", seen.describe());
    let slow = unsafe { FindWindowExW(Some(window), None, SLOW_FIELD, None) }.unwrap();
    let mut text = [0; 64];
    let length = unsafe { SendMessageW(slow, WM_GETTEXT, Some(WPARAM(text.len())), Some(LPARAM(text.as_mut_ptr() as isize))) }.0;
    assert_eq!(String::from_utf16_lossy(&text[..length as usize]), "- café\r\nend");
    assert_eq!(seen.title, "Pressed plus", "Send must not have been pressed");
    assert_eq!(person.0, ["Click Send?"]);
    assert_eq!(outcome, Outcome::Done("Left out: Click Send".into()));
    // From one empty place to another, and never left hanging when it's stopped halfway.
    let point = |x, y| Stop { spot: Spot::Point(x, y), name: None };
    let drag = Action::Drag(vec![point(360, 60), point(420, 240)], Held::default());
    desk.perform(&drag, &seen).unwrap();
    thread::sleep(Duration::from_millis(200));
    let dragged = desk.observe(true).unwrap();
    // Seen without its frame: the picture starts at the window's corner, and these count from inside it.
    let numbers = dragged.title.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse::<i32>().ok()).collect::<Vec<_>>();
    let [left, top, right, bottom] = numbers[..] else { panic!("it was dragged: {}", dragged.title) };
    assert!((right - left - 60).abs() <= 2 && (bottom - top - 180).abs() <= 2, "{}", dragged.title);
    assert!(dragged.title.ends_with("many steps"), "{}", dragged.title);
    guard::STOP.store(true, SeqCst);
    assert!(desk.perform(&drag, &dragged).is_err());
    guard::STOP.store(false, SeqCst);
    assert!(unsafe { GetAsyncKeyState(1) } >= 0, "the button is let go");
    let mut give = |line: &str| {
        let seen = desk.observe(true).unwrap();
        desk.perform(&parse_line(line).unwrap().unwrap().action, &seen).unwrap();
        thread::sleep(Duration::from_millis(100));
        windows_list::title(window)
    };
    let clicked = give("click 360,60 \"nothing\" holding ctrl");
    assert!(clicked.ends_with(" with ctrl"), "{clicked}");
    let clicked = give("click 360,60 \"nothing\"");
    assert!(clicked.ends_with(" steps"), "it's let go again: {clicked}");
    let clicked = give("middleclick 360,60 \"nothing\"");
    assert!(clicked.starts_with("Middle up at ") && !clicked.contains("shift"), "{clicked}");
    let orbited = give("drag 360,60 420,240 holding shift+middlebutton");
    assert!(orbited.starts_with("Middle up at ") && orbited.ends_with(" with shift") && orbited != clicked, "{orbited}");
    assert_eq!(give("scroll up 2 holding ctrl"), "Zoomed");
    // Pointing presses nothing, and the mouse stays there.
    assert_eq!(give("hover 2 \"Plus one\""), "Zoomed");
    let (x, y) = kitesurf::win::hands::cursor();
    let mut plus = RECT::default();
    unsafe { GetWindowRect(FindWindowExW(Some(window), None, w!("BUTTON"), w!("Plus one")).unwrap(), &mut plus) }.unwrap();
    assert!((plus.left..plus.right).contains(&x) && (plus.top..plus.bottom).contains(&y), "{x},{y} {plus:?}");
    assert!([1, 4, 0x10, 0x11].into_iter().all(|key| unsafe { GetAsyncKeyState(key) } >= 0), "nothing stays down");
    // Someone who minimized everything wants to be on the desktop.
    assert_eq!(windows_list::first_on_screen(), Some(window));
    unsafe { _ = ShowWindow(window, SW_MINIMIZE) };
    thread::sleep(Duration::from_millis(500));
    assert_ne!(windows_list::first_on_screen(), Some(window), "a minimized window isn't what they're in");
    assert!(seen.picture.is_some_and(|picture| picture.jpeg.starts_with(&[0xFF, 0xD8]) && picture.width > 300));

    // Waiting ends early only where something was done and nothing came of it.
    assert!(windows_list::bring_to_front(window));
    let seen = desk.observe(true).unwrap();
    let mut wait = |first: Option<&str>| {
        desk.settle();
        if let Some(line) = first {
            desk.perform(&parse_line(line).unwrap().unwrap().action, &seen).unwrap();
        }
        let began = Instant::now();
        desk.perform(&Action::Wait(5), &seen).unwrap();
        (desk.is_frozen(), began.elapsed().as_secs())
    };
    assert_eq!(wait(None), (false, 5));
    assert_eq!(wait(Some("scroll down 1")), (true, 3));

    // All in one answer, with a dialog that isn't there yet.
    let answers = r#"click "More";click "Save";wait 5 until "Pressed save"|done ok"#;
    unsafe { std::env::set_var("KITESURF_TEST_ANSWERS", answers) };
    let mut program = PathBuf::from(env!("CARGO_BIN_EXE_kitesurf"));
    program.set_file_name("examples");
    program.push("fake-claude.exe");
    let mut brain = ClaudeCode::start(&Launch { program: program.into(), model: "m".into(), system: "s".into() }).unwrap();
    let outcome =
        Runner { brain: &mut brain, desk: &mut desk, person: &mut person, stop: &guard::STOP, ask_before: &[] }.run("test");
    assert_eq!(outcome, Outcome::Done("ok".into()));
    assert!(unsafe { FindWindowW(w!("KitesurfTest"), w!("Pressed save")) }.is_ok(), "the dialog's button was pressed");
}
