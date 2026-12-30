//! The settings window: everything in the settings file, saved as soon as it's changed. Like the box, it only
//! exists while it's open.

use std::cell::{Cell, RefCell};
use std::mem::size_of;
use std::rc::Rc;
use std::time::Duration;

use slint::winit_030::WinitWindowAccessor;
use slint::winit_030::winit::platform::windows::WindowExtWindows;
use slint::{CloseRequestResponse, Color, ComponentHandle, Model, ModelRc, PhysicalPosition, Timer, VecModel};
use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow};

use kitesurf::action::Chord;
use kitesurf::ink;
use kitesurf::risk;
use kitesurf::settings::{self, ALL, Kind, PAGES, Page, Setting, Settings};
use kitesurf::win::keys::Recorder;
use kitesurf::win::{shell, startup, windows_list};

use crate::ui::{self, Control, Item, Pick, SettingsWindow};

/// Not in the file, because Windows keeps it.
const STARTUP: &str = "startup";
const COLORS: [&str; 9] = ["white", "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink"];

struct Open {
    view: SettingsWindow,
    items: Rc<VecModel<Item>>,
    page: Cell<usize>,
    /// Typed into a field, but not saved yet.
    typed: RefCell<Option<(String, String)>>,
    recorder: RefCell<Option<Recorder>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Open>>> = const { RefCell::new(None) };
}

fn with(action: impl FnOnce(&Open)) {
    if let Some(open) = CURRENT.with_borrow(Clone::clone) {
        action(&open);
    }
}

/// Opens the window, from any thread, or brings it to the front.
pub fn open() {
    ui::in_ui(|| {
        if CURRENT.with_borrow(Option::is_none) && create().is_err() {
            return;
        }
        bring_to_front(0);
    });
}

fn create() -> Result<(), slint::PlatformError> {
    let view = SettingsWindow::new()?;
    let items = Rc::new(VecModel::default());
    fill(&view, &items);
    view.on_turn_to(|page| {
        with(|open| {
            open.save_typed();
            open.stop_recording();
            open.page.set(usize::try_from(page).unwrap_or(0).min(PAGES.len() - 1));
            open.view.set_page(open.page.get() as i32);
            open.items.set_vec(list(open.page.get(), &Settings::load()));
        });
    });
    view.on_change(|name, value| with(|open| open.change(&name, &value)));
    view.on_flip(|name, value| with(|open| open.change(&name, &flipped(&Settings::load().get(&name), &value))));
    view.on_typed(|name, text| with(|open| _ = open.typed.replace(Some((name.into(), text.into())))));
    view.on_done_typing(|| with(Open::save_typed));
    view.on_record(|| with(Open::record));
    view.on_stop_recording(|| with(Open::stop_recording));
    view.on_open_file(|| {
        with(Open::save_typed);
        if let Some(path) = settings::path() {
            _ = std::process::Command::new("notepad.exe").arg(path).spawn();
        }
    });
    view.on_dismiss(close);
    view.window().on_close_requested(|| {
        close();
        CloseRequestResponse::KeepWindowShown // Until it's closed right after this.
    });
    let (area, scale) = ui::monitor();
    let size = ((view.get_first_width() * scale) as i32, (view.get_first_height() * scale) as i32);
    let (left, top) = ui::corner(settings::Place::Middle, area, size, 0);
    view.window().set_position(PhysicalPosition::new(left, top));
    view.show()?;
    let open = Open { view, items, page: Cell::new(0), typed: RefCell::default(), recorder: RefCell::default() };
    CURRENT.set(Some(Rc::new(open)));
    Ok(())
}

/// What the window shows at first.
fn fill(view: &SettingsWindow, items: &Rc<VecModel<Item>>) {
    items.set_vec(list(0, &Settings::load()));
    view.set_items(items.clone().into());
    view.set_pages(ModelRc::new(VecModel::from_iter(PAGES.map(|(_, name)| name.into()))));
    view.set_version(concat!("Version ", env!("CARGO_PKG_VERSION")).into());
    view.on_words(|name, value| find(&name).map_or(String::new(), |setting| setting.words(value.max(0.0) as u32)).into());
}

