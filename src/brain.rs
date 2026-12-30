//! Claude, through the Claude Code that's installed on this PC and signed in to the user's own plan.
//! Kitesurf starts it unchanged and never sees the sign-in.

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use crate::screen::Picture;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A piece of Claude's answer.
    Text(String),
    /// The answer is complete.
    End,
    /// Something went wrong; the text is for the user.
    Failed(String),
}

pub trait Brain {
    fn send(&mut self, text: &str, pictures: &[&Picture]) -> Result<(), String>;
    /// The next event, or None if nothing came within `wait`.
    fn next(&mut self, wait: Duration) -> Option<Event>;
}

/// What a conversation used up, as Claude Code counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Used {
    /// Tokens Claude had read before, which cost a fraction of new ones.
    pub cached: u64,
    pub new: u64,
    pub written: u64,
    /// What it would cost with an API key. On a plan nobody pays this, but it makes models comparable.
    pub dollars: f64,
}

impl Used {
    pub fn tokens(&self) -> u64 {
        self.cached + self.new + self.written
    }
}

impl std::ops::AddAssign for Used {
    fn add_assign(&mut self, other: Self) {
        self.cached += other.cached;
        self.new += other.new;
        self.written += other.written;
        self.dollars += other.dollars;
    }
}

impl fmt::Display for Used {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [all, cached, new, written] = [self.tokens(), self.cached, self.new, self.written].map(grouped);
        write!(f, "{all} tokens ({cached} from cache, {new} new, {written} written), ${:.3} at API prices", self.dollars)
    }
}

/// 1234567 as 1,234,567.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

pub struct ClaudeCode {
    child: Child,
    input: ChildStdin,
    events: Receiver<Event>,
    /// Whether an answer is still coming.
    answering: bool,
    sent: u32,
    used: Arc<Mutex<Used>>,
    /// Its own words about what went wrong, for the log.
    complaints: Arc<Mutex<String>>,
}

/// How to start Claude Code. Tests put a stand-in here.
pub struct Launch {
    pub program: OsString,
    pub model: String,
    pub system: String,
}

