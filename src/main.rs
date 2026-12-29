#![windows_subsystem = "windows"]

#[cfg(not(windows))]
compile_error!("Wingsuit only runs on Windows for now.");

mod ui;
mod worker;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::core::w;

use wingsuit::action::Chord;
use wingsuit::settings::{self, Settings};
use wingsuit::win::shell::{self, Actions};
use wingsuit::win::startup;

fn main() {
    // So that places on the screen are real pixels.
    unsafe { _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let quiet = std::env::args().any(|arg| arg == startup::STARTUP_ARG);
    // Windows frees it when Wingsuit exits.
    let already_running = unsafe {
        let _mutex = CreateMutexW(None, true, w!("Wingsuit-SingleInstance"));
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    if already_running {
        if !quiet {
            shell::open_running();
        }
        return;
    }
    let Some(hotkey) = Chord::parse(&Settings::load().hotkey) else { return };
    let actions = Actions { toggle: ui::toggle, open: ui::open, settings: open_settings };
    shell::run(hotkey, actions, |shortcut_works| {
        if !shortcut_works {
            let name = hotkey.name();
            ui::tell(format!(
                "{name} is used by another app. Pick another shortcut in the settings file, from Wingsuit's icon by the clock."
            ));
        } else if !quiet {
            ui::open();
        }
    });
    worker::quit();
}

fn open_settings() {
    if let Some(path) = settings::path() {
        _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    }
}
