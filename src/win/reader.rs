//! Reads a window's controls through UI Automation, the way screen readers do. That's far lighter than
//! looking at pictures, and gives exact places and names.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Ole::{SafeArrayDestroy, SafeArrayGetElement, SafeArrayGetLBound, SafeArrayGetUBound};
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface, Result};

use super::windows_list as windows_;
use crate::screen::{Control, Role};

const ROLES: &[(UIA_CONTROLTYPE_ID, Role)] = &[
    (UIA_ButtonControlTypeId, Role::Button),
    (UIA_SplitButtonControlTypeId, Role::Button),
    (UIA_CheckBoxControlTypeId, Role::Check),
    (UIA_RadioButtonControlTypeId, Role::Choice),
    (UIA_ComboBoxControlTypeId, Role::Combo),
    (UIA_EditControlTypeId, Role::Edit),
    // Some editors, Notepad's too, call the page itself a document. Web pages do as well; see `control`.
    (UIA_DocumentControlTypeId, Role::Edit),
    (UIA_SpinnerControlTypeId, Role::Edit),
    (UIA_ListItemControlTypeId, Role::Item),
    (UIA_TreeItemControlTypeId, Role::Item),
    (UIA_DataItemControlTypeId, Role::Item),
    (UIA_HyperlinkControlTypeId, Role::Link),
    (UIA_MenuItemControlTypeId, Role::Menu),
    (UIA_SliderControlTypeId, Role::Slider),
    (UIA_TabItemControlTypeId, Role::Tab),
    (UIA_TextControlTypeId, Role::Text),
];

/// A hung app may not hold everything up for longer than this, in milliseconds.
const PATIENCE: u32 = 3000;

pub struct Reader {
    automation: IUIAutomation,
    wanted: IUIAutomationCondition,
    page: IUIAutomationCondition,
    details: IUIAutomationCacheRequest,
    /// What's needed on the way from one to the next.
    steps: IUIAutomationCacheRequest,
    walker: IUIAutomationTreeWalker,
}

/// What has the keyboard.
#[derive(Default)]
pub struct Focus {
    pub name: String,
    pub password: bool,
    /// What's in it, if it's a field that says so. Never a password.
    pub text: String,
}

