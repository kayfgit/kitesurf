//! Stands in for Claude Code in tests: same way of talking, no account and no internet. It answers each
//! message with the lines given in WINGSUIT_TEST_ANSWERS, one answer per "|".

use std::io::{BufRead, Write, stdin, stdout};

fn main() {
    let answers = std::env::var("WINGSUIT_TEST_ANSWERS").unwrap_or_default();
    if answers == "signed out" {
        eprintln!("Not logged in · Please run /login");
        std::process::exit(1);
    }
    let mut answers = answers.split('|');
    let mut out = stdout().lock();
    for _ in stdin().lock().lines().map_while(Result::ok) {
        let answer = answers.next().unwrap_or("done").replace(';', "\n");
        for piece in answer.chars().collect::<Vec<_>>().chunks(4) {
            let text = serde_json::json!(piece.iter().collect::<String>());
            let line = format!(
                r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":{text}}}}}}}"#
            );
            writeln!(out, "{line}").unwrap();
        }
        writeln!(out, r#"{{"type":"result","is_error":false,"result":""}}"#).unwrap();
        out.flush().unwrap();
    }
}