/// Frees the window, once whatever is running now is done with it.
fn close() {
    with(|open| {
        open.save_typed();
        open.stop_recording();
    });
    Timer::single_shot(Duration::ZERO, || {
        if let Some(open) = CURRENT.take() {
            _ = open.view.hide();
        }
    });
}

/// The real window only exists some time after it's asked for, so this keeps trying.
fn bring_to_front(tries: u32) {
    Timer::single_shot(Duration::from_millis(if tries == 0 { 0 } else { 15 }), move || {
        with(|open| {
            let Some(window) = ui::native(open.view.window()) else {
                if tries < 60 {
                    bring_to_front(tries + 1);
                }
                return;
            };
            style_frame(window);
            // The box is left out of the taskbar, and what the two start with is the same.
            open.view.window().with_winit_window(|window| {
                window.set_skip_taskbar(false);
                window.set_minimized(false);
            });
            unsafe { _ = SetForegroundWindow(window) };
            if unsafe { GetForegroundWindow() } != window {
                windows_list::bring_to_front(window);
            }
        });
    });
}

/// A black title bar.
fn style_frame(window: HWND) {
    let (dark, black) = (1u32, COLORREF(0));
    let size = size_of::<u32>() as u32;
    unsafe {
        _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size);
        _ = DwmSetWindowAttribute(window, DWMWA_CAPTION_COLOR, (&raw const black).cast(), size);
    }
}

impl Open {
    fn change(&self, name: &str, value: &str) {
        self.save_typed();
        self.stop_recording();
        self.save(name, value);
    }

    fn save_typed(&self) {
        // Taken first, because saving can make a field say again that it's done.
        let typed = self.typed.take();
        if let Some((name, text)) = typed {
            self.save(&name, &text);
        }
    }

    /// Nothing at all brings back what it was at first, where nothing isn't a value of its own.
    fn save(&self, name: &str, value: &str) {
        let result = if name == STARTUP {
            startup::set(value == "on");
            Ok(())
        } else {
            settings::path().ok_or_else(|| "Windows didn't say where settings go.".into()).and_then(|path| {
                let normal = Settings::default().get(name);
                let value = if value.trim().is_empty() { &normal } else { value };
                if name == "hotkey"
                    && let Some(chord) = Chord::parse(value)
                    && !shell::rebind(chord)
                {
                    return Err(format!("Another app uses {}.", chord.name()));
                }
                settings::change(&path, name, value)
            })
        };
        let (saved, problem) = (result.is_ok(), result.err().unwrap_or_default());
        let fresh = list(self.page.get(), &Settings::load());
        update(&self.items, fresh, name, saved, &problem);
    }

    fn record(&self) {
        self.save_typed();
        *self.recorder.borrow_mut() = Recorder::start(|chord| {
            // Not here: it's still in the middle of the key, and this ends the listening.
            Timer::single_shot(Duration::ZERO, move || {
                with(|open| {
                    let was_recording = open.recorder.borrow().is_some();
                    open.stop_recording();
                    if let Some(chord) = chord.filter(|_| was_recording) {
                        open.save("hotkey", &chord.name().to_lowercase());
                    }
                });
            });
        });
        self.view.set_recording(self.recorder.borrow().is_some());
        // So that it doesn't take the keys of other apps if it's forgotten.
        Timer::single_shot(Duration::from_secs(10), || with(Self::stop_recording));
    }

    fn stop_recording(&self) {
        self.recorder.take();
        self.view.set_recording(false);
    }
}

fn find(name: &str) -> Option<&'static Setting> {
    ALL.iter().find(|setting| setting.name == name)
}

/// A list with one thing more or less. The last one stays, because an empty list means everything.
fn flipped(list: &str, one: &str) -> String {
    let there: Vec<_> = list.split(", ").filter(|item| !item.is_empty()).collect();
    if there == [one] {
        return list.into();
    }
    let has = |name: &str| there.contains(&name);
    let now = risk::ALL.map(risk::Risk::name).into_iter().filter(|name| has(name) != (*name == one));
    now.collect::<Vec<_>>().join(", ")
}