impl Reader {
    /// The thread has to have a `Com`.
    pub fn new() -> Result<Self> {
        unsafe {
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(newer) = automation.cast::<IUIAutomation2>() {
                _ = newer.SetConnectionTimeout(PATIENCE);
                _ = newer.SetTransactionTimeout(PATIENCE);
                // Pressing a control would otherwise bring its window to the front.
                _ = newer.SetAutoSetFocus(false);
            }
            let kinds = ROLES
                .iter()
                .map(|(kind, _)| automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0)).map(Some))
                .collect::<Result<Vec<_>>>()?;
            let visible = automation.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
            let enabled = automation.CreatePropertyCondition(UIA_IsEnabledPropertyId, &VARIANT::from(true))?;
            let usable = automation.CreateAndCondition(&visible, &enabled)?;
            let wanted = automation.CreateAndCondition(&usable, &automation.CreateOrConditionFromNativeArray(&kinds)?)?;
            let page =
                automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0))?;
            let details = automation.CreateCacheRequest()?;
            for property in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_HasKeyboardFocusPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ValueValuePropertyId,
                UIA_ValueIsReadOnlyPropertyId,
                UIA_ToggleToggleStatePropertyId,
                UIA_SelectionItemIsSelectedPropertyId,
            ] {
                details.AddProperty(property)?;
            }
            let steps = details.Clone()?;
            steps.AddProperty(UIA_IsOffscreenPropertyId)?;
            steps.AddProperty(UIA_IsEnabledPropertyId)?;
            let walker = automation.ControlViewWalker()?;
            Ok(Self { automation, wanted, page, details, steps, walker })
        }
    }

    /// The controls of a window, any menus over it first. Each control's `source` is its place in the
    /// second list.
    pub fn read(&self, window: HWND) -> (Vec<Control>, Vec<IUIAutomationElement>) {
        let (mut controls, mut elements) = (Vec::new(), Vec::new());
        for window in windows_::popups(window).into_iter().chain([window]) {
            _ = self.read_one(window, &mut controls, &mut elements);
        }
        (controls, elements)
    }

    fn read_one(&self, window: HWND, controls: &mut Vec<Control>, elements: &mut Vec<IUIAutomationElement>) -> Result<()> {
        unsafe {
            if windows_::is_windows_ui(window) {
                let root = self.automation.ElementFromHandleBuildCache(window, &self.steps)?;
                let mut found = Vec::new();
                self.walk(&root, &mut Walk::new(), &mut found);
                for element in found {
                    if let Some(control) = control(&element, elements.len()) {
                        controls.push(control);
                        elements.push(element);
                    }
                }
                return Ok(());
            }
            let root = self.automation.ElementFromHandle(window)?;
            let found = root.FindAllBuildCache(TreeScope_Descendants, &self.wanted, &self.details)?;
            for index in 0..found.Length()? {
                let element = found.GetElement(index)?;
                if let Some(control) = control(&element, elements.len()) {
                    controls.push(control);
                    elements.push(element);
                }
            }
        }
        Ok(())
    }

    /// Everything in it that's wanted, step by step. In apps made with Windows' own newer controls, a list with the same
    /// thing in it twice says that the one after it is the first again. Asked for all at once, such an app never comes
    /// to an end, and freezes for good.
    fn walk(&self, parent: &IUIAutomationElement, walk: &mut Walk, found: &mut Vec<IUIAutomationElement>) {
        let mut next = unsafe { self.walker.GetFirstChildElementBuildCache(parent, &self.steps) };
        while let Ok(element) = next {
            if !walk.goes_on(unsafe { runtime_id(&element) }) {
                return;
            }
            if is_wanted(&element) {
                found.push(element.clone());
            }
            self.walk(&element, walk, found);
            next = unsafe { self.walker.GetNextSiblingElementBuildCache(&element, &self.steps) };
        }
    }

    /// Whether a browser has listed what's on its page yet. Asking is also what makes it start.
    pub fn page_is_listed(&self, window: HWND) -> bool {
        let listed = || unsafe {
            let root = self.automation.ElementFromHandle(window)?;
            let page = root.FindFirst(TreeScope_Descendants, &self.page)?;
            self.automation.RawViewWalker()?.GetFirstChildElement(&page)
        };
        listed().is_ok()
    }

    pub fn focus(&self) -> Focus {
        described(unsafe { self.automation.GetFocusedElementBuildCache(&self.details) })
    }

    /// The same for a field that has the keyboard only within its own window.
    pub fn focus_on(&self, field: &IUIAutomationElement) -> Focus {
        described(unsafe { field.BuildUpdatedCache(&self.details) })
    }
}

/// What has been seen on the way through a window.
struct Walk {
    seen: HashSet<Vec<i32>>,
    began: Instant,
}

impl Walk {
    fn new() -> Self {
        Self { seen: HashSet::new(), began: Instant::now() }
    }

    /// Whether there's any sense in going on after this one: it wasn't there before, and there's time left.
    fn goes_on(&mut self, id: Option<Vec<i32>>) -> bool {
        const MOST: usize = 3000;
        const LONGEST: Duration = Duration::from_secs(2);
        id.is_some_and(|id| self.seen.insert(id)) && self.seen.len() < MOST && self.began.elapsed() < LONGEST
    }
}

unsafe fn runtime_id(element: &IUIAutomationElement) -> Option<Vec<i32>> {
    let id = unsafe { element.GetRuntimeId() }.ok()?;
    let numbers = unsafe {
        let (first, last) = (SafeArrayGetLBound(id, 1).ok()?, SafeArrayGetUBound(id, 1).ok()?);
        let number = |at: i32| {
            let mut number = 0i32;
            SafeArrayGetElement(id, &at, (&raw mut number).cast()).ok().map(|()| number)
        };
        (first..=last).map(number).collect::<Option<Vec<_>>>()
    };
    unsafe { _ = SafeArrayDestroy(id) };
    numbers.filter(|numbers| !numbers.is_empty())
}

