//! Pebble's window: Pebble-sized, layered, topmost, never takes focus, hidden from Alt+Tab.
//! Repainted only when `paint` is called, so it uses 0% CPU when idle (Orbit lessons 4 and 5).

use std::ffi::c_void;
use windows::core::{w, Error, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct PebbleWindow {
    hwnd: HWND,
}

thread_local! {
    static ON_DISPLAY_CHANGE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

/// Called (on the window's thread) after a resolution, scale or taskbar/work-area change,
/// so the owner can re-dock Pebble.
pub fn on_display_change(f: fn()) {
    ON_DISPLAY_CHANGE.with(|c| c.set(Some(f)));
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(MA_NOACTIVATE as isize); // clicking Pebble never steals focus
    }
    let work_area_changed = m == WM_SETTINGCHANGE && w.0 == SPI_SETWORKAREA.0 as usize;
    if m == WM_DISPLAYCHANGE || m == WM_DPICHANGED || work_area_changed {
        if let Some(f) = ON_DISPLAY_CHANGE.with(|c| c.get()) {
            f();
        }
    }
    DefWindowProcW(h, m, w, l)
}

/// RegisterClassW returns 0 both when the class already exists (fine: one class, many windows)
/// and on a real failure, which must reach the caller's log.
fn class_registered(atom: u16, err: WIN32_ERROR) -> Result<()> {
    if atom != 0 || err == ERROR_CLASS_ALREADY_EXISTS {
        Ok(())
    } else {
        Err(Error::from(err.to_hresult()))
    }
}

impl PebbleWindow {
    /// Must be called on a thread that pumps messages (Tauri's main thread).
    pub fn new() -> Result<Self> {
        unsafe {
            let inst = GetModuleHandleW(None)?;
            let class = w!("TekoPebble");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: inst.into(),
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            let atom = RegisterClassW(&wc);
            class_registered(atom, GetLastError())?;
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class,
                w!("Pebble"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(inst.into()),
                None,
            )?;
            Ok(Self { hwnd })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Paints premultiplied BGRA `img` (`size`x`size`) at screen pixel (x, y). Does not show the window.
    pub fn paint(&self, img: &[u8], size: u32, x: i32, y: i32) -> Result<()> {
        if size == 0 || img.len() as u64 != size as u64 * size as u64 * 4 {
            return Err(Error::from(E_INVALIDARG));
        }
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size as i32,
                    biHeight: -(size as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let result = (|| {
                let bmp = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)?;
                std::ptr::copy_nonoverlapping(img.as_ptr(), bits as *mut u8, img.len());
                let old = SelectObject(mem, bmp.into());
                let pos = POINT { x, y };
                let sz = SIZE {
                    cx: size as i32,
                    cy: size as i32,
                };
                let src = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let r = UpdateLayeredWindow(
                    self.hwnd,
                    Some(screen),
                    Some(&pos),
                    Some(&sz),
                    Some(mem),
                    Some(&src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(mem, old);
                let _ = DeleteObject(bmp.into());
                r
            })();
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            result
        }
    }

    /// Shows without activating and re-asserts topmost.
    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.raise();
    }

    /// Puts Pebble back on top of the topmost band (a fullscreen player that went topmost
    /// after us would otherwise cover it). Never activates, moves or resizes.
    pub fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for PebbleWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Primary-monitor work area (taskbar excluded) in physical pixels.
pub fn primary_work_area() -> teko_core::dock::Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut r as *mut _ as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    teko_core::dock::Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// DPI scale of Pebble's monitor (1.0 = 96 DPI). Tauri marks the process per-monitor DPI aware.
pub fn dpi_scale(w: &PebbleWindow) -> f32 {
    // Per-window DPI follows the monitor's current scale; system DPI is frozen at sign-in.
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(w.hwnd) as f32 / 96.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_is_topmost_noactivate_toolwindow_layered() {
        let w = PebbleWindow::new().unwrap();
        let ex = unsafe { GetWindowLongPtrW(w.hwnd(), GWL_EXSTYLE) } as u32;
        for flag in [
            WS_EX_LAYERED,
            WS_EX_TOPMOST,
            WS_EX_NOACTIVATE,
            WS_EX_TOOLWINDOW,
        ] {
            assert!(ex & flag.0 != 0, "missing ex-style {:#x}", flag.0);
        }
    }

    #[test]
    fn paint_moves_and_sizes_the_window() {
        let w = PebbleWindow::new().unwrap();
        let img = crate::render::render_bgra(crate::PEBBLE_SVG, 64).unwrap();
        w.paint(&img, 64, 100, 120).unwrap();
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(w.hwnd(), &mut r).unwrap() };
        assert_eq!(
            (r.left, r.top, r.right - r.left, r.bottom - r.top),
            (100, 120, 64, 64)
        );
    }

    #[test]
    fn register_class_errors_surface_except_already_exists() {
        assert!(class_registered(0xC001, ERROR_SUCCESS).is_ok());
        assert!(class_registered(0, ERROR_CLASS_ALREADY_EXISTS).is_ok());
        let e = class_registered(0, ERROR_NOT_ENOUGH_MEMORY).unwrap_err();
        assert_eq!(e.code(), ERROR_NOT_ENOUGH_MEMORY.to_hresult());
    }

    #[test]
    fn second_window_reuses_the_class() {
        let _a = PebbleWindow::new().unwrap();
        assert!(PebbleWindow::new().is_ok());
    }

    /// True when `top` is above `below` in the z-order.
    fn is_above(top: HWND, below: HWND) -> bool {
        let mut h = unsafe { GetWindow(top, GW_HWNDNEXT) };
        while let Ok(w) = h {
            if w == below {
                return true;
            }
            h = unsafe { GetWindow(w, GW_HWNDNEXT) };
        }
        false
    }

    #[test]
    fn raise_puts_pebble_above_a_later_topmost_window_without_activating() {
        let pebble = PebbleWindow::new().unwrap();
        let rival = PebbleWindow::new().unwrap(); // a topmost window created after Pebble
        unsafe {
            let _ = SetWindowPos(
                rival.hwnd(),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
        assert!(is_above(rival.hwnd(), pebble.hwnd()));
        let fg = unsafe { GetForegroundWindow() };
        pebble.raise();
        assert!(is_above(pebble.hwnd(), rival.hwnd()));
        assert_eq!(
            unsafe { GetForegroundWindow() },
            fg,
            "raise must not activate"
        );
        let ex = unsafe { GetWindowLongPtrW(pebble.hwnd(), GWL_EXSTYLE) } as u32;
        assert!(ex & WS_EX_TOPMOST.0 != 0);
    }

    #[test]
    fn paint_rejects_wrong_buffer_length() {
        let w = PebbleWindow::new().unwrap();
        assert!(w.paint(&[0u8; 10], 64, 0, 0).is_err());
    }
}
