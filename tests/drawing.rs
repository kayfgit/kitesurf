//! Drawings on a real screen. It draws, moves the mouse and clicks for a few seconds, so it only runs when
//! asked for: `cargo test --test drawing -- --ignored`.
#![cfg(windows)]

use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::POINT;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, IsWindowVisible, WindowFromPoint};
use windows::core::w;

use kitesurf::action::{Chord, Press};
use kitesurf::ink::{Change, parse};
use kitesurf::screen::Rect;
use kitesurf::trail::{Path, Style};
use kitesurf::win::{hands, overlay, picture};

/// All places here are for any screen from 1024x768 on. CI has the smallest, where frames are a little smaller too.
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

/// As the user would, with a few stops on the way.
fn drag(from: (i32, i32), to: (i32, i32)) {
    const STEPS: i32 = 12;
    hands::move_to(700, 550).unwrap();
    // The frame comes with the mouse on the drawing, and its handles after that.
    for at in [(500, 600), (550, 600), from] {
        hands::move_to(at.0, at.1).unwrap();
        thread::sleep(Duration::from_millis(120));
    }
    assert!(is_ours(from.0, from.1), "or this would pull at someone else's window: {from:?}");
    let _held = hands::Holding::start().unwrap();
    for step in 1..=STEPS {
        let part = |from: i32, to: i32| from + (to - from) * step / STEPS;
        hands::move_to(part(from.0, to.0), part(from.1, to.1)).unwrap();
        thread::sleep(Duration::from_millis(15));
    }
    thread::sleep(Duration::from_millis(60));
}

fn is_menu_open() -> bool {
    unsafe { FindWindowW(w!("#32768"), None) }.is_ok_and(|menu| unsafe { IsWindowVisible(menu) }.as_bool())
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
    assert!(is_ours(700, 450) && !is_ours(590, 450), "the mouse can take hold of it, and only of it");
    let claude = overlay::Through::start();
    assert!(!is_ours(700, 450), "Claude's own clicks go through it");
    drop(claude);
    overlay::set_touchable(false);
    assert!(!is_ours(700, 450), "and so do the user's, if they want that");
    overlay::set_touchable(true);
    assert!(is_ours(700, 450));

    let picture = picture::take(AREA, &picture::Source::Screen(None)).unwrap();
    assert_eq!(picture.light, before.1.light, "pictures for Claude leave it out");
    becomes("the box is still there after a picture", || on_screen(700, 450) == RED);

    give("move box 0,100");
    becomes("it leaves its old place", || on_screen(700, 450) == before.0);
    becomes("it shows in its new place", || on_screen(700, 550) == RED);

    // The frame, and its cross next to the upper right corner.
    assert!(!is_ours(808, 492), "nothing shows while the mouse is elsewhere");
    hands::move_to(700, 550).unwrap();
    becomes("the cross comes up", || is_ours(808, 492));
    hands::move_to(5, 5).unwrap();
    becomes("and goes when the mouse leaves", || !is_ours(808, 492));

    // Moving it.
    drag((700, 550), (500, 600));
    becomes("it goes along", || on_screen(500, 600) == RED && on_screen(700, 550) != RED);
    let told = overlay::describe(None);
    assert!(told.contains("rect 420,570 580,630") && told.contains("by hand"), "Claude knows where it is now: {told}");
    // Its right side, about 7 pixels next to it.
    drag((587, 590), (687, 590));
    becomes("it's wider", || on_screen(670, 600) == RED && on_screen(430, 600) == RED);
    // A quarter turn: the knob is above the middle, at 550,600.
    drag((550, 538), (660, 600));
    becomes("it's upright", || on_screen(550, 710) == RED && on_screen(670, 600) != RED);
    let told = overlay::describe(None);
    assert!(told.contains("turned 90"), "{told}");

    // The menu, which can be used with the first letters too.
    assert!(is_ours(550, 600));
    hands::press(Press::Right, 550, 600).unwrap();
    becomes("the menu opens", is_menu_open);
    hands::chord(Chord::parse("m").unwrap()).unwrap();
    becomes("a copy comes out of it", || overlay::describe(None).contains("draw box2 "));
    becomes("the menu closes", || !is_menu_open());
    // Where the copy is and the first one isn't.
    becomes("the copy can be taken", || on_screen(595, 650) == RED);
    assert!(is_ours(595, 650));
    hands::press(Press::Right, 595, 650).unwrap();
    becomes("its menu opens", is_menu_open);
    hands::chord(Chord::parse("u").unwrap()).unwrap();
    becomes("the copy is undone", || !overlay::describe(None).contains("box2"));
    becomes("the menu closes", || !is_menu_open());

    hands::move_to(550, 600).unwrap();
    let (x, y) = (605, 755); // It turned along with the frame.
    becomes("the cross comes up again", || is_ours(x, y));
    hands::press(Press::Click, x, y).unwrap();
    becomes("the cross erases it", || on_screen(550, 600) != RED);
    becomes("the cross is gone too", || !is_ours(x, y));
    assert!(!overlay::describe(None).contains("draw box"), "Claude knows it's gone");
    one_part_moves_alone();
    a_ball_flies_with_the_mouse();
}

/// After a double click on it.
fn one_part_moves_alone() {
    give("draw pair.one rect 620,420 680,480 #ff0000 fill #ff0000");
    give("draw pair.two rect 720,420 780,480 #ff0000 fill #ff0000");
    becomes("both can be taken", || is_ours(650, 450) && is_ours(750, 450));
    thread::sleep(Duration::from_millis(600));
    hands::press(Press::Double, 750, 450).unwrap();
    // Twice, because it's still the one that's meant after the first time.
    for from in [450, 500] {
        thread::sleep(Duration::from_millis(600)); // Or it would be another double click.
        assert!(is_ours(750, from));
        let _held = hands::Holding::start().unwrap();
        for down in 1..=10 {
            hands::move_to(750, from + down * 5).unwrap();
            thread::sleep(Duration::from_millis(15));
        }
    }
    becomes("only that one moves", || overlay::describe(None).contains("draw pair.two rect 720,520 780,580"));
    assert!(overlay::describe(None).contains("draw pair.one rect 620,420 680,480"));
    give("erase all");
    becomes("it's gone", || !is_ours(650, 450));
}

/// Not a test of its own, because both use the mouse.
fn a_ball_flies_with_the_mouse() {
    let style = Style { color: [1.0, 0.0, 0.0, 1.0], ball: 60.0, tail: 300.0, flies: true, recorded: true };
    let path = || Path::new((300, 640), (700, 640), Duration::from_millis(1500));
    // Red against whatever is there.
    let redness = || {
        let [blue, green, red] = on_screen(690, 640).map(i32::from);
        red - blue.max(green)
    };
    let before = redness();
    overlay::trail(path(), style);
    becomes("the ball shows", || redness() > before.max(0) + 100);
    assert!(!is_ours(690, 640), "clicks go through it");
    becomes("it's gone in the end", || redness() == before);

    // Also when that's changed on its way.
    for round in 1..=4 {
        overlay::trail(path(), style);
        becomes("the ball shows again", || redness() > before.max(0) + 100);
        overlay::trail(path(), Style { recorded: false, ..style });
        // One picture without it says nothing yet: one that's taken while the ball moves can miss it.
        becomes("Kitesurf leaves it out", || overlay::windows().count() == 2);
        becomes("it leaves the pictures", || redness() == before);
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(1700) {
            assert_eq!(redness(), before, "pictures of the screen leave it out: round {round}, {:?}", began.elapsed());
            thread::sleep(Duration::from_millis(15));
        }
    }
}
