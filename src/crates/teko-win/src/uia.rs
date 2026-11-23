//! UI Automation reads for the agent: a flat snapshot of a window's controls, the element under
//! a point, and password-field checks (the agent refuses to act on those).
//! shortcut: calls run on the caller's thread and rely on UIA's own cross-process timeouts; move
//! to a worker with recv_timeout (as capture does) if a hung app ever stalls the agent.
use crate::foreground::{self, hwnd};
use crate::screen::Rect;
use windows::core::Result;
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, IUIAutomationElement};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiNode {
    pub name: String,
    /// UIA programmatic name without "ControlTypeId", e.g. "Button", "Edit"; "Unknown" otherwise.
    pub control_type: &'static str,
    pub rect: Rect,
    pub is_password: bool,
    pub is_enabled: bool,
    pub automation_id: String,
    /// 0 for the root element, 1 for its children, and so on.
    pub depth: u32,
}

/// UIA_ButtonControlTypeId (50000) through UIA_AppBarControlTypeId (50040), in id order.
const CONTROL_TYPES: [&str; 41] = [
    "Button",
    "Calendar",
    "CheckBox",
    "ComboBox",
    "Edit",
    "Hyperlink",
    "Image",
    "ListItem",
    "List",
    "Menu",
    "MenuBar",
    "MenuItem",
    "ProgressBar",
    "RadioButton",
    "ScrollBar",
    "Slider",
    "Spinner",
    "StatusBar",
    "Tab",
    "TabItem",
    "Text",
    "ToolBar",
    "ToolTip",
    "Tree",
    "TreeItem",
    "Custom",
    "Group",
    "Thumb",
    "DataGrid",
    "DataItem",
    "Document",
    "SplitButton",
    "Window",
    "Pane",
    "Header",
    "HeaderItem",
    "Table",
    "TitleBar",
    "Separator",
    "SemanticZoom",
    "AppBar",
];

fn control_type_name(id: i32) -> &'static str {
    usize::try_from(id - 50000)
        .ok()
        .and_then(|i| CONTROL_TYPES.get(i))
        .copied()
        .unwrap_or("Unknown")
}

fn with_uia<T>(f: impl FnOnce(&IUIAutomation) -> Result<T>) -> Result<T> {
    let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let out = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }
        .and_then(|uia: IUIAutomation| f(&uia));
    if inited {
        unsafe { CoUninitialize() };
    }
    out
}

fn node(e: &IUIAutomationElement, depth: u32) -> Result<UiNode> {
    unsafe {
        let r = e.CurrentBoundingRectangle()?;
        Ok(UiNode {
            name: e.CurrentName()?.to_string(),
            control_type: control_type_name(e.CurrentControlType()?.0),
            rect: Rect {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
            },
            is_password: e.CurrentIsPassword()?.as_bool(),
            is_enabled: e.CurrentIsEnabled()?.as_bool(),
            automation_id: e.CurrentAutomationId()?.to_string(),
            depth,
        })
    }
}

/// Up to `max_nodes` elements of window `h` in the control view, depth-first, root first.
/// Elements that vanish mid-walk are skipped.
pub fn snapshot(h: isize, max_nodes: usize) -> Result<Vec<UiNode>> {
    with_uia(|uia| unsafe {
        let walker = uia.ControlViewWalker()?;
        let mut out = Vec::new();
        let mut stack = vec![(uia.ElementFromHandle(hwnd(h))?, 0u32)];
        while let Some((e, depth)) = stack.pop() {
            if out.len() >= max_nodes {
                break;
            }
            if let Ok(n) = node(&e, depth) {
                out.push(n);
            }
            // Push children last-to-first so the first child is visited next.
            let mut kids = Vec::new();
            let mut child = walker.GetFirstChildElement(&e).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                kids.push(c);
            }
            stack.extend(kids.into_iter().rev().map(|c| (c, depth + 1)));
        }
        Ok(out)
    })
}

/// [`snapshot`] of the current foreground window.
pub fn snapshot_foreground(max_nodes: usize) -> Result<Vec<UiNode>> {
    snapshot(foreground::get(), max_nodes)
}

/// The element under screen point (x, y), with depth 0.
pub fn element_at(x: i32, y: i32) -> Result<UiNode> {
    with_uia(|uia| unsafe { node(&uia.ElementFromPoint(POINT { x, y })?, 0) })
}

/// Whether window `h` (usually a child edit control) is a password field.
pub fn is_password_field(h: isize) -> Result<bool> {
    with_uia(|uia| unsafe {
        Ok(uia
            .ElementFromHandle(hwnd(h))?
            .CurrentIsPassword()?
            .as_bool())
    })
}

/// Whether the element with keyboard focus is a password field.
pub fn focused_is_password() -> Result<bool> {
    with_uia(|uia| unsafe { Ok(uia.GetFocusedElement()?.CurrentIsPassword()?.as_bool()) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_control_type_ids() {
        assert_eq!(control_type_name(50000), "Button");
        assert_eq!(control_type_name(50004), "Edit");
        assert_eq!(control_type_name(50032), "Window");
        assert_eq!(control_type_name(50040), "AppBar");
        assert_eq!(control_type_name(50041), "Unknown");
        assert_eq!(control_type_name(0), "Unknown");
    }
}
