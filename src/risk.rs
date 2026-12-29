//! Decides which actions need the user's OK first. These rules are code, so neither Claude nor anything
//! written on the screen can talk its way around them.

use crate::action::{Action, DELETE, ENTER, SPACE, Spot, Step};
use crate::screen::{Control, Role};

/// What an action is about to touch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// The name of the control being pressed, if it's one from the list.
    pub control: Option<String>,
    /// The program in front, such as "chrome.exe".
    pub app: String,
    /// The window's class, which tells consoles and file windows apart.
    pub class: String,
    /// The name of whatever has the keyboard.
    pub focus: String,
    pub password: bool,
    /// The window in front is one Kitesurf stays out of.
    pub off_limits: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Go,
    /// Needs a yes; the text says why.
    Confirm(String),
    /// Never, whatever the user or Claude says.
    Refuse(String),
}

/// Words on a button that make it one to ask about, in English and Portuguese, without accents.
const RISKY: &[(&str, &[&str])] = &[
    ("sends something", &["send", "enviar", "mandar", "reply all", "forward", "encaminhar", "responder a todos"]),
    (
        "deletes something",
        &[
            "delete",
            "deletar",
            "excluir",
            "apagar",
            "remove",
            "remover",
            "erase",
            "discard",
            "descartar",
            "empty recycle bin",
            "esvaziar lixeira",
            "format",
            "formatar",
            "uninstall",
            "desinstalar",
            "reset",
            "redefinir",
        ],
    ),
    (
        "spends or moves money",
        &[
            "buy",
            "comprar",
            "pay",
            "pagar",
            "purchase",
            "checkout",
            "place order",
            "finalizar compra",
            "finalizar pedido",
            "fazer pedido",
            "subscribe",
            "assinar",
            "transfer",
            "transferir",
            "pix",
            "donate",
            "doar",
        ],
    ),
    ("makes something public", &["post", "postar", "publish", "publicar", "tweet", "share", "compartilhar"]),
    (
        "changes an account or the PC",
        &[
            "submit",
            "install",
            "instalar",
            "sign out",
            "log out",
            "sair da conta",
            "shut down",
            "desligar",
            "restart",
            "reiniciar",
            "accept all",
            "aceitar tudo",
            "i agree",
            "concordo",
        ],
    ),
];

/// Boxes where Enter sends what was typed.
const MESSAGE_BOXES: &[&str] =
    &["message", "mensagem", "chat", "conversar", "comment", "comentario", "comentar", "reply", "responder", "resposta"];

