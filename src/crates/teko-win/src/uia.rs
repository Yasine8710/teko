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
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern,
    IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_SelectionItemPatternId,
    UIA_TogglePatternId,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiNode {
    pub name: String,
    /// UIA programmatic name without "ControlTypeId", e.g. "Button", "Edit"; "Unknown" otherwise.
    pub control_type: &'static str,
    pub rect: Rect,
    pub is_password: bool,
    pub is_enabled: bool,
    pub automation_id: String,
    /// Scrolled out of view or hidden (a web page's content below the fold, for one).
    pub is_offscreen: bool,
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
            is_offscreen: e.CurrentIsOffscreen().is_ok_and(|b| b.as_bool()),
            depth,
        })
    }
}

/// Up to `max_nodes` elements of window `h` in the control view, depth-first, root first.
/// Elements that vanish mid-walk are skipped.
pub fn snapshot(h: isize, max_nodes: usize) -> Result<Vec<UiNode>> {
    walk(h, max_nodes, false)
}

/// [`snapshot`] of only what can be seen: an off-screen element is left out with everything in
/// it, so a long web page spends the budget on the part in view, not on what is scrolled away.
pub fn snapshot_visible(h: isize, max_nodes: usize) -> Result<Vec<UiNode>> {
    walk(h, max_nodes, true)
}

fn walk(h: isize, max_nodes: usize, visible: bool) -> Result<Vec<UiNode>> {
    with_uia(|uia| unsafe {
        let walker = uia.ControlViewWalker()?;
        let mut out = Vec::new();
        let mut stack = vec![(uia.ElementFromHandle(hwnd(h))?, 0u32)];
        while let Some((e, depth)) = stack.pop() {
            if out.len() >= max_nodes {
                break;
            }
            match node(&e, depth) {
                Ok(n) if visible && n.is_offscreen && depth > 0 => continue,
                Ok(n) => out.push(n),
                Err(_) => {}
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

/// What pressing a control by name did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pressed {
    /// Pressed it: the control's own name, and how ("pressed", "toggled", "selected", "opened").
    Done { name: String, how: &'static str },
    /// Nothing in the window has that name; a few names that are there, to try again with.
    NotFound { seen: Vec<String> },
    /// The control is a password field: never pressed.
    Password,
}

/// Control types a person means by "press" or "click".
const PRESSABLE: [&str; 12] = [
    "Button",
    "CheckBox",
    "Hyperlink",
    "ListItem",
    "MenuItem",
    "RadioButton",
    "SplitButton",
    "TabItem",
    "TreeItem",
    "ComboBox",
    "DataItem",
    "Custom",
];

/// How well `name` matches `wanted`: 3 exact, 2 starts with, 1 contains, 0 no (case ignored).
pub fn name_score(name: &str, wanted: &str) -> u8 {
    let (n, q) = (name.trim().to_lowercase(), wanted.trim().to_lowercase());
    if q.is_empty() || n.is_empty() {
        0
    } else if n == q {
        3
    } else if n.starts_with(&q) {
        2
    } else if n.contains(&q) {
        1
    } else {
        0
    }
}

/// Presses the control named `wanted` in window `h` without moving the mouse: the best match
/// among buttons, links, menu items, tabs and the like, using the control's own Invoke, Toggle,
/// Select or Expand action. Reads at most 3000 controls.
pub fn press(h: isize, wanted: &str) -> Result<Pressed> {
    with_uia(|uia| unsafe {
        let walker = uia.ControlViewWalker()?;
        let mut stack = vec![uia.ElementFromHandle(hwnd(h))?];
        let mut best: Option<(u8, usize, IUIAutomationElement, String)> = None;
        let mut seen = Vec::new();
        let mut visited = 0usize;
        while let Some(e) = stack.pop() {
            visited += 1;
            if visited > 3000 {
                break;
            }
            if let (Ok(name), Ok(ct)) = (e.CurrentName(), e.CurrentControlType()) {
                let name = name.to_string();
                let ct = control_type_name(ct.0);
                let usable = e.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                    && !e.CurrentIsOffscreen().is_ok_and(|b| b.as_bool());
                if PRESSABLE.contains(&ct) && usable && !name.trim().is_empty() {
                    if seen.len() < 30 {
                        seen.push(name.clone());
                    }
                    let score = name_score(&name, wanted);
                    if score > 0
                        && best.as_ref().is_none_or(|(s, len, _, _)| {
                            (score, std::cmp::Reverse(name.len())) > (*s, std::cmp::Reverse(*len))
                        })
                    {
                        best = Some((score, name.len(), e.clone(), name.clone()));
                    }
                }
            }
            let mut kids = Vec::new();
            let mut child = walker.GetFirstChildElement(&e).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                kids.push(c);
            }
            stack.extend(kids.into_iter().rev());
        }
        let Some((_, _, e, name)) = best else {
            return Ok(Pressed::NotFound { seen });
        };
        if e.CurrentIsPassword().is_ok_and(|b| b.as_bool()) {
            return Ok(Pressed::Password);
        }
        Ok(match act(&e)? {
            Some(how) => Pressed::Done { name, how },
            None => Pressed::NotFound { seen },
        })
    })
}

/// Uses the control's own Invoke, Toggle, Select or Expand action. None when it has none.
unsafe fn act(e: &IUIAutomationElement) -> Result<Option<&'static str>> {
    Ok(Some(
        if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
            p.Invoke()?;
            "pressed"
        } else if let Ok(p) =
            e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
        {
            p.Toggle()?;
            "toggled"
        } else if let Ok(p) =
            e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            p.Select()?;
            "selected"
        } else if let Ok(p) =
            e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
        {
            p.Expand()?;
            "opened"
        } else {
            return Ok(None);
        },
    ))
}

/// Presses the control of window `h` that covers screen point (x, y) and whose name starts with
/// `wanted`, without moving the mouse: the smallest such control that has an action (a label
/// inside a button falls through to the button). It reads the window's own tree, so a window on
/// top (the guide overlay) cannot get in the way. Anything else, including a password field, is
/// NotFound: better no press than the wrong one. Reads at most 3000 controls.
pub fn press_at(h: isize, x: i32, y: i32, wanted: &str) -> Result<Pressed> {
    with_uia(|uia| unsafe {
        let walker = uia.ControlViewWalker()?;
        let mut stack = vec![uia.ElementFromHandle(hwnd(h))?];
        let mut hits: Vec<(i64, IUIAutomationElement)> = Vec::new();
        let mut visited = 0usize;
        while let Some(e) = stack.pop() {
            visited += 1;
            if visited > 3000 {
                break;
            }
            let r = e.CurrentBoundingRectangle().unwrap_or_default();
            let over = (r.left..=r.right).contains(&x) && (r.top..=r.bottom).contains(&y);
            if over
                && e
                    .CurrentName()
                    .is_ok_and(|n| name_score(&n.to_string(), wanted) >= 2) // 2: the guide cuts long names
                && e.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                && !e.CurrentIsPassword().is_ok_and(|b| b.as_bool())
            {
                let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
                hits.push((area, e.clone()));
            }
            let mut child = walker.GetFirstChildElement(&e).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                stack.push(c);
            }
        }
        hits.sort_by_key(|(area, _)| *area);
        for (_, e) in &hits {
            if let Some(how) = act(e)? {
                return Ok(Pressed::Done {
                    name: wanted.to_string(),
                    how,
                });
            }
        }
        Ok(Pressed::NotFound { seen: Vec::new() })
    })
}

