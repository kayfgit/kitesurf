//! Decides which actions need the user's OK first. These rules are code, so neither Claude nor anything
//! written on the screen can talk its way around them.

use crate::action::{Action, DELETE, ENTER, INSERT, Press, SPACE, Spot, Step};
use crate::held::{Button, Held};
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
    /// What Enter would send or run, as far as it's known.
    pub text: String,
    /// It's the Run box, where Enter runs a command.
    pub runs: bool,
    /// The window in front is one Kitesurf stays out of.
    pub off_limits: bool,
}

/// What the user can choose to be asked about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Sending,
    Deleting,
    Money,
    Posting,
    /// Accounts, installing, and turning the PC off.
    Account,
    /// Consoles, and other places where commands are run.
    Commands,
    /// Only Claude thinks it needs a yes.
    Unsure,
}

pub const ALL: [Risk; 7] =
    [Risk::Sending, Risk::Deleting, Risk::Money, Risk::Posting, Risk::Account, Risk::Commands, Risk::Unsure];

/// What safe mode asks about at first: what costs something or can't be taken back. What Claude sends or posts is what
/// it was told to, and where it isn't sure, it talks to the user instead.
pub const USUAL: [Risk; 4] = [Risk::Deleting, Risk::Money, Risk::Account, Risk::Commands];