/// What a page shows.
fn list(page: usize, now: &Settings) -> Vec<Item> {
    let page = PAGES[page].0;
    let mut items: Vec<_> = ALL.iter().filter(|setting| setting.page == page).map(|setting| item(setting, now)).collect();
    if page == Page::General {
        let on = startup::is_on();
        items.insert(
            1,
            Item {
                name: STARTUP.into(),
                title: "Start with Windows".into(),
                about: "Kitesurf waits by the clock from the start, with almost no memory.".into(),
                control: Control::Switch,
                on,
                enabled: true,
                ..Item::default()
            },
        );
    }
    items
}

fn item(setting: &Setting, now: &Settings) -> Item {
    let value = now.get(setting.name);
    let option = |value: &str, label: &str, on: bool| Pick { value: value.into(), label: label.into(), on, ..Pick::default() };
    let mut item = Item {
        name: setting.name.into(),
        title: setting.title.into(),
        about: setting.about.into(),
        changed: value != Settings::default().get(setting.name),
        enabled: setting.needs.is_none_or(|other| now.get(other) == "on"),
        on: value == "on",
        number: value.parse().unwrap_or(0.0),
        ..Item::default()
    };
    let options = match setting.kind {
        Kind::Switch => Vec::new(),
        Kind::Number { least, usual, step, .. } => {
            item.control = Control::Number;
            (item.least, item.most, item.step) = (least as f32, usual as f32, step as f32);
            Vec::new()
        }
        Kind::Choice(values) => {
            item.control = Control::Choice;
            let mut options: Vec<_> = values.iter().map(|(name, label)| option(name, label, *name == value)).collect();
            // The file can say more, such as another model.
            if options.iter().all(|option| !option.on) {
                options.push(option(&value, "Other", true));
            }
            options
        }
        Kind::Risks => {
            item.control = Control::Several;
            let label = |name: &str| name[..1].to_uppercase() + &name[1..];
            risk::ALL.map(|risk| option(risk.name(), &label(risk.name()), now.ask_before.contains(&risk))).into()
        }
        Kind::Color => {
            item.control = Control::Color;
            let swatch = |name: &&str| {
                let [r, g, b, _] = ink::color(name).unwrap_or([1.0; 4]);
                Pick { color: Color::from_rgb_f32(r, g, b), ..option(name, name, *name == value) }
            };
            COLORS.iter().map(swatch).collect()
        }
        Kind::Text if setting.name == "hotkey" => {
            item.control = Control::Shortcut;
            Vec::new()
        }
        Kind::Text => {
            item.control = Control::Text;
            Vec::new()
        }
    };
    item.value = if item.control == Control::Shortcut { Chord::parse(&value).map_or(value, Chord::name) } else { value }.into();
    item.options = ModelRc::new(VecModel::from(options));
    item
}

