//! Talks to a stand-in for Claude Code (examples/fake-claude.rs) through a real process.

use std::path::PathBuf;
use std::time::Duration;

use kitesurf::brain::{Brain, ClaudeCode, Event, Launch};

fn start(answers: &str) -> ClaudeCode {
    let mut program = PathBuf::from(env!("CARGO_BIN_EXE_kitesurf"));
    program.set_file_name("examples");
    program.push(format!("fake-claude{}", std::env::consts::EXE_SUFFIX));
    // Only this test reads it, and each test runs in its own process under nextest.
    unsafe { std::env::set_var("KITESURF_TEST_ANSWERS", answers) };
    ClaudeCode::start(&Launch { program: program.into(), model: "m".into(), system: "s".into() }).expect("the stand-in starts")
}

fn answer(brain: &mut ClaudeCode) -> String {
    let mut text = String::new();
    loop {
        match brain.next(Duration::from_secs(10)).expect("an answer in time") {
            Event::Text(piece) => text += &piece,
            Event::End => return text,
            Event::Failed(reason) => panic!("{reason}"),
        }
    }
}

// One test, because the stand-in reads its answers from this process's environment.
#[test]
fn a_conversation_and_a_missing_sign_in() {
    let mut brain = start("click 1;type olá|done ok|done three|done four");
    brain.send("first", &[]).unwrap();
    assert_eq!(answer(&mut brain), "click 1\ntype olá");
    brain.send("second", &[]).unwrap();
    assert_eq!(answer(&mut brain), "done ok");
    assert_eq!(brain.take_count(), 2);
    // A request that ended early leaves the rest of the answer behind.
    brain.send("third", &[]).unwrap();
    // Counting the tokens waits for that rest, so nothing is missed.
    assert_eq!(brain.used().tokens(), 300);
    assert!(brain.is_ready());
    brain.send("fourth", &[]).unwrap();
    assert_eq!(answer(&mut brain), "done four");
    drop(brain);

    let mut brain = start("signed out");
    match brain.next(Duration::from_secs(10)) {
        Some(Event::Failed(reason)) => assert!(reason.contains("claude auth login"), "{reason}"),
        other => panic!("{other:?}"),
    }
}
