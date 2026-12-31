//! A menu as black as the rest of Kitesurf. Windows still runs it, with the mouse, the keyboard and screen
//! readers, and only leaves the painting to this. It's kept out of `ui`, which isn't loaded while Kitesurf waits.

use std::cell::{Cell, RefCell};
use std::mem::size_of;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_CHECKED, ODS_SELECTED, ODT_MENU};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR, w};

use super::wide;

/// One line of the menu. What's after a tab in its text goes to the right.
pub struct Entry {
    /// What `pick` returns. Not 0, which is for lines in between.
    pub id: usize,
    pub text: String,
    pub checked: bool,
}

impl Entry {
    pub fn new(id: usize, text: impl Into<String>) -> Self {
        Self { id, text: text.into(), checked: false }
    }

    /// A thin line between two groups.
    pub fn line() -> Self {
        Self::new(0, "")
    }
}

// As in ui/theme.slint.
const BACK: COLORREF = gray(0x00);
const CHOSEN: COLORREF = gray(0x1c);
const LINE: COLORREF = gray(0x26);
const TEXT: COLORREF = gray(0xf5);
const DIM: COLORREF = gray(0x8a);

const fn gray(light: u32) -> COLORREF {
    COLORREF(light * 0x01_01_01)
}

/// Everything below is in pixels at the normal size.
const HEIGHT: i32 = 32;
const LINE_HEIGHT: i32 = 9;
const SIDE: i32 = 14;
const NARROWEST: i32 = 190;
/// Between a text and what's on its right.
const GAP: i32 = 28;
const CHECK: &str = "\u{E73E}";

struct Look {
    dpi: i32,
    width: i32,
    font: HFONT,
    icons: HFONT,
    framed: Cell<bool>,
}

thread_local! {
    /// While the menu is open.
    static LOOK: RefCell<Option<Look>> = const { RefCell::new(None) };
}

impl Look {
    fn new(dpi: i32, entries: &[Entry]) -> Self {
        let font = |name: PCWSTR, size: i32| unsafe {
            let (weight, quality) = (FW_NORMAL.0 as i32, CLEARTYPE_QUALITY);
            let height = -size * dpi / 96;
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                quality,
                0,
                name,
            )
        };
        let mut look = Self {
            dpi,
            width: 0,
            font: font(w!("Segoe UI Variable Text"), 14),
            icons: font(w!("Segoe MDL2 Assets"), 12),
            framed: Cell::new(false),
        };
        let widths = entries.iter().map(|entry| {
            let (text, right) = entry.text.split_once('\t').unwrap_or((&entry.text, if entry.checked { "MM" } else { "" }));
            look.width_of(text) + look.width_of(right)
        });
        look.width = (widths.max().unwrap_or(0) + look.scaled(2 * SIDE + GAP)).max(look.scaled(NARROWEST));
        look
    }

    fn scaled(&self, size: i32) -> i32 {
        size * self.dpi / 96
    }

    fn width_of(&self, text: &str) -> i32 {
        let mut size = SIZE::default();
        unsafe {
            let screen = GetDC(None);
            let before = SelectObject(screen, self.font.into());
            _ = GetTextExtentPoint32W(screen, &text.encode_utf16().collect::<Vec<_>>(), &mut size);
            SelectObject(screen, before);
            ReleaseDC(None, screen);
        }
        size.cx
    }

    fn paint(&self, item: &DRAWITEMSTRUCT) {
        let (to, area) = (item.hDC, item.rcItem);
        unsafe {
            let saved = SaveDC(to);
            SelectObject(to, GetStockObject(DC_BRUSH));
            SelectObject(to, GetStockObject(DC_PEN));
            let fill = |color, RECT { left, top, right, bottom }, round| {
                SetDCBrushColor(to, color);
                SetDCPenColor(to, color);
                _ = RoundRect(to, left, top, right, bottom, round, round);
            };
            fill(BACK, area, 0);
            if item.itemID == 0 {
                let middle = i32::midpoint(area.top, area.bottom);
                let thick = self.scaled(1).max(1);
                fill(
                    LINE,
                    RECT {
                        left: area.left + self.scaled(SIDE),
                        top: middle,
                        right: area.right - self.scaled(SIDE),
                        bottom: middle + thick,
                    },
                    0,
                );
            } else {
                if item.itemState.0 & ODS_SELECTED.0 != 0 {
                    let edge = self.scaled(4);
                    fill(CHOSEN, RECT { left: area.left + edge, right: area.right - edge, ..area }, self.scaled(10));
                }
                let text = text(HMENU(item.hwndItem.0), item.itemID, MF_BYCOMMAND);
                let (text, right) = text.split_once('\t').unwrap_or((&text, ""));
                SetBkMode(to, TRANSPARENT);
                let write = |words: &str, font: HFONT, color, side| {
                    SelectObject(to, font.into());
                    SetTextColor(to, color);
                    let mut area = RECT { left: area.left + self.scaled(SIDE), right: area.right - self.scaled(SIDE), ..area };
                    let how = side | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
                    DrawTextW(to, &mut words.encode_utf16().collect::<Vec<_>>(), &mut area, how);
                };
                write(text, self.font, TEXT, DT_LEFT);
                if item.itemState.0 & ODS_CHECKED.0 != 0 {
                    write(CHECK, self.icons, TEXT, DT_RIGHT);
                } else if !right.is_empty() {
                    write(right, self.font, DIM, DT_RIGHT);
                }
            }
            _ = RestoreDC(to, saved);
        }
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        for font in [self.font, self.icons] {
            unsafe { _ = DeleteObject(font.into()) };
        }
    }
}

