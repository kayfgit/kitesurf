//! The installed apps, as the Start menu knows them, and opening them.

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{GUID, HSTRING, PCWSTR, Result, w};

pub struct Installed {
    pub names: Vec<String>,
    ids: Vec<String>,
}

impl Installed {
    pub fn list() -> Self {
        let mut installed = Self { names: Vec::new(), ids: Vec::new() };
        _ = installed.fill();
        installed
    }

    fn fill(&mut self) -> Result<()> {
        unsafe {
            let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None::<&IBindCtx>)?;
            let items: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
            loop {
                let mut next = [None];
                _ = items.Next(&mut next, None);
                let [Some(item)] = next else { return Ok(()) };
                if let (Some(name), Some(id)) = (text(&item, SIGDN_NORMALDISPLAY), text(&item, SIGDN_PARENTRELATIVEPARSING)) {
                    self.names.push(name);
                    self.ids.push(id);
                }
            }
        }
    }

    /// The one whose program has this name, as in mspaint for Paint.
    pub fn by_program(&self, name: &str) -> Option<usize> {
        let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps");
        let name = name.trim().to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || "-_+. ".contains(c)) {
            return None;
        }
        // Each app from the Store has a folder there, with a stand-in for each of its programs.
        let has_it = |folder: &PathBuf| std::fs::symlink_metadata(folder.join(format!("{name}.exe"))).is_ok();
        let folders = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
        let package = folders.filter(has_it).find_map(|folder| Some(folder.file_name()?.to_str()?.to_owned()));
        of_program(name, package.as_deref(), &self.ids)
    }

    pub fn id(&self, index: usize) -> &str {
        &self.ids[index]
    }

    pub fn open(&self, index: usize) -> std::result::Result<(), String> {
        run(&format!("shell:AppsFolder\\{}", self.ids[index]))
    }
}

/// By what the Start menu calls its entries: the package and the app in it, or the path of the program.
fn of_program(name: &str, package: Option<&str>, ids: &[String]) -> Option<usize> {
    let is_it = |id: &String| {
        let id = id.to_lowercase();
        let from_store = package.is_some_and(|package| id.split('!').next() == Some(&package.to_lowercase()));
        from_store || id.rsplit('\\').next() == Some(&format!("{name}.exe")) && id.contains('\\')
    };
    let mut found = ids.iter().enumerate().filter(|(_, id)| is_it(id));
    match (found.next(), found.next()) {
        (Some((index, _)), None) => Some(index),
        _ => None,
    }
}

/// Which app a window says it belongs to. Empty if it doesn't.
pub fn owner(window: HWND) -> String {
    const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
    unsafe {
        let said = SHGetPropertyStoreForWindow::<IPropertyStore>(window).and_then(|store| store.GetValue(&APP_ID));
        let Ok(text) = said.and_then(|said| PropVariantToStringAlloc(&said)) else { return String::new() };
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        copy
    }
}

fn text(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let text = item.GetDisplayName(kind).ok()?;
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        copy
    }
}

/// Opens something the way double-clicking would. Only for the Start menu's own entries, and for what
/// went through `apps::web_address` or `apps::settings_page`.
pub fn run(what: &str) -> std::result::Result<(), String> {
    let result = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    // Numbers up to 32 are errors.
    if result.0 as usize > 32 { Ok(()) } else { Err("Windows couldn't open it".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_an_app_by_the_name_of_its_program() {
        let ids = ["Microsoft.Paint_8wek!App", r"{6D80}\Notepad++\notepad++.exe", r"C:\A\tool.exe", r"C:\B\tool.exe", "Chrome"];
        let ids = ids.map(str::to_owned);
        assert_eq!(of_program("mspaint", Some("Microsoft.Paint_8wek"), &ids), Some(0));
        assert_eq!(of_program("notepad++", None, &ids), Some(1));
        assert_eq!(of_program("tool", None, &ids), None, "there are two");
        assert_eq!(of_program("shutdown", None, &ids), None, "only what's in the Start menu");
    }
}
