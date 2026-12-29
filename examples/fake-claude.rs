//! Stands in for Claude Code in tests: same way of talking, no account and no internet. It answers each
//! message with the lines given in KITESURF_TEST_ANSWERS, one answer per "|".

use std::io::{BufRead, Write, stdin, stdout};

fn main() {
    let answers = std::env::var("KITESURF_TEST_ANSWERS").unwrap_or_default();
    if answers == "signed out" {
        eprintln!("Not logged in · Please run /login");
        std::process::exit(1);
    }
    let mut answers = answers.split('|');
    let mut out = stdout().lock();
    for count in stdin().lock().lines().map_while(Result::ok).zip(1..).map(|(_, count)| count) {
        let answer = answers.next().unwrap_or("done").replace(';', "\n");
        for piece in answer.chars().collect::<Vec<_>>().chunks(4) {
            let text = serde_json::json!(piece.iter().collect::<String>());
            let line = format!(
                r#"{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":{text}}}}}}}"#
            );
            writeln!(out, "{line}").unwrap();
        }
        // Like the real one, it counts from the start of the conversation: 100 tokens for each message.
        let (cached, new, written) = (60 * count, 30 * count, 10 * count);
        let used = format!(
            r#"{{"inputTokens":{new},"cacheCreationInputTokens":0,"cacheReadInputTokens":{cached},"outputTokens":{written}}}"#
        );
        let line =
            format!(r#"{{"type":"result","is_error":false,"result":"","total_cost_usd":0.{count},"modelUsage":{{"m":{used}}}}}"#);
        writeln!(out, "{line}").unwrap();
        out.flush().unwrap();
    }
}