fn text(menu: HMENU, item: u32, by: MENU_ITEM_FLAGS) -> String {
    let mut text = [0; 128];
    let length = unsafe { GetMenuStringW(menu, item, Some(&mut text), by) };
    String::from_utf16_lossy(&text[..usize::try_from(length).unwrap_or(0)])
}

/// Windows puts a light, square line around the menu. This makes it round with a thin dark one, like the windows.
fn frame(menu: HWND) {
    unsafe {
        let set = |what, value: u32| _ = DwmSetWindowAttribute(menu, what, (&raw const value).cast(), size_of::<u32>() as u32);
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
        set(DWMWA_BORDER_COLOR, LINE.0);
        let (mut outside, mut inside, mut corner) = (RECT::default(), RECT::default(), POINT::default());
        _ = GetWindowRect(menu, &mut outside);
        _ = GetClientRect(menu, &mut inside);
        _ = ClientToScreen(menu, &mut corner);
        let (left, top) = (corner.x - outside.left, corner.y - outside.top);
        let to = GetWindowDC(Some(menu));
        ExcludeClipRect(to, left, top, left + inside.right, top + inside.bottom);
        let all = RECT { left: 0, top: 0, right: outside.right - outside.left, bottom: outside.bottom - outside.top };
        FillRect(to, &all, HBRUSH(GetStockObject(BLACK_BRUSH).0));
        ReleaseDC(Some(menu), to);
    }
}

