//! Finds the app someone means among the ones installed.

use crate::risk::plain;

/// Apps whose name depends on the Windows language.
const ALSO_CALLED: &[&[&str]] = &[
    &["notepad", "bloco de notas"],
    &["calculator", "calculadora", "calc"],
    &["file explorer", "explorador de arquivos", "explorer"],
    &["settings", "configuracoes"],
    &["command prompt", "prompt de comando", "cmd"],
    &["snipping tool", "ferramenta de captura"],
    &["clock", "relogio"],
    &["photos", "fotos"],
    &["camera"],
    &["control panel", "painel de controle"],
    &["task manager", "gerenciador de tarefas"],
    &["media player", "reprodutor multimidia"],
];

/// The best match's place in `installed`, if something matches well enough.
pub fn find(wanted: &str, installed: &[String]) -> Option<usize> {
    let (exact, wanted) = (wanted.trim().to_lowercase(), plain(wanted));
    if wanted.is_empty() {
        return None;
    }
    let group = ALSO_CALLED.iter().find(|names| names.contains(&wanted.as_str()));
    let names = group.map_or_else(|| vec![wanted.as_str()], |names| names.to_vec());
    let score = |name: &str| {
        if name.to_lowercase() == exact {
            return Some(6);
        }
        // "Notepad++" isn't "Notepad", though its letters are the same.
        let has_symbols = name.contains(|c: char| !c.is_alphanumeric() && !c.is_whitespace());
        let name = plain(name);
        let best = names.iter().filter_map(|wanted| closeness(wanted, &name)).max();
        if best == Some(4) && !has_symbols { Some(5) } else { best }
    };
    installed
        .iter()
        .enumerate()
        .filter(|(_, name)| !is_remover(name))
        .filter_map(|(index, name)| score(name).map(|score| (score, std::cmp::Reverse(name.len()), index)))
        .max()
        .map(|(.., index)| index)
}

fn closeness(wanted: &str, name: &str) -> Option<u8> {
    if name == wanted {
        Some(4)
    } else if name.starts_with(&format!("{wanted} ")) {
        Some(3)
    } else if format!(" {name} ").contains(&format!(" {wanted} ")) {
        Some(2)
    } else if wanted.len() >= 4 && name.replace(' ', "").contains(&wanted.replace(' ', "")) {
        Some(1)
    } else {
        None
    }
}

/// The Start menu holds uninstallers too, and "open X" should never find one.
fn is_remover(name: &str) -> bool {
    let name = plain(name);
    ["uninstall", "desinstalar", "remove "].iter().any(|word| name.contains(word))
}

/// A web address, with https:// added if it was left out. Nothing else counts, such as file:// or commands.
pub fn web_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.contains(|c: char| c.is_whitespace() || c.is_control() || c == '"') {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(text.into());
    }
    let host = lower.split(['/', '?', '#']).next()?;
    let ending = host.rsplit_once('.')?.1;
    let looks_right = !text.contains(':')
        && ending.len() >= 2
        && ending.bytes().all(|b| b.is_ascii_alphabetic())
        && !["exe", "msi", "bat", "cmd", "lnk", "ps", "js", "vbs", "txt", "pdf", "docx", "xlsx"].contains(&ending)
        && host.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    looks_right.then(|| format!("https://{text}"))
}

/// The app of the Windows settings, as Windows calls it. It never has a second window.
pub const SETTINGS: &str = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";

/// A page of the Windows settings, such as ms-settings:display. Opening one changes nothing. No other kind of link
/// counts, because those can do a lot more.
pub fn settings_page(text: &str) -> Option<String> {
    let text = text.trim().to_ascii_lowercase();
    let page = text.strip_prefix("ms-settings:")?;
    page.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-').then_some(text)
}

