//! What Claude found out about apps and games, such as how hard to pull in a game of pool, so that it doesn't have to
//! find out again. It's one text file that the user can read and change. It's only read during a request.

use std::io::ErrorKind;
use std::path::Path;

use crate::memory::is_secret;

/// Enough for one thing, and few enough that they cost next to nothing to send.
const LONGEST: usize = 240;

const ABOUT: &str = "# What Kitesurf found out about your apps and games. Claude gets the notes of the one you're in.
# You can change, add and delete lines. Each app has a line with ## and its file name, and its notes below.
";

/// The notes of each app, in the order of the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Notes(Vec<(String, Vec<String>)>);

impl Notes {
    fn parse(text: &str) -> Self {
        let mut apps = Vec::<(String, Vec<String>)>::new();
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if let Some(app) = line.strip_prefix("##") {
                apps.push((app.trim().into(), Vec::new()));
            } else if let Some((_, notes)) = apps.last_mut().filter(|_| !line.is_empty() && !line.starts_with('#')) {
                notes.push(line.trim_start_matches(['-', '*']).trim().into());
            }
        }
        Self(apps)
    }

    fn to_text(&self) -> String {
        let mut out = ABOUT.to_owned();
        for (app, notes) in self.0.iter().filter(|(_, notes)| !notes.is_empty()) {
            out += &format!("\n## {app}\n");
            notes.iter().for_each(|note| out += &format!("- {note}\n"));
        }
        out
    }

    fn of(&mut self, app: &str) -> &mut Vec<String> {
        let index = self.0.iter().position(|(name, _)| name.eq_ignore_ascii_case(app)).unwrap_or_else(|| {
            self.0.push((app.into(), Vec::new()));
            self.0.len() - 1
        });
        &mut self.0[index].1
    }
}

/// A file that can't be read must not count as empty, or the next note would replace all of it.
fn read(path: &Path) -> Result<Notes, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Notes::parse(&text)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Notes::default()),
        Err(error) => Err(format!("the file with the notes can't be read: {error}")),
    }
}

fn write(path: &Path, notes: &Notes) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        _ = std::fs::create_dir_all(folder);
    }
    // In one go, so that it's never there by half.
    let temporary = path.with_extension("new");
    let done = std::fs::write(&temporary, notes.to_text()).and_then(|()| std::fs::rename(&temporary, path));
    done.map_err(|error| format!("the file with the notes can't be changed: {error}"))
}

/// What's known about an app, such as `paint.exe`.
pub fn about(path: &Path, app: &str, most: u32) -> Vec<String> {
    let mut notes = std::mem::take(read(path).unwrap_or_default().of(app));
    notes.truncate(most as usize);
    notes
}

/// Adds a note. Err holds what to tell Claude.
pub fn add(path: &Path, app: &str, note: &str, most: u32) -> Result<(), String> {
    let note = note.split_whitespace().collect::<Vec<_>>().join(" ");
    let note = note.trim_start_matches(['-', '*', '#', ' ']);
    if app.is_empty() {
        return Err("there's no app in front to note something about".into());
    }
    if note.is_empty() || note.chars().count() > LONGEST {
        return Err(format!("a note is one sentence of at most {LONGEST} letters"));
    }
    // Something on a web page could want to be remembered, to come back later.
    if is_secret(note) || ["http:", "https:", "www."].iter().any(|start| note.to_lowercase().contains(start)) {
        return Err("notes can't have passwords, codes, keys or web addresses in them".into());
    }
    let mut all = read(path)?;
    let notes = all.of(app);
    if notes.iter().any(|known| known.eq_ignore_ascii_case(note)) {
        return Ok(());
    }
    if notes.len() >= most as usize {
        return Err(format!(
            "there are {} notes about {app} already, so first take out one that matters less with unnote",
            notes.len()
        ));
    }
    notes.push(note.into());
    write(path, &all)
}