/// What Windows asks while the menu is open: how large a line is, how it looks, and what a letter picks.
pub fn on_message(message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    LOOK.with_borrow(|look| {
        let look = look.as_ref()?;
        match message {
            WM_MEASUREITEM => {
                let item = unsafe { &mut *(lparam.0 as *mut MEASUREITEMSTRUCT) };
                if item.CtlType != ODT_MENU {
                    return None;
                }
                // Windows adds the room for a check mark on the left, which is on the right here.
                item.itemWidth = (look.width - unsafe { GetSystemMetrics(SM_CXMENUCHECK) }).max(0) as u32;
                item.itemHeight = look.scaled(if item.itemID == 0 { LINE_HEIGHT } else { HEIGHT }) as u32;
                Some(LRESULT(1))
            }
            WM_DRAWITEM => {
                let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                (item.CtlType == ODT_MENU).then(|| look.paint(item))?;
                Some(LRESULT(1))
            }
            // The first moment the menu's own window is known.
            WM_ENTERIDLE if wparam.0 == MSGF_MENU as usize => {
                if !look.framed.replace(true) {
                    frame(HWND(lparam.0 as *mut _));
                }
                Some(LRESULT(0))
            }
            WM_MENUCHAR => {
                let letter = char::from_u32(wparam.0 as u32 & 0xFFFF)?;
                let (place, only) = picked_by(letter, HMENU(lparam.0 as *mut _))?;
                Some(LRESULT((if only { MNC_EXECUTE } else { MNC_SELECT } as isize) << 16 | place as isize))
            }
            _ => None,
        }
    })
}

/// The next line that starts with a letter, and whether it's the only one. Windows only does this for menus it
/// paints itself.
fn picked_by(letter: char, menu: HMENU) -> Option<(u32, bool)> {
    let count = u32::try_from(unsafe { GetMenuItemCount(Some(menu)) }).ok()?;
    let is_it = |place: &u32| text(menu, *place, MF_BYPOSITION).to_lowercase().starts_with(&letter.to_lowercase().to_string());
    let all = (0..count).filter(is_it).collect::<Vec<_>>();
    let now = (0..count).find(|place| unsafe { GetMenuState(menu, *place, MF_BYPOSITION) } & MF_HILITE.0 != 0);
    let next = all.iter().find(|place| now.is_some_and(|now| **place > now)).or(all.first())?;
    Some((*next, all.len() == 1))
}

fn fill(menu: HMENU, entries: &[Entry]) {
    unsafe {
        for (place, Entry { id, text, checked }) in entries.iter().enumerate() {
            let mut words = wide(text);
            let info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_STRING,
                fType: if *id == 0 { MFT_OWNERDRAW | MFT_SEPARATOR } else { MFT_OWNERDRAW },
                fState: if *checked { MFS_CHECKED } else { MFS_ENABLED },
                wID: *id as u32,
                // For screen readers, and to have it when it's painted.
                dwTypeData: PWSTR(words.as_mut_ptr()),
                ..Default::default()
            };
            _ = InsertMenuItemW(menu, place as u32, true, &info);
        }
    }
}

/// The same from anywhere: with a window of its own, and the user's gets the keyboard back.
pub fn pick_alone(entries: &[Entry]) -> usize {
    unsafe extern "system" fn answer(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        on_message(message, wparam, lparam).unwrap_or_else(|| unsafe { DefWindowProcW(window, message, wparam, lparam) })
    }
    let class = w!("KitesurfMenu");
    unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default().into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(answer), hInstance: instance, lpszClassName: class, ..Default::default() });
        let before = GetForegroundWindow();
        let made = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None);
        let Ok(window) = made else { return 0 };
        let picked = pick(window, entries, TPM_LEFTALIGN);
        // Unless they've gone somewhere else to close it.
        if GetForegroundWindow() == window {
            _ = SetForegroundWindow(before);
        }
        _ = DestroyWindow(window);
        picked
    }
}

