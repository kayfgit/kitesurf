//! Drawings on a real screen. It draws, moves the mouse and clicks for a few seconds, so it only runs when
//! asked for: `cargo test --test drawing -- --ignored`.
#![cfg(windows)]

use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, WindowFromPoint};

use kitesurf::action::Press;
use kitesurf::ink::{Change, parse};
use kitesurf::screen::Rect;
use kitesurf::trail::{Path, Style};
use kitesurf::win::{hands, overlay, picture};

const AREA: Rect = Rect { left: 600, top: 400, right: 800, bottom: 500 };

fn give(line: &str) {
    let (verb, rest) = line.split_once(' ').unwrap();
    match parse(verb, rest).unwrap() {
        Change::Draw(draft) => overlay::draw(&draft, None, |_, _| Err("none".into())).unwrap(),
        change => overlay::change(&change).unwrap(),
    }
}

/// Blue, green and red of a point on the screen, drawings included.
fn on_screen(x: i32, y: i32) -> [u8; 3] {
    let pixel = picture::pixels(Rect { left: x, top: y, right: x + 1, bottom: y + 1 }, 1, 1).unwrap();
    [pixel[0], pixel[1], pixel[2]]
}

fn becomes(what: &str, is_so: impl Fn() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < Duration::from_secs(5), "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Whether a click there would land on Kitesurf.
fn is_ours(x: i32, y: i32) -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(WindowFromPoint(POINT { x, y }), Some(&mut process)) };
    process == std::process::id()
}

#[test]
#[ignore = "uses the screen and mouse"]
fn draws_over_everything_and_stays_out_of_the_way() {
    const RED: [u8; 3] = [0, 0, 255];
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    hands::move_to(5, 5).unwrap();
    assert!(overlay::describe(None).contains("draw"), "Claude is told how much room there is");
    let before = (on_screen(700, 450), picture::take(AREA, &picture::Source::Screen(None)).unwrap());

    give("draw box rect 620,420 780,480 #ff0000 fill #ff0000");
    becomes("the box shows", || on_screen(700, 450) == RED);
    assert_ne!(on_screen(595, 395), RED, "nothing around it");
    assert!(!is_ours(700, 450), "clicks go through it");

    let picture = picture::take(AREA, &picture::Source::Screen(None)).unwrap();
    assert_eq!(picture.light, before.1.light, "pictures for Claude leave it out");
    becomes("the box is still there after a picture", || on_screen(700, 450) == RED);

    give("move box 0,100");
    becomes("it leaves its old place", || on_screen(700, 450) == before.0);
    becomes("it shows in its new place", || on_screen(700, 550) == RED);

    // The cross in the corner.
    assert!(!is_ours(620, 520));
    hands::move_to(700, 550).unwrap();
    becomes("the cross comes up", || is_ours(620, 520));
    assert!(!is_ours(700, 550), "clicks elsewhere still go through");
    hands::press(Press::Click, 620, 520).unwrap();
    becomes("the cross erases it", || on_screen(700, 550) != RED);
    becomes("the cross is gone too", || !is_ours(620, 520));
    assert!(!overlay::describe(None).contains("box"), "Claude knows it's gone");
    the_mouse_leaves_a_streak();
}

/// Not a test of its own, because both use the mouse.
fn the_mouse_leaves_a_streak() {
    let style = Style { color: [1.0, 0.0, 0.0, 1.0], size: 60.0, fade: Duration::from_millis(1500), recorded: true };
    let path = || Path::new((300, 640), (700, 640), Duration::from_millis(100));
    // Red against whatever is there.
    let redness = || {
        let [blue, green, red] = on_screen(690, 640).map(i32::from);
        red - blue.max(green)
    };
    let before = redness();
    overlay::trail(path(), style);
    becomes("the streak shows", || redness() > before.max(0) + 100);
    assert!(!is_ours(690, 640), "clicks go through it");
    let brightest = redness();
    becomes("it gets fainter", || redness() < brightest - 40);
    becomes("it's gone in the end", || redness() == before);

    overlay::trail(path(), Style { recorded: false, ..style });
    for _ in 0..20 {
        assert_eq!(redness(), before, "pictures of the screen leave it out");
        thread::sleep(Duration::from_millis(20));
    }
}
