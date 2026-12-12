//! Foreground window tracking and restore.
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
    SetForegroundWindow, ShowWindow, SW_RESTORE,
};

pub(crate) fn hwnd(h: isize) -> HWND {
    HWND(h as *mut _)
}

/// Where window `h` is drawn on screen (x, y, w, h), without the invisible resize borders
/// Windows adds around it, so a maximized window starts at the monitor's corner.
pub fn bounds(h: isize) -> Option<(i32, i32, i32, i32)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
    let mut r = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd(h),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut r as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    let (w, hh) = (r.right - r.left, r.bottom - r.top);
    (w > 0 && hh > 0).then_some((r.left, r.top, w, hh))
}

/// Window `h`'s title ("" when none): Ask watches it to know a page or app has opened.
pub fn title(h: isize) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd(h), &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

/// The current foreground window (0 when none).
pub fn get() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}

/// Brings `h` back to the foreground and waits until Windows confirms it.
/// Returns false when the window is gone or Windows refused (focus-stealing rules).
pub fn restore(h: isize, timeout: Duration) -> bool {
    let w = hwnd(h);
    if h == 0 || !unsafe { IsWindow(Some(w)) }.as_bool() {
        return false;
    }
    if get() == h {
        return true;
    }
    unsafe {
        if IsIconic(w).as_bool() {
            let _ = ShowWindow(w, SW_RESTORE);
        }
        if !SetForegroundWindow(w).as_bool() {
            // Joining the current foreground thread's input queue lets SetForegroundWindow pass
            // the foreground lock. No Alt-key trick (Orbit lesson 2).
            let me = GetCurrentThreadId();
            let fg = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let attached = fg != 0 && fg != me && AttachThreadInput(me, fg, true).as_bool();
            let _ = BringWindowToTop(w);
            let _ = SetForegroundWindow(w);
            if attached {
                let _ = AttachThreadInput(me, fg, false);
            }
        }
    }
    let end = Instant::now() + timeout;
    while get() != h {
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Executable file name of the process owning `h`, e.g. "notepad.exe".
pub fn process_name(h: isize) -> Option<String> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    let _ = unsafe { CloseHandle(proc) };
    ok.ok()?;
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    path.rsplit('\\').next().map(str::to_owned)
}

/// Whether the process owning `h` runs elevated. None when `h` has no process (gone window).
/// A token we may not read counts as elevated: refusing input is the safe side.
pub fn is_elevated(h: isize) -> Option<bool> {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd(h), Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let Ok(proc) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return Some(true);
    };
    let e = token_elevated(proc);
    let _ = unsafe { CloseHandle(proc) };
    Some(e.unwrap_or(true))
}

fn token_elevated(proc: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    unsafe { OpenProcessToken(proc, TOKEN_QUERY, &mut token) }.ok()?;
    let mut info = TOKEN_ELEVATION::default();
    let mut len = 0u32;
    let res = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut info as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    };
    let _ = unsafe { CloseHandle(token) };
    res.ok()?;
    Some(info.TokenIsElevated != 0)
}

/// True when `h` is elevated and Teko is not: Windows (UIPI) would silently drop our SendInput.
pub fn input_blocked(h: isize) -> bool {
    is_elevated(h) == Some(true) && token_elevated(unsafe { GetCurrentProcess() }) != Some(true)
}

/// The windows a person can switch to, front first: visible, titled, not owned by another
/// window, not a tool window and not cloaked (a suspended Store app or one on another desktop).
/// Each is (handle, title, exe name).
pub fn windows() -> Vec<(isize, String, String)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowLongW, IsWindowVisible, GWL_EXSTYLE, GW_OWNER,
        WS_EX_TOOLWINDOW,
    };
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let list = unsafe { &mut *(out.0 as *mut Vec<isize>) };
        list.push(h.0 as isize);
        BOOL(1)
    }
    let mut all: Vec<isize> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut Vec<isize> as isize)) };
    all.into_iter()
        .filter(|&h| {
            let w = hwnd(h);
            let mut cloaked = 0u32;
            let cloaked = unsafe {
                DwmGetWindowAttribute(
                    w,
                    DWMWA_CLOAKED,
                    (&mut cloaked as *mut u32).cast(),
                    std::mem::size_of::<u32>() as u32,
                )
            }
            .is_ok()
                && cloaked != 0;
            let shown = unsafe {
                IsWindowVisible(w).as_bool()
                    && GetWindow(w, GW_OWNER).is_err()
                    && (GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0) == 0
            };
            shown && !cloaked
        })
        .filter_map(|h| {
            let t = title(h);
            (!t.trim().is_empty() && t != "Program Manager")
                .then(|| (h, t, process_name(h).unwrap_or_default()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_window_has_no_bounds() {
        assert_eq!(super::bounds(0), None);
    }
}
