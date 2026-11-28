//! UIA reads against a topmost window this test creates with a button, an edit and a password
//! edit. No input is sent; the one foreground test asserts our window is in front first.
#![cfg(windows)]

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use teko_win::{foreground, uia};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

static PASSWORD: AtomicIsize = AtomicIsize::new(0);
static CLICKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());

unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_ACTIVATE && wp.0 & 0xFFFF != 0 {
        // Keep focus on the password edit whenever the window is activated.
        let _ = SetFocus(Some(HWND(PASSWORD.load(Ordering::SeqCst) as *mut _)));
        return LRESULT(0);
    }
    if m == WM_COMMAND && wp.0 & 0xFFFF == 101 {
        CLICKS.fetch_add(1, Ordering::SeqCst);
        return LRESULT(0);
    }
    DefWindowProcW(h, m, wp, lp)
}

struct Win {
    hwnd: isize,
    button: isize,
    edit: isize,
    password: isize,
    tid: u32,
    join: Option<JoinHandle<()>>,
}
impl Drop for Win {
    fn drop(&mut self) {
        let _ = unsafe { PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.join.take().map(JoinHandle::join);
    }
}

fn child(parent: HWND, class: PCWSTR, text: PCWSTR, style: u32, id: usize, y: i32) -> HWND {
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            text,
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(style),
            10,
            y,
            200,
            28,
            Some(parent),
            Some(HMENU(id as *mut _)),
            None,
            None,
        )
        .unwrap()
    }
}

fn win() -> Win {
    let (tx, rx) = mpsc::channel();
    let join = thread::spawn(move || unsafe {
        let inst = GetModuleHandleW(None).unwrap();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: w!("TekoUiaTest"),
            ..Default::default()
        });
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            w!("TekoUiaTest"),
            w!("Teko UIA test"),
            WS_OVERLAPPEDWINDOW,
            120,
            120,
            300,
            200,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .unwrap();
        let button = child(h, w!("BUTTON"), w!("Send"), 0, 101, 10);
        let edit = child(h, w!("EDIT"), w!("hello"), 0, 102, 50);
        let password = child(h, w!("EDIT"), w!("secret"), ES_PASSWORD as u32, 103, 90);
        PASSWORD.store(password.0 as isize, Ordering::SeqCst);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        tx.send([h, button, edit, password].map(|x| x.0 as isize))
            .unwrap();
        tx.send([GetCurrentThreadId() as isize; 4]).unwrap();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(h);
    });
    let [hwnd, button, edit, password] = rx.recv().unwrap();
    let tid = rx.recv().unwrap()[0] as u32;
    thread::sleep(Duration::from_millis(200));
    Win {
        hwnd,
        button,
        edit,
        password,
        tid,
        join: Some(join),
    }
}

#[test]
fn snapshot_lists_controls_with_password_flag() {
    let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = win();
    let nodes = uia::snapshot(w.hwnd, 50).unwrap();
    assert_eq!(nodes[0].depth, 0);
    assert_eq!(nodes[0].control_type, "Window");
    assert_eq!(nodes[0].name, "Teko UIA test");
    let find = |id: &str| {
        nodes
            .iter()
            .find(|n| n.automation_id == id)
            .unwrap_or_else(|| panic!("no node {id} in {nodes:#?}"))
    };
    let (b, e, p) = (find("101"), find("102"), find("103"));
    assert_eq!(
        (b.control_type, b.name.as_str(), b.depth),
        ("Button", "Send", 1)
    );
    assert_eq!((e.control_type, e.is_password), ("Edit", false));
    assert_eq!((p.control_type, p.is_password), ("Edit", true));
    assert!(b.is_enabled && b.rect.w == 200 && b.rect.h == 28, "{b:?}");
    assert!(!nodes.iter().any(|n| n.name.contains("secret")));
    assert_eq!(uia::snapshot(w.hwnd, 2).unwrap().len(), 2);
}

#[test]
fn password_checks_by_handle_and_point() {
    let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = win();
    assert!(uia::is_password_field(w.password).unwrap());
    assert!(!uia::is_password_field(w.edit).unwrap());
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(w.button as *mut _), &mut r) }.unwrap();
    let at = uia::element_at((r.left + r.right) / 2, (r.top + r.bottom) / 2).unwrap();
    assert_eq!((at.control_type, at.name.as_str()), ("Button", "Send"));
}

#[test]
fn focused_password_field_is_detected_when_our_window_is_in_front() {
    let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = win();
    foreground::restore(w.hwnd, Duration::from_millis(500));
    assert_eq!(
        foreground::get(),
        w.hwnd,
        "test window is not the foreground window; refusing to go on"
    );
    assert!(uia::focused_is_password().unwrap());
    let front = uia::snapshot_foreground(10).unwrap();
    assert_eq!(front[0].name, "Teko UIA test");
}

