//! Writes down everything about a request, so that whoever works on Kitesurf can see afterwards what happened.
//! Each request has a folder with `log.txt` and the pictures Claude got. It stays on this PC, and the oldest
//! folders go when there are too many. What a thread does belongs to the request that's open on it.

use std::cell::RefCell;
use std::fs::{File, OpenOptions, create_dir_all};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::screen::Picture;

/// What happens between requests, next to their folders.
const EVENTS: &str = "kitesurf.txt";
const MOST_EVENTS: u64 = 1024 * 1024;

struct Log {
    folder: PathBuf,
    file: File,
    began: Instant,
    /// How many there are, if they're kept.
    pictures: Option<u32>,
}

thread_local! {
    static OPEN: RefCell<Option<Log>> = const { RefCell::new(None) };
}

/// Writes a line, if a request is being logged: `note!("click", "at {x},{y}")`.
#[macro_export]
macro_rules! note {
    ($kind:literal, $($text:tt)*) => {
        if $crate::log::is_on() {
            $crate::log::write($kind, &format!($($text)*));
        }
    };
}

/// Ends the request's log, however the request ends.
pub struct Logging(());

impl Drop for Logging {
    fn drop(&mut self) {
        OPEN.take();
    }
}

/// Starts the log of a request. `now` is the date and time, such as "2026-12-30 14.22.05". If it can't be
/// written, everything goes on without it.
pub fn begin(root: &Path, now: &str, request: &str, pictures: bool) -> Logging {
    let open = || {
        let words = request.lines().next().unwrap_or_default().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' });
        let words = words.collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        let name = format!("{now} {}", words.chars().take(40).collect::<String>());
        let folder = root.join(name.trim_end());
        create_dir_all(&folder)?;
        let file = OpenOptions::new().create(true).append(true).open(folder.join("log.txt"))?;
        std::io::Result::Ok(Log { folder, file, began: Instant::now(), pictures: pictures.then_some(0) })
    };
    OPEN.set(open().ok());
    Logging(())
}

pub fn is_on() -> bool {
    OPEN.with_borrow(Option::is_some)
}

/// Written at once, so that it's still there after a crash.
pub fn write(kind: &str, text: &str) {
    OPEN.with_borrow_mut(|open| {
        let Some(log) = open else { return };
        let mut lines = text.trim_end().lines();
        let mut out = format!("{:9.3}  {kind:<9} {}\n", log.began.elapsed().as_secs_f64(), lines.next().unwrap_or_default());
        for line in lines {
            out += &format!("{:21} {line}\n", "|");
        }
        _ = log.file.write_all(out.as_bytes());
    });
}

/// Keeps a picture that Claude gets, and says which one it is.
pub fn picture(picture: &Picture) {
    let kept = OPEN.with_borrow_mut(|open| {
        let log = open.as_mut()?;
        let count = log.pictures.as_mut()?;
        *count += 1;
        let name = format!("{count}.jpg");
        std::fs::write(log.folder.join(&name), &picture.jpeg).ok().map(|()| name)
    });
    let area = picture.area;
    note!(
        "picture",
        "{}, {}x{}, of the screen from {},{} to {},{}",
        kept.as_deref().unwrap_or("not kept"),
        picture.width,
        picture.height,
        area.left,
        area.top,
        area.right,
        area.bottom
    );
}

/// Something that isn't part of a request, such as a start or a changed setting.
pub fn event(root: &Path, now: &str, text: &str) {
    let path = root.join(EVENTS);
    if std::fs::metadata(&path).is_ok_and(|file| file.len() > MOST_EVENTS) {
        _ = std::fs::rename(&path, root.join("kitesurf-old.txt"));
    }
    _ = create_dir_all(root);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        _ = file.write_all(format!("{now}  {text}\n").as_bytes());
    }
}

/// The folders of all requests, oldest first.
pub fn requests(root: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(root).into_iter().flatten().flatten();
    let ours = all.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let mut ours = ours.map(|entry| entry.path()).filter(|path| is_request(path)).collect::<Vec<_>>();
    // Their names start with when they were made.
    ours.sort_unstable();
    ours
}

/// Deletes the oldest requests until the rest fit, but never the newest one. Whatever else is in there stays.
pub fn clean(root: &Path, most: u64) {
    let ours = requests(root);
    let mut left = 0;
    for (age, folder) in ours.iter().rev().enumerate() {
        let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
        left += files.filter_map(|file| Some(file.metadata().ok()?.len())).sum::<u64>();
        if age > 0 && left > most {
            _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// Whether a folder's name starts like "2026-12-30 14.22.05".
fn is_request(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default().as_bytes();
    let shape = b"0000-00-00 00.00.00";
    name.len() >= shape.len()
        && name.iter().zip(shape).all(|(is, should)| if *should == b'0' { is.is_ascii_digit() } else { is == should })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("kitesurf-log-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn everything_about_a_request_is_in_its_folder() {
        let root = folder("request");
        note!("lost", "nothing is open");
        {
            let _log = begin(&root, "2026-12-30 14.22.05", "open: \"Notepad\"?\nplease", true);
            note!("answer", "click {}\ntype hi", 12);
            picture(&Picture { jpeg: vec![1, 2, 3], width: 4, height: 5, ..Picture::default() });
        }
        note!("lost", "it has ended");
        let request = root.join("2026-12-30 14.22.05 open Notepad");
        let text = std::fs::read_to_string(request.join("log.txt")).unwrap();
        let lines = text.lines().collect::<Vec<_>>();
        assert!(lines[0].ends_with("answer    click 12"), "{text}");
        assert!(lines[1].starts_with('|') && lines[1].ends_with("type hi"), "{text}");
        assert!(lines[2].contains("1.jpg, 4x5"), "{text}");
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(std::fs::read(request.join("1.jpg")).unwrap(), [1, 2, 3]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn pictures_can_be_left_out() {
        let root = folder("no-pictures");
        {
            let _log = begin(&root, "2026-12-30 14.22.05", "", false);
            picture(&Picture::default());
        }
        let request = root.join("2026-12-30 14.22.05");
        assert_eq!(std::fs::read_dir(&request).unwrap().count(), 1);
        assert!(std::fs::read_to_string(request.join("log.txt")).unwrap().contains("not kept"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_old_requests_are_deleted() {
        let root = folder("clean");
        for (name, size) in [("2026-01-01 10.00.00 a", 60), ("2026-01-02 10.00.00 b", 60), ("2026-01-03 10.00.00 c", 60)] {
            create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("log.txt"), vec![0; size]).unwrap();
        }
        create_dir_all(root.join("holiday photos")).unwrap();
        std::fs::write(root.join("holiday photos").join("a.jpg"), vec![0; 500]).unwrap();
        event(&root, "2026-01-03 10.00.00", "Kitesurf started");
        let left = || {
            let mut names =
                std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
            names.sort();
            names
        };
        clean(&root, 1000);
        assert_eq!(left().len(), 5);
        clean(&root, 130);
        assert_eq!(left(), ["2026-01-02 10.00.00 b", "2026-01-03 10.00.00 c", "holiday photos", "kitesurf.txt"]);
        clean(&root, 0);
        assert_eq!(left(), ["2026-01-03 10.00.00 c", "holiday photos", "kitesurf.txt"], "the newest one stays");
        std::fs::remove_dir_all(root).unwrap();
    }
}
