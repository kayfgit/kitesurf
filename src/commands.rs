//! What can be typed into the box besides requests. These open right away, without asking Claude.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    History,
    Notes,
    Settings,
}

/// Each with what's typed and what it does.
pub const ALL: [(Command, &str, &str); 3] = [
    (Command::History, "/history", "What you asked for, and what Kitesurf did and said"),
    (Command::Notes, "/notes", "What Kitesurf found out about your apps and games"),
    (Command::Settings, "/settings", "Everything you can change"),
];

/// The commands that start with what's typed so far. None for anything that can only be a request.
pub fn starting_with(typed: &str) -> Vec<(Command, &'static str, &'static str)> {
    let typed = typed.trim().to_lowercase();
    ALL.into_iter().filter(|(_, name, _)| typed.starts_with('/') && name.starts_with(&typed)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_letters_are_enough() {
        let found = |typed: &str| starting_with(typed).into_iter().map(|(command, ..)| command).collect::<Vec<_>>();
        assert_eq!(found("/"), [Command::History, Command::Notes, Command::Settings]);
        for typed in ["/history", " /History ", "/h", "/hist"] {
            assert_eq!(found(typed), [Command::History], "{typed}");
        }
        assert_eq!(found("/n"), [Command::Notes]);
        assert_eq!(found("/settings"), [Command::Settings]);
    }

    #[test]
    fn everything_else_is_a_request() {
        for typed in ["", "history", "h", "/history of rome", "/ban Bob", "open /settings", "//"] {
            assert!(starting_with(typed).is_empty(), "{typed}");
        }
    }
}
