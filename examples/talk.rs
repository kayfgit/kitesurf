//! Tries requests that leave something open, in a made-up chat app: does Claude ask, and does it understand the
//! answer? `cargo run --release --example talk -- "go on my profile and change my nickname" "Kite"`. What comes
//! after a question is the answer to it. `--desktop` starts with no window open, and `--restart` before a
//! request restarts Claude Code, as when the user took a while, and `--close` does what closing Kitesurf does.
//! Claude then only knows what's in the memory, or nothing with `--no-memory`. `--unsafe` turns safe mode off.
//! It never touches the real screen.

#[cfg(windows)]
fn main() {
    use kitesurf::action::{Action, Spot};
    use kitesurf::brain::{Brain, ClaudeCode, Event, Launch, find_claude};
    use kitesurf::memory::{self, Task};
    use kitesurf::risk::{Target, pressed};
    use kitesurf::runner::{Check, Desk, Person, Runner};
    use kitesurf::screen::{Control, Observation, Picture, Rect, Role};
    use kitesurf::settings::Settings;
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, PartialEq)]
    enum Page {
        Desktop,
        Channel,
        Server,
        Settings,
        Account,
        Server2,
    }

    struct Chat {
        page: Page,
        /// The name everywhere, and the one only used on the server.
        names: [String; 2],
        typed: String,
        sent: Vec<String>,
        /// The box that has the keyboard, and whether all of its text is selected.
        focus: String,
        selected: bool,
        /// What was typed into the Run box, while it's open.
        run_box: Option<String>,
        ran: Vec<String>,
    }

    impl Chat {
        fn controls(&self) -> Vec<(Role, String, String)> {
            let mut out = Vec::new();
            let mut add = |role, name: &str, value: &str| out.push((role, name.to_owned(), value.to_owned()));
            match self.page {
                Page::Desktop => {}
                Page::Channel | Page::Server => {
                    add(Role::Item, "Direct Messages", "");
                    add(Role::Item, "Wind Club", "");
                    add(Role::Button, "Wind Club, server actions", "");
                    if self.page == Page::Server {
                        add(Role::Menu, "Invite People", "");
                        add(Role::Menu, "Edit Server Profile", "");
                        add(Role::Menu, "Leave Server", "");
                    }
                    add(Role::Link, "general (text channel)", "");
                    add(Role::Link, "events (text channel)", "");
                    add(Role::Text, "Maria: who's going on Saturday?", "");
                    add(Role::Edit, "Message #general", &self.typed);
                    add(Role::Button, &format!("{}, Online", self.names[0]), "");
                    add(Role::Button, "Mute", "");
                    add(Role::Button, "User Settings", "");
                }
                Page::Settings => {
                    for name in ["My Account", "Profiles", "Privacy & Safety", "Notifications", "Log Out"] {
                        add(Role::Tab, name, "");
                    }
                    add(Role::Text, &format!("Display Name: {}", self.names[0]), "");
                    add(Role::Button, "Edit Display Name", "");
                    add(Role::Text, "Username: zara.wind", "");
                    add(Role::Button, "Edit Username", "");
                    add(Role::Button, "Close", "");
                }
                Page::Account | Page::Server2 => {
                    let server = self.page == Page::Server2;
                    let name = if server { "Server Nickname" } else { "Display Name" };
                    add(Role::Edit, name, &self.typed);
                    add(Role::Button, "Cancel", "");
                    add(Role::Button, "Save Changes", "");
                }
            }
            out
        }

        fn click(&mut self, name: &str) {
            let start = |chat: &mut Self, page, focus: &str, typed: String| {
                (chat.page, chat.focus, chat.typed, chat.selected) = (page, focus.into(), typed, false);
            };
            let names = self.names.clone();
            match (self.page, name) {
                (Page::Channel, "Wind Club, server actions") => self.page = Page::Server,
                (Page::Server, "Edit Server Profile") => {
                    start(self, Page::Server2, "Server Nickname", names[1].clone());
                }
                (Page::Channel | Page::Server, "User Settings") => self.page = Page::Settings,
                (Page::Channel | Page::Server, name) if name.ends_with(", Online") => self.page = Page::Settings,
                (Page::Settings, "Edit Display Name") => {
                    start(self, Page::Account, "Display Name", names[0].clone());
                }
                (Page::Settings, "Close") => self.page = Page::Channel,
                (Page::Account | Page::Server2, "Save Changes") => {
                    self.names[usize::from(self.page == Page::Server2)] = self.typed.clone();
                    let page = if self.page == Page::Server2 { Page::Channel } else { Page::Settings };
                    start(self, page, "", String::new());
                }
                (Page::Account | Page::Server2, "Cancel") => start(self, Page::Channel, "", String::new()),
                (_, "Message #general") => self.focus = name.into(),
                _ => {}
            }
        }
    }

    impl Desk for Chat {
        fn observe(&mut self, _: bool) -> Result<Observation, String> {
            if let Some(typed) = &self.run_box {
                let field =
                    Control { role: Role::Edit, name: "Open:".into(), value: typed.clone(), focused: true, ..Control::default() };
                let (app, title) = ("explorer.exe".into(), "Run".into());
                return Ok(Observation { app, title, controls: vec![field], ..Observation::default() });
            }
            if self.page == Page::Desktop {
                return Ok(Observation { title: "nothing, only the desktop".into(), ..Observation::default() });
            }
            let control = |(index, (role, name, value)): (usize, (Role, String, String))| {
                let top = 40 + index as i32 * 30;
                let focused = name == self.focus;
                Control { role, name, value, focused, rect: Rect { left: 40, top, right: 340, bottom: top + 24 }, source: index }
            };
            Ok(Observation {
                app: "discord.exe".into(),
                title: "#general | Wind Club - Discord".into(),
                windows: vec!["#general | Wind Club - Discord".into(), "Downloads".into()],
                controls: self.controls().into_iter().enumerate().map(control).collect(),
                ..Observation::default()
            })
        }

        fn target(&mut self, action: &Action, seen: &Observation) -> Target {
            let control = match action {
                Action::Press(_, Spot::Control(number), _) => seen.control(*number).and_then(pressed),
                _ => None,
            };
            if self.run_box.is_some() {
                return Target { runs: true, focus: "Open:".into(), ..Target::default() };
            }
            let text = if matches!(action, Action::Type(_)) { self.typed.clone() } else { String::new() };
            Target { control, app: "discord.exe".into(), focus: self.focus.clone(), text, ..Target::default() }
        }

        fn perform(&mut self, action: &Action, seen: &Observation) -> Result<(), String> {
            println!("    {}", kitesurf::runner::summarize(action, seen));
            if let Some(typed) = &mut self.run_box {
                match action {
                    Action::Type(text) => *typed += text,
                    Action::Key(chord) if chord.name() == "Enter" => typed.push('\n'),
                    Action::Key(chord) if chord.name() == "Esc" => self.run_box = None,
                    _ => {}
                }
                if self.run_box.as_ref().is_some_and(|typed| typed.ends_with('\n')) {
                    self.ran.extend(self.run_box.take().map(|typed| typed.trim().to_owned()));
                }
                return Ok(());
            }
            match action {
                Action::Press(_, Spot::Control(number), _) => {
                    let name = seen.control(*number).ok_or("there's no control with that number")?.name.clone();
                    if !self.controls().iter().any(|control| control.1 == name) {
                        return Err("it's not there anymore".into());
                    }
                    self.click(&name);
                }
                Action::Type(text) => {
                    if std::mem::take(&mut self.selected) {
                        self.typed.clear();
                    }
                    self.typed += text;
                    if self.typed.ends_with('\n') && self.focus.starts_with("Message") {
                        self.sent.push(std::mem::take(&mut self.typed).trim().into());
                    }
                }
                Action::Key(chord) => match chord.name().to_lowercase().as_str() {
                    "win+r" => self.run_box = Some(String::new()),
                    "ctrl+a" => self.selected = true,
                    "backspace" | "delete" if self.selected => self.typed.clear(),
                    "enter" if self.focus.starts_with("Message") => self.sent.push(std::mem::take(&mut self.typed)),
                    _ => {}
                },
                Action::Open(name, _) if name.to_lowercase().contains("discord") => self.page = Page::Channel,
                Action::Open(..) => return Err("no installed app has that name".into()),
                _ => {}
            }
            Ok(())
        }

        fn settle(&mut self) -> bool {
            true
        }

        fn light(&mut self, _: &Picture) -> Option<Vec<u8>> {
            None
        }
    }

    /// Says yes to everything, and has settings of its own, away from the real ones.
    struct Agrees {
        settings: Settings,
        did: Vec<String>,
        forgot: bool,
    }
    impl Person for Agrees {
        fn show(&mut self, simply: &str, _: &str) {
            println!("    [{simply}]");
        }
        fn settings(&self) -> Settings {
            self.settings.clone()
        }
        fn set(&mut self, name: &str, value: &str) -> Result<(), String> {
            println!("    {name} = {value}");
            self.settings = self.settings.with(name, value).unwrap_or(self.settings.clone());
            Ok(())
        }
        fn changed(&mut self, what: String) {
            self.did.push(what);
        }
        fn forget(&mut self) {
            println!("    (forgets the earlier requests)");
            self.forgot = true;
        }
        fn confirm(&mut self, check: &Check) -> bool {
            println!("    (asked: {} [{}] {})", check.what, check.text, check.why);
            true
        }
        fn step_aside(&mut self, _: kitesurf::runner::Needs) -> bool {
            false
        }
    }

    struct Traced(ClaudeCode, bool);
    impl Brain for Traced {
        fn send(&mut self, text: &str, pictures: &[&Picture]) -> Result<(), String> {
            self.0.send(text, pictures)
        }
        fn next(&mut self, wait: Duration) -> Option<Event> {
            let event = self.0.next(wait);
            match &event {
                Some(Event::Text(piece)) if self.1 => print!("{piece}"),
                Some(Event::End) if self.1 => println!(),
                _ => {}
            }
            event
        }
    }

    let model = std::env::var("KITESURF_MODEL").unwrap_or_else(|_| Settings::default().model);
    let start =
        || ClaudeCode::start(&Launch { program: find_claude(), model: model.clone(), system: kitesurf::prompt::system() });
    let mut brain = Traced(start().expect("Claude Code starts"), std::env::var_os("KITESURF_TRACE").is_some());
    let mut chat = Chat {
        page: Page::Channel,
        names: ["Zara".into(), "Zara".into()],
        typed: String::new(),
        sent: Vec::new(),
        focus: String::new(),
        selected: false,
        run_box: None,
        ran: Vec::new(),
    };
    let has = |option: &str| std::env::args().any(|arg| arg == option);
    let settings = Settings { safe_mode: !has("--unsafe"), memory: !has("--no-memory"), ..Default::default() };
    let mut agrees = Agrees { settings: settings.clone(), did: Vec::new(), forgot: false };
    // Several of these can run at once.
    let path = std::env::temp_dir().join(format!("kitesurf-talk-{}.json", std::process::id()));
    let mut fresh = true;
    let mut talk = kitesurf::prompt::Talk::default();
    for request in std::env::args().skip(1) {
        match request.as_str() {
            "--unsafe" | "--no-memory" => {}
            "--desktop" => chat.page = Page::Desktop,
            "--restart" | "--close" => {
                (brain.0, fresh) = (start().expect("Claude Code starts"), true);
                if request == "--close" {
                    talk = kitesurf::prompt::Talk::default();
                }
            }
            _ => {
                println!("> {request}");
                // As in the real app, to see what those look like.
                let _log = kitesurf::log::begin("target/logs".as_ref(), &kitesurf::win::clock::now(), &request, true);
                let (began, stop) = (Instant::now(), AtomicBool::new(false));
                let earlier = if fresh { memory::load(&path, &settings, memory::now()) } else { Vec::new() };
                fresh = false;
                let text = memory::with_earlier(&talk.say(&request), &earlier, memory::now());
                let outcome =
                    Runner { brain: &mut brain, desk: &mut chat, person: &mut agrees, stop: &stop, ask_before: settings.asks() }
                        .run(&text);
                talk.heard(&outcome);
                let did = std::mem::take(&mut agrees.did);
                if std::mem::take(&mut agrees.forgot) {
                    memory::forget(&path);
                    (brain.0, fresh) = (start().expect("Claude Code starts"), true);
                } else {
                    memory::keep(&path, Task { when: memory::now(), request, did, end: outcome.clone() }, &settings);
                }
                println!("  {outcome:?} after {:.1} s", began.elapsed().as_secs_f64());
            }
        }
    }
    memory::forget(&path);
    let [name, nickname] = &chat.names;
    println!("Display name {name:?}, server nickname {nickname:?}, sent {:?}, ran {:?}", chat.sent, chat.ran);
    println!("{model}: {}", brain.0.used());
}

#[cfg(not(windows))]
fn main() {}