/// Shows the menu at the mouse, and waits. 0 if nothing was picked. The window has to pass its messages to
/// `on_message`.
pub fn pick(window: HWND, entries: &[Entry], side: TRACK_POPUP_MENU_FLAGS) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let mut at = POINT::default();
        _ = GetCursorPos(&mut at);
        let (mut dpi, mut same) = (96, 96);
        _ = GetDpiForMonitor(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        LOOK.set(Some(Look::new(dpi as i32, entries)));
        fill(menu, entries);
        let black = CreateSolidBrush(BACK);
        let info = MENUINFO { cbSize: size_of::<MENUINFO>() as u32, fMask: MIM_BACKGROUND, hbrBack: black, ..Default::default() };
        _ = SetMenuInfo(menu, &info);
        // Without this, clicking elsewhere wouldn't close the menu.
        _ = SetForegroundWindow(window);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | side, at.x, at.y, None, window, None);
        _ = DeleteObject(black.into());
        LOOK.take();
        chosen.0 as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<Entry> {
        let checked = Entry { checked: true, ..Entry::new(2, "Start with Windows") };
        vec![Entry::new(1, "Open\tAlt+W"), checked, Entry::new(3, "Settings"), Entry::line(), Entry::new(4, "Exit")]
    }

    #[test]
    fn letters_pick_like_in_any_menu() {
        let menu = unsafe { CreatePopupMenu() }.unwrap();
        fill(menu, &entries());
        assert_eq!(unsafe { GetMenuItemCount(Some(menu)) }, 5);
        assert_eq!(text(menu, 2, MF_BYCOMMAND), "Start with Windows", "for screen readers");
        assert_eq!(picked_by('e', menu), Some((4, true)));
        assert_eq!(picked_by('S', menu), Some((1, false)));
        assert_eq!(picked_by('x', menu), None);
        unsafe { _ = DestroyMenu(menu) };
    }

    /// Painted into memory, line by line, as Windows asks for it.
    #[test]
    fn is_black_with_white_words() {
        let entries = entries();
        let menu = unsafe { CreatePopupMenu() }.unwrap();
        fill(menu, &entries);
        LOOK.set(Some(Look::new(96, &entries)));
        let (wide, tall) = (260, HEIGHT);
        for (place, entry) in entries.iter().enumerate() {
            let mut size = MEASUREITEMSTRUCT { CtlType: ODT_MENU, itemID: entry.id as u32, ..Default::default() };
            on_message(WM_MEASUREITEM, WPARAM(0), LPARAM((&raw mut size) as isize)).unwrap();
            assert_eq!(size.itemHeight as i32, if entry.id == 0 { LINE_HEIGHT } else { HEIGHT });
            assert!(size.itemWidth > 100 && size.itemWidth < 400, "{}", size.itemWidth);
            let light = unsafe {
                let screen = GetDC(None);
                let (to, bitmap) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, wide, tall));
                SelectObject(to, bitmap.into());
                let item = DRAWITEMSTRUCT {
                    CtlType: ODT_MENU,
                    itemID: entry.id as u32,
                    itemState: if entry.checked { ODS_CHECKED } else { Default::default() },
                    hwndItem: HWND(menu.0),
                    hDC: to,
                    rcItem: RECT { left: 0, top: 0, right: wide, bottom: tall },
                    ..Default::default()
                };
                on_message(WM_DRAWITEM, WPARAM(0), LPARAM((&raw const item) as isize)).unwrap();
                let at = |place: i32| (GetPixel(to, place % wide, place / wide).0 & 0xFF) as u8;
                let light = (0..wide * tall).map(at).collect::<Vec<_>>();
                _ = DeleteDC(to);
                _ = DeleteObject(bitmap.into());
                ReleaseDC(None, screen);
                light
            };
            let count = |is_it: fn(u8) -> bool, columns: std::ops::Range<usize>| {
                light.chunks(wide as usize).flat_map(|row| &row[columns.clone()]).filter(|light| is_it(**light)).count()
            };
            let all = 0..wide as usize;
            assert!(count(|light| light == 0, all.clone()) > light.len() * 3 / 4, "line {place} is black");
            assert_eq!(count(|light| light > 200, all) > 10, entry.id != 0, "line {place} has white words");
            let right = count(|light| light > 60, 200..wide as usize);
            assert_eq!(right > 5, entry.checked || entry.text.contains('\t'), "line {place} on the right");
        }
        LOOK.take();
        unsafe { _ = DestroyMenu(menu) };
    }
}
