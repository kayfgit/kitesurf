//! "Start with Windows".

use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

use super::wide;

/// Passed when Windows starts Wingsuit, so that the box doesn't open by itself.
pub const STARTUP_ARG: &str = "--startup";
const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("Wingsuit");

pub fn is_on() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, None, None).is_ok() }
}

pub fn set(on: bool) {
    if !on {
        unsafe { _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) };
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let command = wide(&format!("\"{}\" {STARTUP_ARG}", exe.display()));
    let bytes = u32::try_from(command.len() * 2).unwrap_or(0);
    unsafe { _ = RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), bytes) };
}
