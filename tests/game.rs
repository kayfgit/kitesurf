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

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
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
use kitesurf::win::{Com, desk::WinDesk, eyes::Eyes, guard, hands, picture::Source, windows_list};

/// Set as an argument, this test's own exe is the game, because Kitesurf never touches its own windows.
const PLAY: &str = "KITESURF_TEST_WINDOW";

/// How long the ball rolls after a shot, and how long it takes to walk into the wall.
const ROLLS_FOR: Duration = Duration::from_millis(2500);
const TO_THE_WALL: Duration = Duration::from_millis(1500);

thread_local! {
    /// How far the view was turned, and how far the cue was pulled since the button went down.
    static TURNED: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    static PULLED: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    static SHOT: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    /// Since when W is down, how often it came again, and how it was in the end.
    static WALKS: Cell<Option<(Instant, u32)>> = const { Cell::new(None) };
    static WALKED: Cell<(u128, u32, bool)> = const { Cell::new((0, 0, false)) };
    /// Since when the ball rolls, and a leaf that never stops moving.
    static ROLLS: Cell<Option<Instant>> = const { Cell::new(None) };
    static LEAF: Cell<i32> = const { Cell::new(0) };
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

/// A ball on a table, the leaf, and bars that come closer while walking.
fn paint(window: HWND) {
    let part = |since: Option<Instant>, takes: Duration| {
        since.map_or(0.0, |since| (since.elapsed().as_secs_f64() / takes.as_secs_f64()).min(1.0))
    };
    let ball = 20 + (part(ROLLS.get(), ROLLS_FOR) * 350.0) as i32;
    let walked = (part(WALKS.get().map(|(since, _)| since), TO_THE_WALL) * 300.0) as i32;
    // Never the same after a fixed time, or it would look frozen.
    LEAF.set((LEAF.get() * 5 + 7) % 16);
    unsafe {
        let mut info = PAINTSTRUCT::default();
        let screen = BeginPaint(window, &mut info);
        let fill = |left: i32, top: i32, width: i32, height: i32, color: u32| {
            let brush = CreateSolidBrush(COLORREF(color));
            FillRect(screen, &RECT { left, top, right: left + width, bottom: top + height }, brush);
            _ = DeleteObject(brush.into());
        };
        fill(0, 0, 500, 200, 0x0030_6020);
        fill(ball, 60, 90, 90, 0x00F0_F0F0);
        fill(440, 5 + LEAF.get(), 12, 12, 0x0000_A0FF);
        (0..10).for_each(|bar| fill((bar * 60 + walked) % 600 - 60, 200, 30, 150, 0x00C0_C0C0));
        (0..10).for_each(|bar| fill((bar * 60 + walked) % 600 - 30, 200, 30, 150, 0x0020_2020));
        _ = EndPaint(window, &info);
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
            WM_LBUTTONUP => {
                SHOT.set(PULLED.take().unwrap_or_default());
                ROLLS.set(Some(Instant::now()));
            }
            WM_TIMER => {
                _ = InvalidateRect(Some(window), None, false);
                return LRESULT(0);
            }
            WM_PAINT => {
                paint(window);
                return LRESULT(0);
            }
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
        SetTimer(Some(window), 1, 40, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

struct Game(Child);

fn start() -> Game {
    let mut game = Command::new(std::env::current_exe().unwrap());
    game.args(["--ignored", "--exact", "aims_and_shoots", "--nocapture"]).env(PLAY, "1").stdout(Stdio::null());
    Game(game.spawn().unwrap())
}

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
    let _game = start();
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
    let mut desk = WinDesk::new(&Settings { own_mouse: false, ..Settings::default() }, None).unwrap();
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
    sees_what_happens(window);
    leaves_out_what_comes_over_it(window);
}

/// Not a test of its own, because it uses the same game.
fn walks(window: HWND) {
    let mut desk = WinDesk::new(&Settings { own_mouse: false, hold_longest: 1, ..Settings::default() }, None).unwrap();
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

    let mut never = WinDesk::new(&Settings { own_mouse: false, hold_longest: 0, ..Settings::default() }, None).unwrap();
    assert!(never.perform(&parse_line("hold w 1").unwrap().unwrap().action, &seen).is_err());
}

/// Nor is this one. The leaf never stops, as in most games.
fn sees_what_happens(window: HWND) {
    let give = |desk: &mut WinDesk, line: &str| {
        let (action, began) = (parse_line(line).unwrap().unwrap().action, Instant::now());
        let seen = desk.observe(true).unwrap();
        desk.perform(&action, &seen).unwrap();
        began.elapsed()
    };
    let mut desk = WinDesk::new(&Settings { own_mouse: false, ..Settings::default() }, None).unwrap();
    desk.observe(true).unwrap();
    assert!(!desk.settle(), "the leaf moves");
    _ = desk.missed();

    // It's ready as soon as the ball lies still, and not only when the time is up.
    give(&mut desk, "aim 0,100 holding left");
    let took = give(&mut desk, "wait 15");
    assert!((2500..10_000).contains(&took.as_millis()), "{took:?}");
    let began = Instant::now();
    assert!(!desk.settle());
    assert!(began.elapsed() < Duration::from_millis(1300), "{:?}", began.elapsed());
    let missed = desk.missed().expect("the ball rolled");
    println!("waited {took:?}, and saw what happened {:?} tenths of a second ago", missed.ago);
    assert_eq!(missed.ago.len(), 6);
    std::fs::write(std::env::temp_dir().join("kitesurf-film.jpg"), &missed.picture.jpeg).unwrap();
    assert!(desk.missed().is_none());

    // It also looks while nobody waits for anything, as when Claude thinks.
    desk.observe(true).unwrap();
    give(&mut desk, "hold leftbutton 0.1");
    sleep(Duration::from_millis(3000));
    assert!(desk.missed().is_some_and(|missed| missed.ago.len() >= 4));

    // Walks into the wall and stops there.
    let took = give(&mut desk, "hold w 9 until still");
    assert!((1500..4500).contains(&took.as_millis()), "{took:?}");
    println!("walked {took:?}");
    assert!(unsafe { GetAsyncKeyState(i32::from(b'W')) } >= 0);

    // When it's turned off, nothing is kept.
    let mut off = WinDesk::new(&Settings { own_mouse: false, film_pictures: 0, ..Settings::default() }, None).unwrap();
    off.observe(true).unwrap();
    give(&mut off, "aim 0,100 holding left");
    let took = give(&mut off, "wait 15");
    assert!(took < Duration::from_secs(10) && off.missed().is_none(), "{took:?}");
    assert!(unsafe { IsWindow(Some(window)) }.as_bool());
}

/// Something private could come up while Kitesurf watches. Here it's another game right over the first.
fn leaves_out_what_comes_over_it(window: HWND) {
    let _other = start();
    let find = || unsafe {
        let first = FindWindowExW(None, None, w!("KitesurfGame"), None).ok()?;
        if first != window { Some(first) } else { FindWindowExW(None, Some(first), w!("KitesurfGame"), None).ok() }
    };
    let other = (0..100).find_map(|_| {
        sleep(Duration::from_millis(100));
        find()
    });
    let other = other.expect("the other game opens");
    assert!(windows_list::bring_to_front(other));
    sleep(Duration::from_millis(300));
    let films = |window: HWND| {
        let eyes = Eyes::new(6, None);
        eyes.follow(Some(window));
        // Its ball rolls.
        unsafe {
            _ = PostMessageW(Some(other), WM_LBUTTONDOWN, WPARAM(0), LPARAM(0));
            _ = PostMessageW(Some(other), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
        }
        for _ in 0..25 {
            eyes.look(Some(window), &Source::Screen(None), true);
            sleep(Duration::from_millis(100));
        }
        eyes.missed().is_some()
    };
    assert!(films(other), "it sees the one in front");
    assert!(!films(window), "and nothing in place of the one behind it");
}