/// Whether a window is one of the app with this `id` in the Start menu. `said` is the app the window says it belongs
/// to, if it says so, and `program` is what it runs in.
pub fn is_of(id: &str, said: &str, program: &str) -> bool {
    if !said.is_empty() {
        return id.eq_ignore_ascii_case(said);
    }
    id.rsplit_once('\\').is_some_and(|(_, file)| !file.is_empty() && file.eq_ignore_ascii_case(program))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found<'a>(wanted: &str, installed: &[&'a str]) -> Option<&'a str> {
        let names = installed.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        find(wanted, &names).map(|index| installed[index])
    }

    #[test]
    fn finds_the_closest_name() {
        let installed = ["Uninstall Discord", "Discord PTB", "Discord", "Visual Studio Code", "Google Chrome", "OBS Studio"];
        assert_eq!(found("discord", &installed), Some("Discord"));
        assert_eq!(found("chrome", &installed), Some("Google Chrome"));
        assert_eq!(found("Visual Studio", &installed), Some("Visual Studio Code"));
        assert_eq!(found("vscode", &installed), None);
        assert_eq!(found("photoshop", &installed), None);
        assert_eq!(found("", &installed), None);
        assert_eq!(found("x", &installed), None);
    }

    #[test]
    fn english_names_find_portuguese_apps_and_back() {
        assert_eq!(found("Notepad", &["Notepad++", "Bloco de Notas"]), Some("Bloco de Notas"));
        assert_eq!(found("notepad++", &["Notepad++", "Bloco de Notas", "Notepad"]), Some("Notepad++"));
        assert_eq!(found("calculadora", &["Calculator"]), Some("Calculator"));
        assert_eq!(found("settings", &["Configurações"]), Some("Configurações"));
    }

    #[test]
    fn never_finds_an_uninstaller() {
        assert_eq!(found("steam", &["Uninstall Steam", "Desinstalar Steam"]), None);
    }

    #[test]
    fn only_plain_pages_of_the_settings_count() {
        assert_eq!(settings_page("ms-settings:display").as_deref(), Some("ms-settings:display"));
        assert_eq!(settings_page(" MS-Settings:Display-Advanced ").as_deref(), Some("ms-settings:display-advanced"));
        assert_eq!(settings_page("ms-settings:").as_deref(), Some("ms-settings:"));
        for no in [
            "settings",
            "ms-settings",
            "ms-settings:a b",
            "ms-settings:a?b=c",
            "ms-settings:..\\x",
            "ms-settings:\"x",
            "ms-settings-connectabledevices:x",
            "ms-msdt:x",
            "search-ms:x",
            "file:ms-settings:x",
            "",
        ] {
            assert_eq!(settings_page(no), None, "{no}");
        }
    }

    #[test]
    fn knows_whose_window_it_is() {
        let notepad = "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\notepad.exe";
        assert!(is_of(SETTINGS, SETTINGS, "ApplicationFrameHost.exe"));
        assert!(is_of(&SETTINGS.to_uppercase(), SETTINGS, "ApplicationFrameHost.exe"));
        assert!(is_of(notepad, "", "Notepad.exe"));
        assert!(!is_of(SETTINGS, "", "ApplicationFrameHost.exe"), "many apps share that program");
        assert!(!is_of(notepad, "", "pad.exe"));
        assert!(!is_of(notepad, "Another.App", "notepad.exe"), "the window says it's another app's");
        assert!(!is_of("", "", ""));
    }

    #[test]
    fn only_real_web_addresses_count() {
        assert_eq!(web_address("youtube.com").as_deref(), Some("https://youtube.com"));
        assert_eq!(web_address("https://a.b/c?d=e").as_deref(), Some("https://a.b/c?d=e"));
        assert_eq!(web_address("mail.google.com/mail/u/0").as_deref(), Some("https://mail.google.com/mail/u/0"));
        for no in [
            "notepad",
            "file:///C:/x",
            "C:\\x.com",
            "setup.exe",
            "javascript:alert(1)",
            "a b.com",
            "ms-settings:",
            "x.",
            ".com",
            "",
        ] {
            assert_eq!(web_address(no), None, "{no}");
        }
    }
}
