//! Turning the memory off, the way the settings window and Claude do it. By itself in this file, because it
//! needs a settings folder of its own.
#![cfg(windows)]

use kitesurf::memory::{self, Task};
use kitesurf::runner::Outcome;
use kitesurf::settings::{self, Settings};
use kitesurf::win::save::save;

#[test]
fn turning_it_off_deletes_it_right_away() {
    let folder = std::env::temp_dir().join(format!("kitesurf-memory-off-{}", std::process::id()));
    // Nothing else runs in here yet.
    unsafe { std::env::set_var("APPDATA", &folder) };
    let path = settings::memory().unwrap();
    assert!(path.starts_with(&folder));
    let task = Task { when: memory::now(), request: "a".into(), did: Vec::new(), end: Outcome::Stopped };
    memory::keep(&path, task, &Settings::load());
    save("memory_requests", "3").unwrap();
    assert!(path.exists(), "other settings leave it alone");
    save("memory", "off").unwrap();
    assert!(!path.exists());
    std::fs::remove_dir_all(folder).unwrap();
}