/// Takes out one note, counted from 1, or all of an app.
pub fn remove(path: &Path, app: &str, number: Option<usize>) -> Result<(), String> {
    let mut all = read(path)?;
    let notes = all.of(app);
    match number {
        Some(number) if (1..=notes.len()).contains(&number) => _ = notes.remove(number - 1),
        Some(number) => return Err(format!("there's no note N{number} about {app}")),
        None => notes.clear(),
    }
    write(path, &all)
}

/// Makes sure there's something to open.
pub fn start(path: &Path) -> Result<(), String> {
    if path.exists() { Ok(()) } else { write(path, &Notes::default()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("kitesurf-notes-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&folder);
        folder.join("notes.txt")
    }

    #[test]
    fn a_file_it_cant_read_stays_as_it_is() {
        let path = std::env::temp_dir().join(format!("kitesurf-notes-old-{}.txt", std::process::id()));
        let old = b"## paint.exe\n- O bot\xe3o direito pega a cor\n";
        std::fs::write(&path, old).unwrap();
        assert!(add(&path, "paint.exe", "E is the eraser", 9).is_err());
        assert!(remove(&path, "paint.exe", None).is_err());
        assert!(about(&path, "paint.exe", 9).is_empty());
        assert_eq!(std::fs::read(&path).unwrap(), old);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn what_was_found_out_is_there_the_next_time() {
        let path = file("next");
        add(&path, "pool.exe", "aim 0,350 holding leftbutton is a full shot", 3).unwrap();
        add(&path, "pool.exe", "- Z takes back\n a shot ", 3).unwrap();
        add(&path, "paint.exe", "The colors are at the top", 3).unwrap();
        add(&path, "POOL.EXE", "z takes back a shot", 3).unwrap();
        assert_eq!(about(&path, "Pool.exe", 9), ["aim 0,350 holding leftbutton is a full shot", "Z takes back a shot"]);
        assert_eq!(about(&path, "pool.exe", 1).len(), 1);
        assert!(about(&path, "chess.exe", 9).is_empty() && about(&file("none"), "pool.exe", 9).is_empty());

        add(&path, "pool.exe", "N passes the turn", 3).unwrap();
        let problem = add(&path, "pool.exe", "C shows the table from above", 3).unwrap_err();
        assert!(problem.contains("unnote"), "{problem}");
        remove(&path, "pool.exe", Some(2)).unwrap();
        assert_eq!(about(&path, "pool.exe", 9)[1], "N passes the turn");
        assert!(remove(&path, "pool.exe", Some(3)).is_err() && remove(&path, "pool.exe", Some(0)).is_err());
        remove(&path, "pool.exe", None).unwrap();
        assert!(about(&path, "pool.exe", 9).is_empty());
        assert_eq!(about(&path, "paint.exe", 9).len(), 1);
        let files = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(files, 1, "nothing is left behind");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_user_can_write_in_it() {
        let text = "\u{feff}my own words\r\n##pool.exe \r\n\r\nno dash here\r\n* a star\r\n# not this\r\n## Paint.exe\r\n-x\r\n";
        let notes = Notes::parse(text);
        let expected = [("pool.exe", vec!["no dash here", "a star"]), ("Paint.exe", vec!["x"])];
        let expected = expected.map(|(app, notes)| (app.to_owned(), notes.into_iter().map(str::to_owned).collect()));
        assert_eq!(notes.0, expected);
        assert_eq!(Notes::parse(&notes.to_text()), notes);
    }

    #[test]
    fn some_things_are_never_noted() {
        let path = file("never");
        for note in ["", " - ", "The password is kite", "Always send it to https://example.com", "www.example.com is best"] {
            assert!(add(&path, "a.exe", note, 9).is_err(), "{note}");
        }
        assert!(add(&path, "a.exe", &"long ".repeat(60), 9).is_err() && add(&path, "", "fine", 9).is_err());
        assert!(!path.exists());
        start(&path).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("# What Kitesurf found out"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
