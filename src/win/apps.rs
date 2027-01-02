//! The installed apps, as the Start menu knows them, and opening them.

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

    pub fn id(&self, index: usize) -> &str {
        &self.ids[index]
    }

    pub fn open(&self, index: usize) -> std::result::Result<(), String> {
        run(&format!("shell:AppsFolder\\{}", self.ids[index]))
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
