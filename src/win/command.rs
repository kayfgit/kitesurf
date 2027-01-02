//! Runs a command out of sight and reads what it says.

use std::io::Read;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject};
use windows::core::PCWSTR;

use crate::runner::Ran;

/// Text in every language, no bars for how far something is, and lines that aren't cut where a console would end.
const FIRST: &str = "$ProgressPreference='SilentlyContinue';try{[Console]::OutputEncoding=New-Object Text.UTF8Encoding $false;$Host.UI.RawUI.BufferSize=New-Object Management.Automation.Host.Size 200,3000}catch{};";

/// How many bytes of the start and of the end are kept. Enough for an answer, and little enough to read fast.
const KEPT: usize = 4000;

/// The start and the end of a long text, however long it gets.
#[derive(Default)]
struct Ends {
    start: Vec<u8>,
    end: Vec<u8>,
    left_out: usize,
}

impl Ends {
    fn add(&mut self, bytes: &[u8]) {
        let (first, rest) = bytes.split_at(bytes.len().min(KEPT - self.start.len()));
        self.start.extend_from_slice(first);
        self.end.extend_from_slice(rest);
        let extra = self.end.len().saturating_sub(KEPT);
        self.end.drain(..extra);
        self.left_out += extra;
    }

    fn text(&self) -> String {
        if self.left_out == 0 {
            let all = [&self.start[..], &self.end].concat();
            return String::from_utf8_lossy(&all).trim().replace('\r', "");
        }
        // Cut in the middle of a letter, it would begin or end with a strange one.
        let part = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_matches('\u{FFFD}').trim().replace('\r', "");
        format!("{}\n[… {} bytes left out …]\n{}", part(&self.start), self.left_out, part(&self.end))
    }
}

/// A command and everything it starts, so that all of it can be ended.
struct Job(HANDLE);

impl Job {
    fn of(child: &Child) -> Option<Self> {
        unsafe {
            let job = Self(CreateJobObjectW(None, PCWSTR::null()).ok()?);
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).ok()?;
            Some(job)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // What it left open on purpose, such as an app, goes on.
        unsafe { _ = CloseHandle(self.0) };
    }
}

/// Runs a line of PowerShell, without a window, for at most this long. Err holds what to tell Claude.
pub fn run(command: &str, longest: Duration, go_on: impl Fn() -> bool) -> Result<Ran, String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let failed = |error: std::io::Error| format!("the command didn't start: {error}");
    let (mut said, says) = std::io::pipe().map_err(failed)?;
    let mut shell = Command::new(powershell());
    shell
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{FIRST}{command}"))
        .stdin(Stdio::null())
        .stdout(says.try_clone().map_err(failed)?)
        .stderr(says)
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(home) = std::env::var_os("USERPROFILE").filter(|home| PathBuf::from(home).is_dir()) {
        shell.current_dir(home);
    }
    let began = Instant::now();
    let mut child = shell.spawn().map_err(failed)?;
    let job = Job::of(&child);
    // It holds the other end of the pipe, which would never close.
    drop(shell);
    let kept = Arc::new(Mutex::new(Ends::default()));
    let keeps = kept.clone();
    // Read all the time, or the command would stop once the pipe is full.
    let reader = thread::spawn(move || {
        let mut bytes = [0; 8192];
        while let Ok(count @ 1..) = said.read(&mut bytes) {
            keeps.lock().unwrap_or_else(PoisonError::into_inner).add(&bytes[..count]);
        }
    });
    let code = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status.code();
        }
        let stopped = !go_on();
        if stopped || began.elapsed() > longest {
            if let Some(job) = &job {
                unsafe { _ = TerminateJobObject(job.0, 1) };
            }
            _ = child.kill();
            _ = child.wait();
            if stopped {
                return Err("the user stopped it".into());
            }
            break None;
        }
        sleep(Duration::from_millis(20));
    };
    let took = began.elapsed();
    // An app it started may hold the pipe for as long as it's open, so don't wait for the end of it.
    let ended = Instant::now();
    while !reader.is_finished() && ended.elapsed() < Duration::from_millis(300) {
        sleep(Duration::from_millis(5));
    }
    let said = kept.lock().unwrap_or_else(PoisonError::into_inner).text();
    Ok(Ran { said, code, took })
}

/// The one that comes with Windows, and not whatever else has that name.
fn powershell() -> PathBuf {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(60);

    fn says(command: &str) -> Ran {
        run(command, LONG, || true).unwrap()
    }

    #[test]
    fn reads_what_a_command_says() {
        let ran = says(r#"$a = "ação"; "$a é 'ok' \ €"; Write-Error 'não deu'; cmd /c "echo and more""#);
        assert!(ran.said.starts_with("ação é 'ok' \\ €"), "{ran:?}");
        assert!(ran.said.contains("não deu") && ran.said.ends_with("and more"), "{ran:?}");
        assert!(!ran.said.contains("CLIXML"), "{ran:?}");
        assert_eq!(ran.code, Some(0));
        assert_eq!(says("exit 3").code, Some(3));
        assert_eq!(says("this-is-no-command").code, Some(1));
    }

    #[test]
    fn wide_lines_stay_whole() {
        let ran = says("[pscustomobject]@{Name = 'a' * 90; Other = 'b' * 60} | Format-Table");
        assert!(ran.said.contains(&"b".repeat(60)), "{}", ran.said);
    }

    #[test]
    fn a_question_gets_no_answer_instead_of_waiting_forever() {
        let ran = says("Read-Host 'Name'");
        assert!(ran.took < Duration::from_secs(30) && ran.code.is_some(), "{ran:?}");
    }

    #[test]
    fn ends_what_takes_too_long_with_all_it_started() {
        let left = std::env::temp_dir().join(format!("kitesurf-left-{}.txt", std::process::id()));
        let command = format!("'begun'; cmd /c 'ping -n 7 127.0.0.1 >nul & echo on> \"{}\"'", left.display());
        let began = Instant::now();
        let ran = run(&command, Duration::from_secs(3), || true).unwrap();
        assert_eq!((ran.said.as_str(), ran.code), ("begun", None));
        assert!(began.elapsed() < Duration::from_secs(6), "{:?}", began.elapsed());
        sleep(Duration::from_secs(6));
        assert!(!left.exists(), "what it had started went on");
        let command = "cmd /c 'ping -n 60 127.0.0.1 >nul'";
        let began = Instant::now();
        let stopped = run(command, LONG, || began.elapsed() < Duration::from_secs(1));
        assert_eq!(stopped, Err("the user stopped it".into()));
        assert!(began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
    }

    /// Something it leaves running keeps the pipe open.
    #[test]
    fn does_not_wait_for_what_it_left_running() {
        let ran = says("Start-Process -NoNewWindow cmd '/c ping -n 20 127.0.0.1 >nul'; 'started'");
        assert_eq!(ran.said, "started");
        assert!(ran.took < Duration::from_secs(15), "{ran:?}");
    }

    #[test]
    fn keeps_both_ends_of_a_long_text() {
        let mut ends = Ends::default();
        (0..5000).for_each(|number| ends.add(format!("line {number} é\n").as_bytes()));
        let text = ends.text();
        assert!(text.starts_with("line 0 é\n") && text.ends_with("line 4999 é"), "{text}");
        assert!(text.contains("bytes left out") && text.len() < 2 * KEPT + 100 && !text.contains('\u{FFFD}'));
        let mut ends = Ends::default();
        ends.add("é".repeat(KEPT).as_bytes());
        assert_eq!(ends.text(), "é".repeat(KEPT), "nothing is left out");
    }
}