/// The tabs of browser window `h` (names, in order), without reading the pages: page content
/// (Document) is skipped. Reads at most 1500 controls.
pub fn tabs(h: isize) -> Result<Vec<String>> {
    tab_walk(h, None).map(|(names, _)| names)
}

/// Selects tab number `index` (from 0, in the order `tabs` lists them) of window `h` with the
/// tab's own Select action, without moving the mouse. By place, not name: Chrome adds a memory
/// figure to a tab's name that changes. False when there is no such tab.
pub fn select_tab(h: isize, index: usize) -> Result<bool> {
    tab_walk(h, Some(index)).map(|(_, done)| done)
}

fn tab_walk(h: isize, select: Option<usize>) -> Result<(Vec<String>, bool)> {
    with_uia(|uia| unsafe {
        let walker = uia.ControlViewWalker()?;
        let mut stack = vec![uia.ElementFromHandle(hwnd(h))?];
        let (mut names, mut visited) = (Vec::new(), 0usize);
        while let Some(e) = stack.pop() {
            visited += 1;
            if visited > 1500 {
                break;
            }
            let ct = e
                .CurrentControlType()
                .map_or("Unknown", |c| control_type_name(c.0));
            if ct == "Document" {
                continue;
            }
            if ct == "TabItem" {
                let name = e.CurrentName().map(|n| n.to_string()).unwrap_or_default();
                if name.trim().is_empty() {
                    continue;
                }
                if select == Some(names.len()) {
                    let p = e.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )?;
                    p.Select()?;
                    return Ok((names, true));
                }
                names.push(name);
                continue;
            }
            let mut kids = Vec::new();
            let mut child = walker.GetFirstChildElement(&e).ok();
            while let Some(c) = child {
                child = walker.GetNextSiblingElement(&c).ok();
                kids.push(c);
            }
            stack.extend(kids.into_iter().rev());
        }
        Ok((names, false))
    })
}

/// Read-only probe: `cargo test -p teko-win --lib windows_and_tabs_probe -- --ignored --nocapture`.
#[cfg(test)]
#[test]
#[ignore]
fn windows_and_tabs_probe() {
    let t = std::time::Instant::now();
    let wins = foreground::windows();
    eprintln!("{} windows in {} ms", wins.len(), t.elapsed().as_millis());
    for (h, _, exe) in &wins {
        let t = std::time::Instant::now();
        let n = if ["chrome.exe", "msedge.exe", "firefox.exe", "brave.exe"]
            .contains(&exe.to_lowercase().as_str())
        {
            tabs(*h).map(|t| t.len() as i64).unwrap_or(-1)
        } else {
            -2
        };
        eprintln!("{exe} tabs={n} in {} ms", t.elapsed().as_millis());
    }
}

/// Tab probe on a dedicated test browser (scratch tab_probe.py starts it off screen with tabs
/// "Teko Alpha Probe" and "Teko Beta Probe"): lists the tabs and selects Beta.
#[cfg(test)]
#[test]
#[ignore]
fn tab_select_probe() {
    let (h, _, _) = foreground::windows()
        .into_iter()
        .find(|(_, t, _)| t.contains("Teko Alpha Probe") || t.contains("Teko Beta Probe"))
        .expect("the probe browser");
    let names = tabs(h).expect("tabs read");
    eprintln!("tabs: {names:?}");
    assert!(names.iter().any(|n| n.contains("Teko Beta Probe")));
    let beta = names
        .iter()
        .position(|n| n.contains("Teko Beta Probe"))
        .unwrap();
    assert!(select_tab(h, beta).expect("select"));
    std::thread::sleep(std::time::Duration::from_millis(400));
    let now = foreground::title(h);
    eprintln!("window title after: {}", now.contains("Teko Beta Probe"));
    assert!(
        now.contains("Teko Beta Probe"),
        "the Beta tab is the one shown"
    );
}