impl ClaudeCode {
    pub fn start(launch: &Launch) -> Result<Self, String> {
        let mut command = Command::new(&launch.program);
        command
            .args(["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json"])
            .args(["--include-partial-messages", "--no-session-persistence"])
            // Nothing but this conversation: no tools, and none of the user's own Claude Code setup.
            .args(["--strict-mcp-config", "--setting-sources", "", "--tools", ""])
            .args(["--model", &launch.model, "--effort", "low", "--system-prompt", &launch.system])
            .env("MAX_THINKING_TOKENS", "0")
            // A neutral folder, so no project's instructions are picked up.
            .current_dir(std::env::temp_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // Keys and settings of other tools must not decide who pays: it's always the plan.
        for (name, _) in std::env::vars_os() {
            let text = name.to_string_lossy();
            if text.starts_with("ANTHROPIC") || text.starts_with("CLAUDE") {
                command.env_remove(&name);
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => {
                "Kitesurf needs Claude Code, which isn't installed. Get it at claude.com/code.".into()
            }
            _ => format!("Claude Code didn't start: {error}"),
        })?;
        let (Some(input), Some(output), Some(errors)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            return Err("Claude Code didn't start properly.".into());
        };
        let (send, events) = channel();
        let used = Arc::new(Mutex::new(Used::default()));
        let count = used.clone();
        let complaints = Arc::new(Mutex::new(String::new()));
        let own_words = complaints.clone();
        // Read all the time, or Claude Code would stop once its error output is full.
        let errors = thread::spawn(move || {
            let mut text = String::new();
            _ = errors.take(16 * 1024).read_to_string(&mut text);
            text
        });
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                let Some(event) = read_event(&line) else { continue };
                if matches!(event, Event::Failed(_)) {
                    *own_words.lock().unwrap_or_else(PoisonError::into_inner) = line.chars().take(4000).collect();
                }
                // Only the line that ends an answer has the count, and it covers the whole conversation.
                if !matches!(event, Event::Text(_))
                    && let Some(so_far) = read_used(&line)
                {
                    *count.lock().unwrap_or_else(PoisonError::into_inner) = so_far;
                }
                if send.send(event).is_err() {
                    return;
                }
            }
            let said = errors.join().unwrap_or_default();
            own_words.lock().unwrap_or_else(PoisonError::into_inner).push_str(&said);
            _ = send.send(Event::Failed(explain(said.trim())));
        });
        Ok(Self { child, input, events, answering: false, sent: 0, used, complaints })
    }

    /// Whether it's still running and has finished its last answer, waiting a moment for the end of that.
    pub fn is_ready(&mut self) -> bool {
        while self.answering {
            match self.next(Duration::from_secs(2)) {
                Some(Event::Failed(_)) | None => return false,
                Some(_) => {}
            }
        }
        matches!(self.child.try_wait(), Ok(None))
    }

    /// How many messages were sent since the last time this was asked.
    pub fn take_count(&mut self) -> u32 {
        std::mem::take(&mut self.sent)
    }

    /// What it said about a failure, in its own words.
    pub fn complaints(&self) -> String {
        self.complaints.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// What this conversation used up to the last answer that ended.
    pub fn used_so_far(&self) -> Used {
        *self.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What this conversation used so far, waiting a moment for the end of an answer that's still coming.
    pub fn used(&mut self) -> Used {
        self.is_ready();
        self.used_so_far()
    }
}

impl Brain for ClaudeCode {
    fn send(&mut self, text: &str, pictures: &[&Picture]) -> Result<(), String> {
        let line = message(text, pictures);
        self.answering = true;
        self.sent += 1;
        let sent = self.input.write_all(line.as_bytes()).and_then(|()| self.input.flush());
        // If it's gone, its last words say more than "broken pipe".
        sent.map_err(|_| {
            loop {
                match self.next(Duration::from_secs(2)) {
                    Some(Event::Failed(reason)) => return reason,
                    Some(_) => {}
                    None => return "Claude Code stopped.".into(),
                }
            }
        })
    }

    fn next(&mut self, wait: Duration) -> Option<Event> {
        match self.events.recv_timeout(wait) {
            Ok(event) => {
                self.answering &= matches!(event, Event::Text(_));
                Some(event)
            }
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(Event::Failed("Claude Code stopped.".into())),
        }
    }
}

impl Drop for ClaudeCode {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

/// Where Claude Code is: on the PATH, or where its installer puts it.
pub fn find_claude() -> OsString {
    let name = if cfg!(windows) { "claude.exe" } else { "claude" };
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>());
    let home = std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join(".local").join("bin"));
    on_path.chain(home).map(|folder| folder.join(name)).find(|file| file.is_file()).map_or_else(|| name.into(), Into::into)
}

fn message(text: &str, pictures: &[&Picture]) -> String {
    let mut content = Vec::new();
    for picture in pictures {
        let source = json!({"type": "base64", "media_type": "image/jpeg", "data": base64(&picture.jpeg)});
        content.push(json!({"type": "image", "source": source}));
    }
    content.push(json!({"type": "text", "text": text}));
    format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": content}}))
}

/// What one line of Claude Code's output means, if anything.
fn read_event(line: &str) -> Option<Event> {
    let event: Value = serde_json::from_str(line).ok()?;
    match event["type"].as_str()? {
        "stream_event" => {
            let delta = &event["event"]["delta"];
            (delta["type"] == "text_delta").then(|| Event::Text(delta["text"].as_str().unwrap_or_default().into()))
        }
        "result" if event["is_error"] == true => Some(Event::Failed(explain(event["result"].as_str().unwrap_or_default()))),
        "result" => Some(Event::End),
        _ => None,
    }
}

/// What the conversation used, from the line that ends an answer. Added up over models, in case Claude Code
/// used another one on the side.
fn read_used(line: &str) -> Option<Used> {
    let event: Value = serde_json::from_str(line).ok()?;
    let mut used = Used { dollars: event["total_cost_usd"].as_f64().unwrap_or_default(), ..Used::default() };
    for model in event["modelUsage"].as_object()?.values() {
        let count = |name: &str| model[name].as_u64().unwrap_or_default();
        used.cached += count("cacheReadInputTokens");
        used.new += count("inputTokens") + count("cacheCreationInputTokens");
        used.written += count("outputTokens");
    }
    Some(used)
}