/// Only touches what's different, so that the keyboard stays where it is.
fn update(items: &VecModel<Item>, fresh: Vec<Item>, name: &str, saved: bool, problem: &str) {
    for (row, mut new) in fresh.into_iter().enumerate() {
        let Some(old) = items.row_data(row) else { continue };
        if old.options.row_count() == new.options.row_count() {
            for (at, option) in new.options.iter().enumerate() {
                if old.options.row_data(at).as_ref() != Some(&option) {
                    old.options.set_row_data(at, option);
                }
            }
            new.options = old.options.clone();
        }
        let is_it = new.name == name;
        new.saved = old.saved + i32::from(is_it && saved);
        new.problem = if is_it { problem.into() } else { old.problem.clone() };
        if new != old {
            items.set_row_data(row, new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::drawn::{NoScreen, save};
    use slint::platform::{PointerEventButton, WindowEvent};
    use slint::{LogicalPosition, SharedString};

    #[test]
    fn a_list_never_becomes_empty() {
        assert_eq!(flipped("sending, money", "money"), "sending");
        assert_eq!(flipped("money", "sending"), "sending, money");
        assert_eq!(flipped("money", "money"), "money");
    }

    /// Every setting is on a page, with the value it has.
    #[test]
    fn shows_every_setting() {
        let now = Settings { mouse_trail: false, box_width: 1999, model: "claude-next".into(), ..Settings::default() };
        let items: Vec<_> = (0..PAGES.len()).flat_map(|page| list(page, &now)).collect();
        assert_eq!(items.len(), ALL.len() + 1, "and starting with Windows");
        let item = |name: &str| items.iter().find(|item| item.name == name).unwrap();
        assert!(!item("mouse_trail_color").enabled && item("mouse_glide").enabled, "only what the trail needs");
        assert!(item("box_width").changed && !item("box_size").changed);
        assert_eq!(item("model").options.iter().filter(|option| option.on).count(), 1, "one that isn't on the list");
        assert_eq!(item("hotkey").value, "Alt+W");
    }

    #[test]
    fn an_update_only_changes_what_is_different() {
        let mut now = Settings::default();
        let items = VecModel::from(list(1, &now));
        let options = items.row_data(1).unwrap().options;
        now.ask_before = vec![risk::Risk::Money];
        update(&items, list(1, &now), "ask_before", true, "");
        assert_eq!(options.iter().filter(|option| option.on).count(), 1, "the same buttons");
        assert_eq!((items.row_data(0).unwrap().saved, items.row_data(1).unwrap().saved), (0, 1));
        update(&items, list(1, &now), "off_limits", false, "No.");
        assert_eq!((items.row_data(2).unwrap().saved, items.row_data(2).unwrap().problem), (0, "No.".into()));
    }

    /// Draws every page, and uses the first switch and slider with the mouse.
    #[test]
    fn works_with_the_mouse() {
        let screen = NoScreen::start();
        let view = SettingsWindow::new().unwrap();
        let items = Rc::new(VecModel::default());
        fill(&view, &items);
        let normal = Settings::default();
        items.set_vec(list(0, &normal));
        view.show().unwrap();
        let (width, height) = (view.get_first_width() as u32, view.get_first_height() as u32);
        for (page, (_, name)) in PAGES.iter().enumerate() {
            view.set_page(page as i32);
            items.set_vec(list(page, &normal));
            let picture = screen.picture(width, height);
            assert!(picture.as_slice().iter().filter(|pixel| pixel.r > 200).count() > 500, "{name}");
            save(&picture, &format!("settings-{}", name.to_lowercase()));
        }

        let changes = Rc::new(RefCell::new(Vec::<(SharedString, SharedString)>::new()));
        let heard = changes.clone();
        view.on_change(move |name, value| heard.borrow_mut().push((name, value)));
        let press = |x: f32, y: f32| {
            let (position, button) = (LogicalPosition::new(x, y), PointerEventButton::Left);
            screen.0.dispatch_event(WindowEvent::PointerMoved { position });
            screen.0.dispatch_event(WindowEvent::PointerPressed { position, button });
            screen.0.dispatch_event(WindowEvent::PointerReleased { position, button });
        };
        // What's typed counts once Enter is pressed, or the field is left.
        let (typed, done) = (Rc::new(RefCell::new(String::new())), Rc::new(Cell::new(0)));
        let (to, times) = (typed.clone(), done.clone());
        view.on_typed(move |name, text| to.replace(format!("{name} {text}")).truncate(0));
        view.on_done_typing(move || times.set(times.get() + 1));
        view.set_page(1);
        items.set_vec(list(1, &normal));
        screen.picture(width, height);
        press(400.0, 335.0);
        for letter in ["a", ".", "e", "x", "e", "\n"] {
            screen.0.dispatch_event(WindowEvent::KeyPressed { text: letter.into() });
            screen.0.dispatch_event(WindowEvent::KeyReleased { text: letter.into() });
        }
        assert_eq!((typed.borrow().as_str(), done.get()), ("off_limits a.exe", 1));

        // Down the right side, where the controls are.
        view.set_page(3);
        items.set_vec(list(3, &normal));
        screen.picture(width, height);
        for y in (60..height).step_by(10) {
            press(width as f32 - 48.0, y as f32);
        }
        let changes = changes.borrow();
        let has = |name: &str| changes.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str());
        assert_eq!((has("pause_mouse"), has("pause_keyboard")), (Some("off"), Some("off")));
        let time: f32 = has("pause_time").expect("the slider moves").parse().unwrap();
        assert!((4000.0..=5000.0).contains(&time), "{time}");
    }
}