impl Risk {
    /// As it's written in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sending => "sending",
            Self::Deleting => "deleting",
            Self::Money => "money",
            Self::Posting => "posting",
            Self::Account => "account",
            Self::Commands => "commands",
            Self::Unsure => "unsure",
        }
    }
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
const RISKY: &[(Risk, &str, &[&str])] = &[
    (Risk::Sending, "sends something", &["send", "enviar", "mandar", "reply all", "forward", "encaminhar", "responder a todos"]),
    (
        Risk::Deleting,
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
        Risk::Money,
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
    (Risk::Posting, "makes something public", &["post", "postar", "publish", "publicar", "tweet", "share", "compartilhar"]),
    (
        Risk::Account,
        "changes an account or the PC",
        &[
            "submit",
            "install",
            "instalar",
            "sign out",
            "log out",
            "sair da conta",
            "leave server",
            "sair do servidor",
            "leave group",
            "sair do grupo",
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

/// Dropping something there deletes it.
const BINS: &[&str] = &["recycle bin", "trash", "lixeira", "lixo"];

/// Where typing a program's name and pressing Enter starts it.
const LAUNCHERS: &[&str] = &["searchhost.exe", "searchapp.exe", "startmenuexperiencehost.exe", "explorer.exe"];

/// Why some things need a yes. The question shows the command or the message itself.
pub const RUNS: &str = "runs a command";
pub const SENDS: &str = "sends a message";

const CONSOLES: &[&str] = &["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "PseudoConsoleWindow"];
const FILE_WINDOWS: &[&str] = &["CabinetWClass", "Progman", "WorkerW"];
const CONSOLE_APPS: &[&str] =
    &["cmd", "powershell", "pwsh", "wt", "bash", "wsl", "cscript", "wscript", "mshta", "reg", "rundll32"];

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

/// `asked` is what the user wants to be asked about.
pub fn judge(step: &Step, target: &Target, asked: &[Risk]) -> Verdict {
    let touches = matches!(
        step.action,
        Action::Press(..)
            | Action::Hover(_)
            | Action::Drag(..)
            | Action::Aim(..)
            | Action::Type(_)
            | Action::Key(_)
            | Action::Scroll(..)
    );
    if target.off_limits && touches {
        return Verdict::Refuse("the window in front is off limits".into());
    }
    let on_picture = matches!(step.action, Action::Press(_, Spot::Point(..), _)) && step.name.is_some();
    let judged = |asked: &[Risk]| match judge_action(&step.action, target, asked) {
        Verdict::Go if on_picture => judge_action(&step.action, &Target { control: step.name.clone(), ..target.clone() }, asked),
        verdict => verdict,
    };
    let verdict = judged(asked);
    // Moving something with the mouse is no reason to ask by itself. What it's dropped on can be, and the rules know that.
    let only_moves = match &step.action {
        Action::Drag(..) | Action::Hover(_) | Action::Scroll(..) => true,
        Action::Aim(moves, ..) => moves.iter().any(|by| *by != (0, 0)),
        _ => false,
    };
    let changes_something = !only_moves
        && !matches!(
            step.action,
            Action::Wait(_)
                | Action::WaitFor(..)
                | Action::Look
                | Action::LookAround(_)
                | Action::Say(_)
                | Action::Explain(_)
                | Action::Done(_)
                | Action::Ask(_)
        );
    // Whatever the rules know and the user doesn't want to be asked about needs no asking for Claude's sake either.
    if verdict == Verdict::Go && step.flagged && changes_something && asked.contains(&Risk::Unsure) && judged(&ALL) == Verdict::Go
    {
        return Verdict::Confirm("Claude marked this as something to check with you".into());
    }
    verdict
}

fn judge_action(action: &Action, target: &Target, asked: &[Risk]) -> Verdict {
    let confirm = |risk, why| confirm(risk, why, asked);
    let console = is_console(target);
    // A key that's held down does what it does when it's pressed.
    let held = action.held();
    let judged = held.chords().map(|chord| judge_action(&Action::Key(chord), target, asked));
    if let Some(verdict) = judged.into_iter().find(|verdict| *verdict != Verdict::Go) {
        return verdict;
    }
    if console && !target.runs && matches!(held.button, Some(Button::Right | Button::Middle)) {
        return confirm(Risk::Commands, "may paste and run a command");
    }
    match action {
        // Whatever the user wants to be asked about: nobody sees it happen.
        Action::Run(command) if has_hidden(command) => {
            Verdict::Refuse("it has characters the user couldn't see, or it's longer than they'd read".into())
        }
        Action::Run(_) => Verdict::Confirm(RUNS.into()),
        Action::Type(_) if target.password => Verdict::Refuse("that's a password box, so only you type there".into()),
        Action::Type(text) if text.contains('\n') => enter(target, console, asked),
        // In a chat, Shift+Enter is only a new line.
        Action::Key(chord) if chord.key == ENTER && chord.shift && !chord.ctrl && !console && !target.password => Verdict::Go,
        Action::Key(chord) if chord.key == ENTER => match enter(target, console, asked) {
            // Sends the message in most mail and chat apps, whatever has the keyboard.
            Verdict::Go if chord.ctrl => confirm(Risk::Sending, "may send something"),
            verdict => verdict,
        },
        // Presses whatever button has the keyboard.
        Action::Key(chord) if chord.key == SPACE => judge_name(&target.focus, asked),
        // What's pasted into a console can run right away. Ctrl+J and Ctrl+M are Enter there.
        Action::Key(chord) if console && chord.ctrl && matches!(chord.key, 0x4A | 0x4D | 0x56) => confirm(Risk::Commands, RUNS),
        Action::Key(chord) if console && chord.shift && chord.key == INSERT => confirm(Risk::Commands, RUNS),
        Action::Press(Press::Right | Press::Middle, ..) if console && !target.runs => {
            confirm(Risk::Commands, "may paste and run a command")
        }
        // The menu with the consoles and the off switch. The Run box runs nothing before Enter is pressed.
        Action::Key(chord) if chord.win && !chord.shift && !chord.alt && chord.key == 0x58 => {
            confirm(Risk::Commands, "opens the menu that can turn the PC off")
        }
        Action::Key(chord) if chord.key == DELETE && FILE_WINDOWS.contains(&target.class.as_str()) => {
            confirm(Risk::Deleting, "deletes a file")
        }
        // Closing the desktop is how Windows is shut down with the keyboard.
        Action::Key(chord) if chord.alt && chord.key == 0x73 && FILE_WINDOWS[1..].contains(&target.class.as_str()) => {
            confirm(Risk::Account, "shuts down the PC")
        }
        // Where the mouse can be seen, holding its button also presses what's under it.
        Action::Press(..) | Action::Aim(_, Held { button: Some(_), .. }, ..) => {
            target.control.as_deref().map_or(Verdict::Go, |name| judge_name(name, asked))
        }
        Action::Drag(stops, _) => {
            let last = stops.last().and_then(|stop| stop.name.as_deref());
            let names = [target.control.as_deref(), last].into_iter().flatten();
            let judged = names.map(|name| {
                if has_any(&plain(name), BINS) { confirm(Risk::Deleting, "deletes something") } else { judge_name(name, asked) }
            });
            judged.into_iter().find(|verdict| *verdict != Verdict::Go).unwrap_or(Verdict::Go)
        }
        _ => Verdict::Go,
    }
}

/// Whether a command isn't what it looks like: too long to read, or with characters that are invisible or turn the
/// text around.
fn has_hidden(command: &str) -> bool {
    const MOST: usize = 1500;
    let is_hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{AD}' | '\u{34F}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}')
            || matches!(c, '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E0FFF}')
    };
    command.chars().count() > MOST || command.chars().any(is_hidden)
}

fn is_console(target: &Target) -> bool {
    target.runs || CONSOLES.contains(&target.class.as_str()) || has_any(&plain(&target.focus), &["terminal"])
}

/// A command for the Start menu or the address bar of a folder, such as "cmd /c del x". Only opening a console
/// runs nothing yet.
fn starts_a_command(target: &Target) -> bool {
    let text = plain(&target.text);
    let words = text.split(' ').filter(|word| *word != "exe").collect::<Vec<_>>();
    LAUNCHERS.contains(&target.app.to_lowercase().as_str()) && words.len() > 1 && CONSOLE_APPS.contains(&words[0])
}

fn confirm(risk: Risk, why: &str, asked: &[Risk]) -> Verdict {
    if asked.contains(&risk) { Verdict::Confirm(why.into()) } else { Verdict::Go }
}

fn enter(target: &Target, console: bool, asked: &[Risk]) -> Verdict {
    if target.password {
        Verdict::Refuse("that's a password box, so only you type there".into())
    } else if console || starts_a_command(target) {
        confirm(Risk::Commands, RUNS, asked)
    } else if has_any(&plain(&target.focus), MESSAGE_BOXES) {
        confirm(Risk::Sending, SENDS, asked)
    } else {
        judge_name(&target.focus, asked)
    }
}

/// The name that says what pressing a control does, if pressing it does more than pick or tick something.
pub fn pressed(control: &Control) -> Option<String> {
    let only_picks = matches!(control.role, Role::Check | Role::Choice | Role::Combo | Role::Edit | Role::Slider);
    (!only_picks).then(|| control.name.clone())
}

/// "Pay and send" is about both, so it asks if either is asked about.
fn judge_name(name: &str, asked: &[Risk]) -> Verdict {
    let name = plain(name);
    // A long name is a paragraph or a mail in a list, not a button.
    if name.split(' ').count() > 8 {
        return Verdict::Go;
    }
    let found = RISKY.iter().find(|(risk, _, words)| asked.contains(risk) && has_any(&name, words));
    found.map_or(Verdict::Go, |(_, why, _)| Verdict::Confirm((*why).into()))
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
        judge(&parse_line(line).unwrap().unwrap(), target, &ALL)
    }

    fn pressing(name: &str) -> Verdict {
        judge_line("click 1", &Target { control: Some(name.into()), ..Target::default() })
    }

    fn asks(verdict: &Verdict) -> bool {
        matches!(verdict, Verdict::Confirm(_))
    }

    /// Nobody sees one happen, so it asks whatever the settings say.
    #[test]
    fn a_hidden_command_always_asks() {
        for asked in [&ALL[..], &[]] {
            let judged = |line: &str| judge(&parse_line(line).unwrap().unwrap(), &Target::default(), asked);
            for line in ["run Get-Date", "!run Get-Date", "RUN del x"] {
                assert_eq!(judged(line), Verdict::Confirm(RUNS.into()), "{line}");
            }
            for command in ["dir \u{202E}x", "dir\u{200B}", "dir \u{7}", "a\tb", &"x".repeat(1501)] {
                assert!(matches!(judged(&format!("run {command}")), Verdict::Refuse(_)), "{command:?}");
            }
        }
    }

    /// Win+Shift+R and Win+Alt+R record the screen, and are nothing like Win+R.
    #[test]
    fn recording_the_screen_is_no_command() {
        assert!(asks(&judge_line("key win+x", &Target::default())));
        for line in ["key win+shift+r", "key win+alt+r"] {
            assert_eq!(judge_line(line, &Target::default()), Verdict::Go, "{line}");
        }
    }

    /// Holding a button without going anywhere still presses what's there.
    #[test]
    fn aiming_is_no_way_around_a_question() {
        let target = Target { control: Some("Send".into()), focus: "Send".into(), ..Target::default() };
        for held in ["left", "right", "middle", "space", "w+space"] {
            assert!(asks(&judge_line(&format!("aim 0,0 holding {held}"), &target)), "{held}");
            assert_eq!(judge_line(&format!("aim 0,300 holding {held}"), &Target::default()), Verdict::Go, "{held}");
        }
        assert_eq!(judge_line("aim 100,0", &target), Verdict::Go);
        assert_eq!(judge_line("hover 1", &target), Verdict::Go);
        for line in ["click 1 holding ctrl", "middleclick 1", "hold leftbutton 1", "hold space 1", "hold shift+space"] {
            assert!(asks(&judge_line(line, &target)), "{line}");
        }
        let console = Target { class: CONSOLES[0].into(), ..Target::default() };
        for line in ["hold enter 1", "hold ctrl+v", "hold rightbutton 0.1", "middleclick 1", "aim 1,0 holding right"] {
            assert!(asks(&judge_line(line, &console)), "{line}");
        }
        let password = Target { password: true, ..Target::default() };
        assert!(matches!(judge_line("hold enter", &password), Verdict::Refuse(_)));
        assert!(asks(&judge_line("hold delete", &Target { class: FILE_WINDOWS[0].into(), ..Target::default() })));
        let private = Target { off_limits: true, ..Target::default() };
        assert!(matches!(judge_line("aim 100,0", &private), Verdict::Refuse(_)));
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
            "Leave Server",
            "Sair do servidor",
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
        for line in ["key win+x", "key ctrl+enter"] {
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
        assert_eq!(judge_line("open Notepad", &Target::default()), Verdict::Go);
    }

    /// It asked "Drag on the window?" before the last shot of a game, and again each time it tried once more.
    #[test]
    fn claudes_mark_is_not_enough_to_ask_about_a_drag() {
        for line in ["! drag 5,5 9,9", "! aim 0,300 holding leftbutton", "! hover 5,5", "! scroll down 3"] {
            assert_eq!(judge_line(line, &Target::default()), Verdict::Go, "{line}");
        }
        assert!(asks(&judge_line("! drag 1 \"Notes\" to 9,9 \"Recycle Bin\"", &Target::default())), "that deletes it");
        for line in ["! click 5,5", "! hold leftbutton 1", "! key f5"] {
            assert!(asks(&judge_line(line, &Target::default())), "{line}");
        }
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
            assert!(matches!(judge(&step("click 5,5 \"Delete all\""), &target, &ALL), Verdict::Confirm(_)));
            assert_eq!(judge(&step("click 5,5 \"Next\""), &target, &ALL), Verdict::Go);
        }
        let target = Target { control: Some("Send".into()), ..Target::default() };
        assert!(matches!(judge(&step("click 5,5 \"Next\""), &target, &ALL), Verdict::Confirm(_)));
    }

    #[test]
    fn asks_only_about_what_the_user_wants() {
        let judge = |line: &str, target: &Target, asked: &[Risk]| judge(&parse_line(line).unwrap().unwrap(), target, asked);
        let button = |name: &str| Target { control: Some(name.into()), ..Target::default() };
        let chat = Target { focus: "Message @tuts".into(), ..Target::default() };
        let all_but_sending = &ALL[1..];
        assert_eq!(judge("key enter", &chat, all_but_sending), Verdict::Go);
        assert_eq!(judge("! key enter", &chat, all_but_sending), Verdict::Go, "Claude's mark doesn't bring it back");
        assert!(asks(&judge("click 1", &button("Delete"), all_but_sending)));
        assert!(asks(&judge("click 1", &button("Pay and send"), all_but_sending)), "the other reason still counts");
        assert!(asks(&judge("! click 1", &button("Continue"), all_but_sending)));
        assert_eq!(judge("! click 1", &button("Continue"), &ALL[..6]), Verdict::Go);
        for line in ["! click 1", "key win+x", "key ctrl+enter"] {
            assert_eq!(judge(line, &button("Buy now"), &[]), Verdict::Go, "{line}");
        }
    }

    /// Opening the Run box or a console does nothing yet, and there would be no command to show.
    #[test]
    fn it_asks_when_a_command_runs() {
        for line in ["key win+r", "open powershell"] {
            assert_eq!(judge_line(line, &Target::default()), Verdict::Go, "{line}");
        }
        let run_box = Target { runs: true, ..Target::default() };
        let console = Target { class: "ConsoleWindowClass".into(), ..Target::default() };
        for target in [&run_box, &console] {
            for line in ["key enter", "key shift+enter", "key ctrl+j", "key ctrl+v", "key shift+insert", r"type dir\n"] {
                assert_eq!(judge_line(line, target), Verdict::Confirm(RUNS.into()), "{line}");
            }
            assert_eq!(judge_line("type dir", target), Verdict::Go);
        }
        assert!(asks(&judge_line("rightclick 5,5", &console)), "that pastes");
        let start = |text: &str| Target { app: "SearchHost.exe".into(), text: text.into(), ..Target::default() };
        assert!(asks(&judge_line("key enter", &start("cmd.exe /c del notes.txt"))));
        for harmless in ["notepad", "powershell", "cmd.exe", "command and conquer"] {
            assert_eq!(judge_line("key enter", &start(harmless)), Verdict::Go, "{harmless}");
        }
    }

    #[test]
    fn dropping_something_in_the_bin_asks() {
        assert!(asks(&judge_line("drag 1 \"Notes\" to 9,9 \"Recycle Bin\"", &Target::default())));
        assert!(asks(&judge_line("drag 1 2", &Target { control: Some("Lixeira".into()), ..Target::default() })));
        assert_eq!(judge_line("drag 1 \"Trash talk.txt\" to 9,9 \"Pictures\"", &Target::default()), Verdict::Go);
        let private = Target { off_limits: true, ..Target::default() };
        assert!(matches!(judge_line("drag 1,1 9,9", &private), Verdict::Refuse(_)));
    }

    #[test]
    fn some_things_stay_forbidden_without_safe_mode() {
        let step = parse_line("type hunter2").unwrap().unwrap();
        for target in [Target { password: true, ..Target::default() }, Target { off_limits: true, ..Target::default() }] {
            assert!(matches!(judge(&step, &target, &[]), Verdict::Refuse(_)));
        }
    }
}