/// How much of each open app UI Automation can read, and how fast. Prints only the program name,
/// counts and timings (never a title or a label). Run:
/// cargo test --release -p teko-win --test uia uia_coverage_of_open_windows -- --ignored --nocapture
#[test]
#[ignore]
fn uia_coverage_of_open_windows() {
    unsafe extern "system" fn collect(h: HWND, l: LPARAM) -> windows::core::BOOL {
        let v = &mut *(l.0 as *mut Vec<isize>);
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        if IsWindowVisible(h).as_bool()
            && GetWindowTextLengthW(h) > 0
            && ex & WS_EX_TOOLWINDOW.0 == 0
            && r.right - r.left > 100
            && r.bottom - r.top > 60
        {
            v.push(h.0 as isize);
        }
        true.into()
    }
    let mut wins: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut wins as *mut _ as isize));
    }
    let interactive = [
        "Button",
        "Edit",
        "CheckBox",
        "ComboBox",
        "MenuItem",
        "TabItem",
        "ListItem",
        "Hyperlink",
        "RadioButton",
        "SplitButton",
        "TreeItem",
        "Slider",
    ];
    let mut seen = std::collections::HashSet::new();
    println!(
        "{:<22} {:>6} {:>7} {:>9} {:>8}",
        "program", "nodes", "named", "actionable", "ms"
    );
    for h in wins {
        let name = foreground::process_name(h).unwrap_or_else(|| "?".into());
        if !seen.insert(name.clone()) {
            continue;
        }
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let r = uia::snapshot(h, 1500);
            let _ = tx.send((r, t0.elapsed()));
        });
        match rx.recv_timeout(Duration::from_secs(6)) {
            Ok((Ok(nodes), took)) => {
                let named = nodes.iter().filter(|n| !n.name.trim().is_empty()).count();
                let act = nodes
                    .iter()
                    .filter(|n| interactive.contains(&n.control_type) && !n.name.trim().is_empty())
                    .count();
                println!(
                    "{name:<22} {:>6} {named:>7} {act:>9} {:>8}",
                    nodes.len(),
                    took.as_millis()
                );
            }
            Ok((Err(e), _)) => println!("{name:<22} error {e}"),
            Err(_) => println!("{name:<22} timed out after 6 s"),
        }
    }
}

#[test]
fn press_finds_a_button_by_name_in_any_case_and_clicks_it_without_the_mouse() {
    let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = win();
    let before = CLICKS.load(Ordering::SeqCst);
    let r = uia::press(w.hwnd, "send").unwrap();
    assert_eq!(
        r,
        uia::Pressed::Done {
            name: "Send".into(),
            how: "pressed"
        }
    );
    thread::sleep(Duration::from_millis(150));
    assert_eq!(
        CLICKS.load(Ordering::SeqCst),
        before + 1,
        "the window got exactly one click"
    );
    // a part of the name is enough
    assert!(matches!(
        uia::press(w.hwnd, "Sen").unwrap(),
        uia::Pressed::Done { .. }
    ));
}

/// A topmost click-through window over the whole screen, like the guide overlay, with its own
/// message loop so UIA can talk to it.
fn veil() -> Win {
    let (tx, rx) = mpsc::channel();
    let join = thread::spawn(move || unsafe {
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Teko veil test"),
            WS_POPUP,
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let _ =
            SetLayeredWindowAttributes(h, windows::Win32::Foundation::COLORREF(0), 1, LWA_ALPHA);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        tx.send((h.0 as isize, GetCurrentThreadId())).unwrap();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(h);
    });
    let (hwnd, tid) = rx.recv().unwrap();
    thread::sleep(Duration::from_millis(200));
    Win {
        hwnd,
        button: 0,
        edit: 0,
        password: 0,
        tid,
        join: Some(join),
    }
}

#[test]
fn press_at_reaches_the_control_under_the_guide_overlay() {
    let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = win();
    let _v = veil();
    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(w.button as *mut _), &mut r) }.unwrap();
    let before = CLICKS.load(Ordering::SeqCst);
    let got = uia::press_at(
        w.hwnd,
        (r.left + r.right) / 2,
        (r.top + r.bottom) / 2,
        "Send",
    )
    .unwrap();
    assert!(matches!(got, uia::Pressed::Done { .. }), "{got:?}");
    thread::sleep(Duration::from_millis(150));
    assert_eq!(CLICKS.load(Ordering::SeqCst), before + 1);
    // the right name somewhere else in the window is not this control: no press
    let far = uia::press_at(w.hwnd, r.left - 500, r.top - 500, "Send").unwrap();
    assert!(matches!(far, uia::Pressed::NotFound { .. }), "{far:?}");
}

#[test]
fn press_says_what_it_did_find_when_the_name_is_not_there() {
    let _s = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let w = win();
    let before = CLICKS.load(Ordering::SeqCst);
    match uia::press(w.hwnd, "Save as").unwrap() {
        uia::Pressed::NotFound { seen } => assert!(seen.iter().any(|n| n == "Send"), "{seen:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(CLICKS.load(Ordering::SeqCst), before, "nothing was clicked");
}

#[test]
fn name_matching_prefers_exact_then_start_then_inside() {
    assert_eq!(uia::name_score("Save", "save"), 3);
    assert_eq!(uia::name_score("Save as...", "save"), 2);
    assert_eq!(uia::name_score("Auto Save", "save"), 1);
    assert_eq!(uia::name_score("Open", "save"), 0);
    assert_eq!(uia::name_score("", "save"), 0);
    assert_eq!(uia::name_score("Save", ""), 0);
}