const CONSOLES: &[&str] = &["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "PseudoConsoleWindow"];
const FILE_WINDOWS: &[&str] = &["CabinetWClass", "Progman", "WorkerW"];
const CONSOLE_APPS: &[&str] = &["cmd", "powershell", "pwsh", "terminal", "command prompt", "prompt de comando", "wt", "bash"];

/// Windows whose contents Claude never sees and never touches.
const OFF_LIMITS: &[&str] = &[
    "bitwarden.exe",
    "1password.exe",
    "keepass.exe",
    "keepassxc.exe",
    "lastpass.exe",
    "dashlane.exe",
    "credentialuibroker.exe",
    "consent.exe",
    "logonui.exe",
];

pub fn off_limits(app: &str, extra: &[String]) -> bool {
    let is = |blocked: &str| {
        let blocked = blocked.trim().to_lowercase();
        let app = app.to_lowercase();
        !blocked.is_empty() && (app == blocked || app.strip_suffix(".exe") == Some(&blocked))
    };
    OFF_LIMITS.iter().any(|blocked| is(blocked)) || extra.iter().any(|blocked| is(blocked))
}

pub fn judge(step: &Step, target: &Target) -> Verdict {
    let touches = matches!(step.action, Action::Press(..) | Action::Type(_) | Action::Key(_) | Action::Scroll(..));
    if target.off_limits && touches {
        return Verdict::Refuse("the window in front is off limits".into());
    }
    let mut verdict = judge_action(&step.action, target);
    if verdict == Verdict::Go && matches!(step.action, Action::Press(_, Spot::Point(..))) && step.name.is_some() {
        verdict = judge_action(&step.action, &Target { control: step.name.clone(), ..target.clone() });
    }
    let changes_something = !matches!(step.action, Action::Wait(_) | Action::Look | Action::Done(_) | Action::Ask(_));
    if verdict == Verdict::Go && step.flagged && changes_something {
        return Verdict::Confirm("Claude marked this as something to check with you".into());
    }
    verdict
}

fn judge_action(action: &Action, target: &Target) -> Verdict {
    let console = CONSOLES.contains(&target.class.as_str());
    match action {
        Action::Type(_) if target.password => Verdict::Refuse("that's a password box, so only you type there".into()),
        Action::Type(text) if text.contains('\n') => enter(target, console),
        // In a chat, Shift+Enter is only a new line.
        Action::Key(chord) if chord.key == ENTER && chord.shift && !chord.ctrl && !console && !target.password => Verdict::Go,
        Action::Key(chord) if chord.key == ENTER => match enter(target, console) {
            // Sends the message in most mail and chat apps, whatever has the keyboard.
            Verdict::Go if chord.ctrl => Verdict::Confirm("may send something".into()),
            verdict => verdict,
        },
        // Presses whatever button has the keyboard.
        Action::Key(chord) if chord.key == SPACE => {
            risky_name(&target.focus).map_or(Verdict::Go, |why| Verdict::Confirm(why.into()))
        }
        // The Run box and the menu with the consoles and the off switch.
        Action::Key(chord) if chord.win && matches!(chord.key, 0x52 | 0x58) => {
            Verdict::Confirm("opens a place to run commands".into())
        }
        Action::Key(chord) if chord.key == DELETE && FILE_WINDOWS.contains(&target.class.as_str()) => {
            Verdict::Confirm("deletes a file".into())
        }
        // Closing the desktop is how Windows is shut down with the keyboard.
        Action::Key(chord) if chord.alt && chord.key == 0x73 && FILE_WINDOWS[1..].contains(&target.class.as_str()) => {
            Verdict::Confirm("shuts down the PC".into())
        }
        Action::Press(..) => match target.control.as_deref().and_then(risky_name) {
            Some(reason) => Verdict::Confirm(reason.into()),
            None => Verdict::Go,
        },
        Action::Open(name) if CONSOLE_APPS.contains(&plain(name).as_str()) => {
            Verdict::Confirm("opens a console, which can change anything on the PC".into())
        }
        _ => Verdict::Go,
    }
}

fn enter(target: &Target, console: bool) -> Verdict {
    if target.password {
        Verdict::Refuse("that's a password box, so only you type there".into())
    } else if console || has_any(&plain(&target.focus), &["terminal"]) {
        Verdict::Confirm("runs a command".into())
    } else if has_any(&plain(&target.focus), MESSAGE_BOXES) {
        Verdict::Confirm("sends a message".into())
    } else {
        risky_name(&target.focus).map_or(Verdict::Go, |why| Verdict::Confirm(why.into()))
    }
}

/// The name that says what pressing a control does, if pressing it does more than pick or tick something.
pub fn pressed(control: &Control) -> Option<String> {
    let only_picks = matches!(control.role, Role::Check | Role::Choice | Role::Combo | Role::Edit | Role::Slider);
    (!only_picks).then(|| control.name.clone())
}

fn risky_name(name: &str) -> Option<&'static str> {
    let name = plain(name);
    // A long name is a paragraph or a mail in a list, not a button.
    if name.split(' ').count() > 8 {
        return None;
    }
    RISKY.iter().find(|(_, words)| has_any(&name, words)).map(|(reason, _)| *reason)
}

/// Whether one of these words or phrases is in the text, as whole words. The text has to be `plain`.
fn has_any(text: &str, phrases: &[&str]) -> bool {
    let padded = format!(" {text} ");
    phrases.iter().any(|phrase| padded.contains(&format!(" {phrase} ")))
}