/// The same as the condition that other windows look for by themselves.
fn is_wanted(element: &IUIAutomationElement) -> bool {
    unsafe {
        let is_kind = element.CachedControlType().is_ok_and(|kind| ROLES.iter().any(|(wanted, _)| *wanted == kind));
        is_kind
            && element.CachedIsOffscreen().is_ok_and(|is| !is.as_bool())
            && element.CachedIsEnabled().is_ok_and(|is| is.as_bool())
    }
}

fn described(element: Result<IUIAutomationElement>) -> Focus {
    element.map_or_else(
        |_| Focus::default(),
        |element| unsafe {
            // Not knowing counts as a password here, so that none is ever shown.
            let hidden = element.CachedIsPassword().map_or(true, |is| is.as_bool());
            let value = element.GetCachedPropertyValue(UIA_ValueValuePropertyId).ok().filter(|_| !hidden);
            Focus {
                name: text(element.CachedName()),
                password: element.CachedIsPassword().is_ok_and(|is| is.as_bool()),
                text: value.map_or_else(String::new, |value| written(&value)),
            }
        },
    )
}

/// Where to click a control right now; it may have moved since it was read.
pub fn place(element: &IUIAutomationElement) -> Option<(i32, i32)> {
    unsafe {
        let rect = crate::screen::Rect::from(element.CurrentBoundingRectangle().ok()?).overlap(windows_::whole_screen());
        let mut point = POINT::default();
        // A link over two lines has a middle that isn't part of it; its clickable point is.
        if element.GetClickablePoint(&mut point).is_ok_and(|found| found.as_bool()) {
            return Some((point.x, point.y));
        }
        (!rect.is_empty()).then(|| rect.center())
    }
}

fn text(text: Result<BSTR>) -> String {
    text.map_or_else(|_| String::new(), |text| String::from_utf16_lossy(&text))
}

/// The text in a value, or nothing if it holds something else.
fn written(value: &VARIANT) -> String {
    unsafe {
        let inner = &value.Anonymous.Anonymous;
        if inner.vt == VT_BSTR { String::from_utf16_lossy(&inner.Anonymous.bstrVal) } else { String::new() }
    }
}

fn control(element: &IUIAutomationElement, source: usize) -> Option<Control> {
    unsafe {
        let property = |id| element.GetCachedPropertyValue(id).ok();
        let flag = |id| property(id).and_then(|value| bool::try_from(&value).ok());
        let kind = element.CachedControlType().ok()?;
        let role = ROLES.iter().find(|(id, _)| *id == kind)?.1;
        // A web page or anything else that can't be typed in.
        if kind == UIA_DocumentControlTypeId && flag(UIA_ValueIsReadOnlyPropertyId) != Some(false) {
            return None;
        }
        let password = element.CachedIsPassword().is_ok_and(|is| is.as_bool());
        let typed = || property(UIA_ValueValuePropertyId).map_or_else(String::new, |value| written(&value));
        let selected = || flag(UIA_SelectionItemIsSelectedPropertyId) == Some(true);
        let value = match role {
            Role::Edit if password => "password, only the user types here".into(),
            Role::Edit | Role::Combo | Role::Slider => typed(),
            Role::Check => {
                let state = property(UIA_ToggleToggleStatePropertyId).and_then(|value| i32::try_from(&value).ok());
                if state == Some(1) { "on".into() } else { "off".into() }
            }
            Role::Choice | Role::Tab | Role::Item if selected() => "selected".into(),
            _ => String::new(),
        };
        Some(Control {
            role,
            name: text(element.CachedName()),
            value,
            rect: element.CachedBoundingRectangle().ok()?.into(),
            focused: element.CachedHasKeyboardFocus().is_ok_and(|is| is.as_bool()),
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_through_a_window_ends_where_it_repeats() {
        let mut walk = Walk::new();
        assert!(walk.goes_on(Some(vec![42, 1])) && walk.goes_on(Some(vec![42, 2])));
        assert!(!walk.goes_on(Some(vec![42, 2])), "it's the one after itself");
        assert!(!walk.goes_on(None), "one that doesn't say which it is could be any");
    }
}
