//! Aiming in a game on a real screen. The game is a stand-in that does what most do: it hides the mouse, keeps it in
//! the middle, and only goes by how far it's moved. It uses the mouse for a few seconds, so it only runs when asked
//! for: `cargo test --test game -- --ignored`.
#![cfg(windows)]

use std::cell::Cell;
use std::mem::size_of;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering::SeqCst;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyState};
use windows::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use kitesurf::action::parse_line;
use kitesurf::brain::{ClaudeCode, Launch};
use kitesurf::runner::{Check, Desk, Needs, Outcome, Person, Runner};
use kitesurf::settings::Settings;
use kitesurf::win::{Com, desk::WinDesk, guard, hands, windows_list};

/// Set as an argument, this test's own exe is the game, because Kitesurf never touches its own windows.
const PLAY: &str = "KITESURF_TEST_WINDOW";

thread_local! {
    /// How far the view was turned, and how far the cue was pulled since the button went down.
    static TURNED: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static PULLED: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    static SHOT: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    /// Since when W is down, how often it came again, and how it was in the end.
    static WALKS: Cell<Option<(Instant, u32)>> = const { Cell::new(None) };
    static WALKED: Cell<(u128, u32, bool)> = const { Cell::new((0, 0, false)) };
}

fn center(window: HWND) {
    let (mut inside, mut at) = (RECT::default(), POINT::default());
    unsafe {
        _ = GetClientRect(window, &mut inside);
        (at.x, at.y) = (inside.right / 2, inside.bottom / 2);
        _ = ClientToScreen(window, &mut at);
        _ = SetCursorPos(at.x, at.y);
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let add = |(x, y): (i32, i32), (right, down): (i32, i32)| (x + right, y + down);
    unsafe {
        match message {
            WM_INPUT => {
                let (mut input, mut size) = (RAWINPUT::default(), size_of::<RAWINPUT>() as u32);
                let into = Some((&raw mut input).cast());
                GetRawInputData(HRAWINPUT(lparam.0 as _), RID_INPUT, into, &mut size, size_of::<RAWINPUTHEADER>() as u32);
                let mouse = input.data.mouse;
                if mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 {
                    let by = (mouse.lLastX, mouse.lLastY);
                    match PULLED.get() {
                        Some(pulled) => PULLED.set(Some(add(pulled, by))),
                        None => TURNED.set(add(TURNED.get(), by)),
                    }
                }
                center(window);
            }
            WM_ACTIVATE => center(window),
            WM_LBUTTONDOWN => PULLED.set(Some((0, 0))),
            WM_LBUTTONUP => SHOT.set(PULLED.take().unwrap_or_default()),
            WM_KEYDOWN if wparam.0 == usize::from(b'W') => {
                WALKS.set(Some(WALKS.get().map_or((Instant::now(), 0), |(since, again)| (since, again + 1))));
            }
            WM_KEYUP if wparam.0 == usize::from(b'W') => {
                if let Some((since, again)) = WALKS.take() {
                    WALKED.set((since.elapsed().as_millis(), again, GetKeyState(0x10) < 0));
                }
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        let mut title = format!("turned {:?}, shot {:?}", TURNED.get(), SHOT.get());
        let (walked, again, ran) = WALKED.get();
        if walked != 0 {
            title += &format!(", walked {walked} {again} {ran}");
        }
        _ = SetWindowTextW(window, &HSTRING::from(title));
        DefWindowProcW(window, message, wparam, lparam)
    }
}

fn play() {
    unsafe {
        _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), lpszClassName: w!("KitesurfGame"), ..Default::default() };
        RegisterClassW(&class);
        let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
        let name = w!("KitesurfGame");
        let window = CreateWindowExW(WS_EX_TOPMOST, name, name, style, 200, 150, 500, 350, None, None, None, None).unwrap();
        let mouse = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, hwndTarget: window, ..Default::default() };
        RegisterRawInputDevices(&[mouse], size_of::<RAWINPUTDEVICE>() as u32).unwrap();
        ShowCursor(false);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

struct Game(Child);

impl Drop for Game {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

/// Nothing here has to be asked.
struct Nobody;

impl Person for Nobody {
    fn show(&mut self, _: &str, _: &str) {}

    fn confirm(&mut self, check: &Check) -> bool {
        panic!("{}", check.what);
    }

    fn step_aside(&mut self, _: Needs) -> bool {
        false
    }
}

#[test]
#[ignore = "uses the screen and mouse"]
fn aims_and_shoots() {
    if std::env::var_os(PLAY).is_some() {
        return play();
    }
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let _com = Com::start();
    let mut game = Command::new(std::env::current_exe().unwrap());
    game.args(["--ignored", "--exact", "aims_and_shoots", "--nocapture"]).env(PLAY, "1").stdout(Stdio::null());
    let _game = Game(game.spawn().unwrap());
    let find = || unsafe { FindWindowW(w!("KitesurfGame"), None) }.ok();
    let window = (0..100).find_map(|_| {
        sleep(Duration::from_millis(100));
        find()
    });
    let window = window.expect("the game opens");
    assert!(windows_list::bring_to_front(window));
    sleep(Duration::from_millis(300));

    let answers = "aim 150,0;aim -30,10|aim 0,40 0,-340 holding left|done";
    unsafe { std::env::set_var("KITESURF_TEST_ANSWERS", answers) };
    let program = PathBuf::from(env!("CARGO_BIN_EXE_kitesurf")).with_file_name("examples").join("fake-claude.exe");
    let mut brain = ClaudeCode::start(&Launch { program: program.into(), model: "m".into(), system: "s".into() }).unwrap();
    let mut desk = WinDesk::new(&Settings::default(), None).unwrap();
    let (stop, ask_before) = (&guard::STOP, &kitesurf::risk::ALL);
    let outcome = Runner { brain: &mut brain, desk: &mut desk, person: &mut Nobody, stop, ask_before }.run("shoot");
    assert_eq!(outcome, Outcome::Done(String::new()));
    let expected = "turned (120, 10), shot (0, -300)";
    assert_eq!(windows_list::title(window), expected);
    assert!(unsafe { GetAsyncKeyState(1) } >= 0, "the button is let go");

    // Putting the mouse back would turn the view again.
    let left = hands::cursor();
    drop(desk);
    sleep(Duration::from_millis(200));
    assert_eq!((windows_list::title(window).as_str(), hands::cursor()), (expected, left));

    walks(window);
}

/// Not a test of its own, because it uses the same game.
fn walks(window: HWND) {
    let mut desk = WinDesk::new(&Settings { hold_longest: 1, ..Settings::default() }, None).unwrap();
    let seen = desk.observe(true).unwrap();
    let mut give = |line: &str| desk.perform(&parse_line(line).unwrap().unwrap().action, &seen);
    let is_down = |key: u8| unsafe { GetAsyncKeyState(key.into()) } < 0;
    let walked = || {
        let title = windows_list::title(window);
        let numbers = title.split(", walked ").nth(1).expect("it walked").split(' ').collect::<Vec<_>>();
        (numbers[0].parse::<u32>().unwrap(), numbers[1].parse::<u32>().unwrap(), numbers[2] == "true")
    };

    // Runs and looks around at once, and the key comes again like on a keyboard.
    give("aim 200,0 -50,0 holding shift+w for 0.9").unwrap();
    let (took, again, ran) = walked();
    assert!((850..1400).contains(&took) && (3..=20).contains(&again) && ran, "{took} {again} {ran}");
    assert!(windows_list::title(window).starts_with("turned (270, 10), shot (0, -300)"), "{}", windows_list::title(window));
    // Only as long as the user allows.
    let problem = give("hold w 3").unwrap_err();
    assert!(problem.contains("1 seconds"), "{problem}");
    let (took, _, ran) = walked();
    assert!((950..1500).contains(&took) && !ran, "{took} {ran}");
    // Escape lets go right away.
    let stopping = std::thread::spawn(|| {
        sleep(Duration::from_millis(300));
        guard::STOP.store(true, SeqCst);
    });
    assert!(give("hold w+leftbutton 1").is_err());
    stopping.join().unwrap();
    guard::STOP.store(false, SeqCst);
    assert!(walked().0 < 800, "{:?}", walked());
    assert!(!is_down(b'W') && !is_down(1) && !is_down(0x10), "everything is let go");

    let mut never = WinDesk::new(&Settings { hold_longest: 0, ..Settings::default() }, None).unwrap();
    assert!(never.perform(&parse_line("hold w 1").unwrap().unwrap().action, &seen).is_err());
}