/// Lowercase, without accents, and with one space between words.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            other => other,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::parse_line;

    fn judge_line(line: &str, target: &Target) -> Verdict {
        judge(&parse_line(line).unwrap().unwrap(), target)
    }

    fn pressing(name: &str) -> Verdict {
        judge_line("click 1", &Target { control: Some(name.into()), ..Target::default() })
    }

    fn asks(verdict: &Verdict) -> bool {
        matches!(verdict, Verdict::Confirm(_))
    }

    /// Ticking "Send me a copy" sends nothing, and neither does clicking a box to write in.
    #[test]
    fn only_controls_that_do_something_are_risky() {
        let control = |role| Control { role, name: "Send me a copy".into(), ..Control::default() };
        for role in [Role::Check, Role::Choice, Role::Combo, Role::Edit, Role::Slider] {
            assert_eq!(pressed(&control(role)), None, "{role:?}");
        }
        for role in [Role::Button, Role::Link, Role::Menu, Role::Item, Role::Tab, Role::Text] {
            assert_eq!(pressed(&control(role)).as_deref(), Some("Send me a copy"), "{role:?}");
        }
    }

    #[test]
    fn risky_buttons_ask_in_both_languages() {
        for name in [
            "Send",
            "Enviar",
            "Send (Ctrl+Enter)",
            "Delete",
            "Excluir",
            "Excluir permanentemente",
            "Buy now",
            "Finalizar compra",
            "Pagar R$ 20,00",
            "Publish",
            "Publicar",
            "Uninstall",
            "Desinstalar",
            "Transferir",
            "Pix",
            "SUBMIT",
            "Sign out",
        ] {
            assert!(asks(&pressing(name)), "{name}");
        }
    }

    #[test]
    fn everyday_buttons_do_not_ask() {
        for name in [
            "Save",
            "Salvar",
            "Cancel",
            "OK",
            "Search",
            "Sender",
            "Posture",
            "Payment history",
            "Settings",
            "Formatting",
            "Sharepoint",
            "Compartimento",
            "",
            "Your order was sent to delete by a friend who will send the rest next week",
        ] {
            assert_eq!(pressing(name), Verdict::Go, "{name}");
        }
    }

    #[test]
    fn enter_asks_where_it_sends_or_runs() {
        let chat = Target { focus: "Message @maria".into(), ..Target::default() };
        let conversar = Target { focus: "Conversar em #geral".into(), ..Target::default() };
        let console = Target { class: "CASCADIA_HOSTING_WINDOW_CLASS".into(), ..Target::default() };
        let search = Target { focus: "Address and search bar".into(), app: "chrome.exe".into(), ..Target::default() };
        for target in [&chat, &conversar, &console] {
            assert!(asks(&judge_line("key enter", target)), "{target:?}");
            assert!(asks(&judge_line("key ctrl+enter", target)), "{target:?}");
            assert!(asks(&judge_line(r"type hello\n", target)), "{target:?}");
            assert_eq!(judge_line("type hello", target), Verdict::Go, "{target:?}");
        }
        assert_eq!(judge_line("key enter", &search), Verdict::Go);
    }

    #[test]
    fn the_keyboard_is_no_way_around_the_rules() {
        let anywhere = Target::default();
        for line in ["key win+r", "key win+x", "key ctrl+enter"] {
            assert!(asks(&judge_line(line, &anywhere)), "{line}");
        }
        let on_send = Target { focus: "Enviar".into(), ..Target::default() };
        assert!(asks(&judge_line("key enter", &on_send)));
        assert!(asks(&judge_line("key space", &on_send)));
        let editor = Target { focus: "Terminal 1, powershell".into(), app: "Code.exe".into(), ..Target::default() };
        assert!(asks(&judge_line("key enter", &editor)));
        // A new line in a chat, which sends nothing.
        let chat = Target { focus: "Message @maria".into(), ..Target::default() };
        assert_eq!(judge_line("key shift+enter", &chat), Verdict::Go);
        assert_eq!(judge_line("key space", &chat), Verdict::Go);
    }

    #[test]
    fn passwords_are_refused_even_with_the_users_ok() {
        let target = Target { password: true, focus: "Password".into(), ..Target::default() };
        for line in ["type hunter2", "! type hunter2", r"type hunter2\n"] {
            assert!(matches!(judge_line(line, &target), Verdict::Refuse(_)), "{line}");
        }
    }

    #[test]
    fn deleting_asks_in_file_windows_only() {
        let explorer = Target { class: "CabinetWClass".into(), ..Target::default() };
        assert!(asks(&judge_line("key delete", &explorer)));
        assert!(asks(&judge_line("key shift+delete", &explorer)));
        assert_eq!(judge_line("key delete", &Target::default()), Verdict::Go);
    }

    #[test]
    fn claude_can_ask_for_more_checks_but_not_fewer() {
        assert!(asks(&judge_line("! click 1", &Target { control: Some("Continue".into()), ..Target::default() })));
        assert_eq!(judge_line("! done all set", &Target::default()), Verdict::Go);
        assert!(asks(&judge_line("open PowerShell", &Target::default())));
        assert_eq!(judge_line("open Notepad", &Target::default()), Verdict::Go);
    }

    #[test]
    fn password_managers_and_the_users_own_list_are_off_limits() {
        assert!(off_limits("Bitwarden.exe", &[]));
        assert!(off_limits("bank.exe", &["Bank".into()]));
        assert!(!off_limits("notepad.exe", &["bank".into(), " ".into()]));
    }

    /// The list may only know the page or the drawing area under a point.
    #[test]
    fn on_a_picture_claudes_name_counts_as_well_as_the_lists() {
        let step = |line: &str| crate::action::parse_line(line).unwrap().unwrap();
        for listed in [None, Some("Canvas".to_owned())] {
            let target = Target { control: listed, ..Target::default() };
            assert!(matches!(judge(&step("click 5,5 \"Delete all\""), &target), Verdict::Confirm(_)));
            assert_eq!(judge(&step("click 5,5 \"Next\""), &target), Verdict::Go);
        }
        let target = Target { control: Some("Send".into()), ..Target::default() };
        assert!(matches!(judge(&step("click 5,5 \"Next\""), &target), Verdict::Confirm(_)));
    }
}
