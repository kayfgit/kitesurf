//! The keyboard shortcut and the icon next to the clock. This is all that runs while Kitesurf waits.

use std::mem::size_of;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

use super::startup;
use crate::action::Chord;

/// What the rest of Kitesurf does when something here is used.
pub struct Actions {
    /// The shortcut: open or close the box, or stop.
    pub toggle: fn(),
    pub open: fn(),
    pub settings: fn(),
}

const CLASS: PCWSTR = w!("KitesurfShell");
const WM_TRAY: u32 = WM_APP + 1;
const WM_OPEN: u32 = WM_APP + 2;
/// The icon in the exe (see build.rs). Windows takes a number here, in place of a name.
const ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

const OPEN: usize = 1;
const STARTUP: usize = 2;
const SETTINGS: usize = 3;
const EXIT: usize = 4;

struct Shell {
    actions: Actions,
    shortcut: String,
    /// Sent when the taskbar restarts and has lost its icons.
    taskbar_created: u32,
}

static SHELL: OnceLock<Shell> = OnceLock::new();

/// Runs until the user picks Exit. `ready` gets whether the shortcut works.
pub fn run(hotkey: Chord, actions: Actions, ready: impl FnOnce(bool)) {
    unsafe {
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        _ = SHELL.set(Shell { actions, shortcut: hotkey.name(), taskbar_created });
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        let created = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            w!("Kitesurf shell"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        );
        let Ok(window) = created else { return };
        tray(window, NIM_ADD);
        ready(RegisterHotKey(Some(window), 1, modifiers(hotkey) | MOD_NOREPEAT, hotkey.key.into()).is_ok());
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
}

/// Asks the Kitesurf that's already running to open its box.
pub fn open_running() {
    unsafe {
        if let Ok(window) = FindWindowW(CLASS, None) {
            _ = AllowSetForegroundWindow(ASFW_ANY);
            _ = PostMessageW(Some(window), WM_OPEN, WPARAM(0), LPARAM(0));
        }
    }
}

fn modifiers(chord: Chord) -> HOT_KEY_MODIFIERS {
    let all = [(chord.ctrl, MOD_CONTROL), (chord.alt, MOD_ALT), (chord.shift, MOD_SHIFT), (chord.win, MOD_WIN)];
    all.iter().filter(|(on, _)| *on).fold(HOT_KEY_MODIFIERS(0), |sum, (_, flag)| sum | *flag)
}

fn tray(window: HWND, what: NOTIFY_ICON_MESSAGE) {
    unsafe {
        let mut data =
            NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() };
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        let size = GetSystemMetrics(SM_CXSMICON);
        let instance = GetModuleHandleW(None).unwrap_or_default().into();
        data.hIcon =
            LoadImageW(Some(instance), ICON, IMAGE_ICON, size, size, LR_SHARED).map(|icon| HICON(icon.0)).unwrap_or_default();
        let tip = SHELL.get().map_or("Kitesurf".into(), |shell| format!("Kitesurf ({})", shell.shortcut));
        for (to, from) in data.szTip.iter_mut().zip(tip.encode_utf16().take(100)) {
            *to = from;
        }
        _ = Shell_NotifyIconW(what, &data);
    }
}

fn menu(window: HWND, shell: &Shell) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let checked = if startup::is_on() { MF_CHECKED } else { MF_UNCHECKED };
        _ = AppendMenuW(menu, MF_STRING, OPEN, &HSTRING::from(format!("Open\t{}", shell.shortcut)));
        _ = AppendMenuW(menu, MF_STRING | checked, STARTUP, w!("Start with Windows"));
        _ = AppendMenuW(menu, MF_STRING, SETTINGS, w!("Settings file"));
        _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        _ = AppendMenuW(menu, MF_STRING, EXIT, w!("Exit"));
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        // Without this, clicking elsewhere wouldn't close the menu.
        _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN, at.x, at.y, None, window, None);
        _ = DestroyMenu(menu);
        match chosen.0 as usize {
            OPEN => (shell.actions.open)(),
            STARTUP => startup::set(!startup::is_on()),
            SETTINGS => (shell.actions.settings)(),
            EXIT => {
                tray(window, NIM_DELETE);
                PostQuitMessage(0);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn on_message(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if let Some(shell) = SHELL.get() {
        match message {
            WM_HOTKEY => (shell.actions.toggle)(),
            WM_OPEN => (shell.actions.open)(),
            WM_TRAY if lparam.0 as u32 == WM_LBUTTONUP => (shell.actions.open)(),
            WM_TRAY if lparam.0 as u32 == WM_RBUTTONUP => menu(window, shell),
            _ if message == shell.taskbar_created => tray(window, NIM_ADD),
            _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
