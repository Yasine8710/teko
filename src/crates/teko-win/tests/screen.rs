//! Captures a region of a topmost, never-activated window this test paints a known colour.
//! Pixels stay in memory; nothing is written to disk.
#![cfg(windows)]

use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use teko_win::screen;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, UpdateWindow, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

/// (b, g, r) painted by the test window.
const COLOUR: (u8, u8, u8) = (0x56, 0x34, 0x12);

#[test]
fn captures_own_window_colour() {
    let (tx, rx) = mpsc::channel();
    let join = thread::spawn(move || unsafe {
        let inst = GetModuleHandleW(None).unwrap();
        let brush = CreateSolidBrush(COLORREF(
            COLOUR.2 as u32 | (COLOUR.1 as u32) << 8 | (COLOUR.0 as u32) << 16,
        ));
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: inst.into(),
            lpszClassName: w!("TekoScreenTest"),
            hbrBackground: HBRUSH(brush.0),
            ..Default::default()
        };
        RegisterClassW(&class);
        let h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("TekoScreenTest"),
            w!("teko screen test"),
            WS_POPUP,
            100,
            100,
            200,
            120,
            None,
            None,
            Some(inst.into()),
            None,
        )
        .unwrap();
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = UpdateWindow(h);
        tx.send((h.0 as isize, GetCurrentThreadId())).unwrap();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        let _ = DestroyWindow(h);
    });
    let (hwnd, tid) = rx.recv().unwrap();
    thread::sleep(Duration::from_millis(300)); // let DWM compose the frame

    let mut r = RECT::default();
    unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r) }.unwrap();
    let img = screen::capture_rect(r.left + 20, r.top + 20, 40, 30);
    let _ = unsafe { PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)) };
    join.join().unwrap();

    let img = img.unwrap();
    assert_eq!(
        (img.width, img.height, img.data.len()),
        (40, 30, 40 * 30 * 4)
    );
    for (x, y) in [(0, 0), (20, 15), (39, 29)] {
        assert_eq!(
            img.pixel(x, y),
            [COLOUR.0, COLOUR.1, COLOUR.2, 255],
            "pixel ({x},{y})"
        );
    }
    let png = screen::encode_png(&img).unwrap();
    assert_eq!(&png[1..4], b"PNG");
}

#[test]
fn virtual_screen_is_capturable() {
    let r = screen::virtual_screen();
    assert!(r.w > 0 && r.h > 0);
    let img = screen::capture_virtual_screen().unwrap();
    assert_eq!((img.width, img.height), (r.w as u32, r.h as u32));
}