/// Claude Code's own words, unless they're ones a person can't do anything with.
fn explain(said: &str) -> String {
    let lower = said.to_lowercase();
    if ["/login", "not logged in", "invalid api key", "oauth", "authenticat"].iter().any(|sign| lower.contains(sign)) {
        return "Claude Code isn't signed in. Run \"claude auth login\" in a terminal, then try again.".into();
    }
    match said.lines().next_back() {
        Some(last) if !last.trim().is_empty() => {
            format!("Claude Code says: {}", last.trim().chars().take(200).collect::<String>())
        }
        _ => "Claude Code stopped without saying why.".into(),
    }
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = (0..3).fold(0u32, |group, i| (group << 8) | u32::from(chunk.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            let digit = (group >> (18 - 6 * i)) & 63;
            out.push(if i <= chunk.len() { char::from(DIGITS[digit as usize]) } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
        assert_eq!(base64(&[0xFB, 0xFF, 0xFE]), "+//+");
    }

    #[test]
    fn reads_what_claude_code_writes() {
        let text =
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"click 1\n"}}}"#;
        assert_eq!(read_event(text), Some(Event::Text("click 1\n".into())));
        assert_eq!(read_event(r#"{"type":"result","is_error":false,"result":"click 1"}"#), Some(Event::End));
        for other in [
            "",
            "not json",
            r#"{"type":"system","subtype":"init"}"#,
            r#"{"type":"assistant","message":{}}"#,
            r#"{"type":"stream_event","event":{"type":"message_start"}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"hm"}}}"#,
        ] {
            assert_eq!(read_event(other), None, "{other}");
        }
    }

    #[test]
    fn counts_tokens_of_every_model_used() {
        let result = r#"{"type":"result","is_error":false,"total_cost_usd":0.25,"modelUsage":{
            "a":{"inputTokens":2,"cacheCreationInputTokens":1000,"cacheReadInputTokens":2500,"outputTokens":40},
            "b":{"inputTokens":3,"cacheCreationInputTokens":0,"cacheReadInputTokens":0,"outputTokens":5}}}"#;
        let used = read_used(result).unwrap();
        assert_eq!(used, Used { cached: 2500, new: 1005, written: 45, dollars: 0.25 });
        assert_eq!(used.tokens(), 3550);
        assert_eq!(used.to_string(), "3,550 tokens (2,500 from cache, 1,005 new, 45 written), $0.250 at API prices");
        // An older or newer Claude Code that doesn't say.
        assert_eq!(read_used(r#"{"type":"result","is_error":false}"#), None);
    }

    #[test]
    fn long_numbers_are_grouped() {
        for (number, text) in [(0, "0"), (999, "999"), (1000, "1,000"), (1_234_567, "1,234,567")] {
            assert_eq!(grouped(number), text);
        }
    }

    #[test]
    fn errors_say_what_to_do() {
        let signed_out = r#"{"type":"result","is_error":true,"result":"Not logged in · Please run /login"}"#;
        assert!(matches!(read_event(signed_out), Some(Event::Failed(text)) if text.contains("claude auth login")));
        assert_eq!(explain("You've hit your limit · resets 3pm"), "Claude Code says: You've hit your limit · resets 3pm");
        assert_eq!(explain(""), "Claude Code stopped without saying why.");
    }

    #[test]
    fn a_message_is_one_line() {
        let picture = Picture { jpeg: vec![1, 2, 3], ..Picture::default() };
        let line = message("two\nlines \"quoted\"", &[&picture]);
        assert_eq!(line.matches('\n').count(), 1);
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["message"]["content"][0]["source"]["data"], "AQID");
        assert_eq!(value["message"]["content"][1]["text"], "two\nlines \"quoted\"");
    }

    #[test]
    fn a_missing_claude_code_is_explained() {
        let launch = Launch { program: "no-such-program-here".into(), model: "m".into(), system: "s".into() };
        assert!(ClaudeCode::start(&launch).is_err_and(|reason| reason.contains("isn't installed")));
    }
}
