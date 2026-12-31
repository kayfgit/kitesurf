#![windows_subsystem = "windows"]

#[cfg(not(windows))]
compile_error!("Kitesurf only runs on Windows for now.");

mod history_window;
mod settings_window;
mod ui;
mod worker;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::core::w;

use kitesurf::action::Chord;
use kitesurf::settings::{self, Settings};
use kitesurf::win::shell::{self, Actions};
use kitesurf::win::{clock, startup};

fn main() {
    // So that places on the screen are real pixels.
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let quiet = std::env::args().any(|arg| arg == startup::STARTUP_ARG);
    // Windows frees it when Kitesurf exits.
    let already_running = unsafe {
        let _mutex = CreateMutexW(None, true, w!("Kitesurf-SingleInstance"));
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    // Tests start one with settings of its own next to the user's.
    if already_running && std::env::var_os("KITESURF_ALONGSIDE").is_none() {
        if !quiet {
            shell::open_running();
        }
        return;
    }
    if let Some(path) = settings::path() {
        settings::prepare(&path);
    }
    clock::event(&format!("Kitesurf started: {}", clock::about()));
    std::panic::set_hook(Box::new(|panic| {
        clock::event(&format!("CRASH: {panic}"));
    }));
    let Some(hotkey) = Chord::parse(&Settings::load().hotkey) else { return };
    let actions = Actions { toggle: ui::toggle, open: ui::open, history: history_window::open, settings: settings_window::open };
    shell::run(hotkey, actions, |shortcut_works| {
        if !shortcut_works {
            let name = hotkey.name();
            clock::event(&format!("{name} is used by another app"));
            ui::tell(format!(
                "{name} is used by another app. Pick another shortcut in the settings, from Kitesurf's icon by the clock."
            ));
        } else if !quiet {
            ui::open();
        }
    });
    worker::quit();
    clock::event("Kitesurf closed");
}
