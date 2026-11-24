//! Pebble's window: Pebble-sized, layered, topmost, never takes focus, hidden from Alt+Tab.
//! Repainted only on a mood/size/look change, a gesture or a flight, so it uses 0% CPU when idle
//! (Orbit lessons 4 and 5). A flight is paced by the display itself (`DwmFlush` on a helper
//! thread posts one message per refresh), never by a Windows timer, whose 15.6 ms steps made the
//! old flight judder. Each frame moves and repaints in one `UpdateLayeredWindow` call. The only
//! timers left are the one-shot idle gesture and blink.

use crate::mood::{look_toward, mood_svg, Mood};
use crate::spring;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{w, Error, Result, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct PebbleWindow {
    hwnd: HWND,
    // Shared with the wndproc through GWLP_USERDATA; unlinked in Drop before the box is freed.
    inner: Box<RefCell<Inner>>,
}

const GESTURE_TIMER: usize = 2;
const BLINK_END_TIMER: usize = 3;
const BLINK_MS: u32 = 140;
/// Posted once per display refresh while Pebble moves.
const WM_FRAME: u32 = WM_APP + 1;
/// How far a flight bends sideways, as speed per pixel of distance (px/s per px), and its cap.
const ARC_PER_PX: f32 = 2.6;
const ARC_MAX: f32 = 2400.0;

/// The display-synced frame clock for a flight.
#[derive(Clone, Default)]
struct Pacer {
    running: Arc<AtomicBool>,
    /// A frame message is already queued; do not queue another until it is handled.
    pending: Arc<AtomicBool>,
}

impl Pacer {
    fn start(&self, h: HWND) {
        if self.running.swap(true, Ordering::SeqCst) {
            return; // already ticking: a re-target just keeps the same clock
        }
        let (running, pending, h) = (self.running.clone(), self.pending.clone(), h.0 as isize);
        std::thread::spawn(move || {
            while running.load(Ordering::SeqCst) {
                // Blocks until the display has composed a frame, so our update lands in the next
                // one. Without a compositor (rare) fall back to about 120 Hz.
                if unsafe { DwmFlush() }.is_err() {
                    std::thread::sleep(Duration::from_millis(8));
                }
                if running.load(Ordering::SeqCst) && !pending.swap(true, Ordering::SeqCst) {
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(h as *mut c_void)),
                            WM_FRAME,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        });
    }

    fn stop(&self) {
        self.running.store(false, Ordering::SeqCst);
    }

    #[cfg(test)]
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

#[derive(Default)]
struct Inner {
    size: u32,
    mood: Mood,
    look: (i8, i8),
    blink: bool,
    /// Plain frames (no look, no blink) per (mood, size); cleared when the size changes.
    cache: HashMap<(Mood, u32), Rc<[u8]>>,
    pos: (f32, f32),
    vel: (f32, f32),
    target: Option<(f32, f32)>,
    last: Option<Instant>,
    dock: (i32, i32),
    at_dock: bool,
    gestures: bool,
    squish: spring::Squish,
    pacer: Pacer,
    /// Frames painted by flights and the longest gap between two of them, for tests and tuning.
    frames: u32,
    worst_gap: Duration,
    last_frame: Option<Instant>,
}

impl Inner {
    fn px(&self) -> (i32, i32) {
        (self.pos.0.round() as i32, self.pos.1.round() as i32)
    }

    fn frame(&mut self) -> Result<Rc<[u8]>> {
        let plain = self.look == (0, 0) && !self.blink;
        if plain {
            if let Some(f) = self.cache.get(&(self.mood, self.size)) {
                return Ok(f.clone());
            }
        }
        let svg = mood_svg(self.mood, self.look, self.blink);
        let img: Rc<[u8]> = crate::render::render_bgra(svg.as_bytes(), self.size)
            .map_err(|e| Error::new(E_FAIL, e))?
            .into();
        if plain {
            self.cache.insert((self.mood, self.size), img.clone());
        }
        Ok(img)
    }

    /// The frame to show now: the plain picture at rest, resampled while stretched or squashed.
    fn shown_frame(&mut self) -> Result<Rc<[u8]>> {
        let base = self.frame()?;
        if self.squish.at_rest() {
            return Ok(base);
        }
        let (along, across, angle) = self.squish.scales();
        Ok(crate::render::deform(&base, self.size, along, across, angle).into())
    }

    /// Bends the start of a flight sideways, so Pebble travels on a soft arc, not a ruler line.
    fn arc_impulse(&mut self) {
        let Some(t) = self.target else { return };
        let (dx, dy) = (t.0 - self.pos.0, t.1 - self.pos.1);
        let len = dx.hypot(dy);
        if len < 40.0 {
            return;
        }
        let k = (len * ARC_PER_PX).min(ARC_MAX);
        self.vel = (self.vel.0 - dy / len * k, self.vel.1 + dx / len * k);
    }

    /// One frame of motion: the new pixel position and whether everything (flight, stretch and
    /// the squash after arrival) has come to rest. None when there was nothing to animate.
    fn advance(&mut self, now: Instant) -> Option<((i32, i32), bool)> {
        if self.target.is_none() && self.squish.at_rest() {
            return None;
        }
        let dt = self
            .last
            .map_or(1.0 / 60.0, |l| (now - l).as_secs_f32())
            .clamp(0.0, 0.05);
        self.last = Some(now);
        match self.target {
            Some(t) => {
                let (x, vx) = spring::step(self.pos.0, self.vel.0, t.0, dt);
                let (y, vy) = spring::step(self.pos.1, self.vel.1, t.1, dt);
                (self.pos, self.vel) = ((x, y), (vx, vy));
                self.squish.fly(vx, vy);
                if spring::settled(x, vx, t.0) && spring::settled(y, vy, t.1) {
                    (self.pos, self.vel, self.target) = (t, (0.0, 0.0), None);
                    self.at_dock = self.px() == self.dock;
                    self.squish.arrive();
                }
            }
            None => self.squish.fly(0.0, 0.0),
        }
        self.squish.step(dt);
        let rest = self.target.is_none() && self.squish.at_rest();
        if rest {
            self.last = None;
        }
        Some((self.px(), rest))
    }
}

/// 20-40 s between idle gestures.
fn gesture_delay_ms(r: u64) -> u32 {
    20_000 + (r % 20_001) as u32
}

fn random() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

thread_local! {
    static ON_DISPLAY_CHANGE: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

/// Called (on the window's thread) after a resolution, scale or taskbar/work-area change,
/// so the owner can re-dock Pebble.
pub fn on_display_change(f: fn()) {
    ON_DISPLAY_CHANGE.with(|c| c.set(Some(f)));
}

unsafe fn inner_of<'a>(h: HWND) -> Option<&'a RefCell<Inner>> {
    (GetWindowLongPtrW(h, GWLP_USERDATA) as *const RefCell<Inner>).as_ref()
}

/// Re-asserts topmost without activating, moving or resizing.
fn raise_window(h: HWND) {
    unsafe {
        let _ = SetWindowPos(
            h,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
        );
    }
}

/// False when the user turned animations off in Windows (Settings > Accessibility > Visual
/// effects): Pebble then jumps instead of flying.
fn animations_enabled() -> bool {
    let mut on = BOOL(1);
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut on as *mut BOOL as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .map_or(true, |_| on.as_bool())
}

/// Repaints the current frame. The borrow ends before UpdateLayeredWindow, which can re-enter
/// the wndproc (and the owner's display hook) synchronously.
fn redraw(h: HWND, cell: &RefCell<Inner>) -> Result<()> {
    let (img, size, (x, y)) = {
        let Ok(mut i) = cell.try_borrow_mut() else {
            return Err(Error::from(ERROR_BUSY.to_hresult()));
        };
        if i.size == 0 {
            return Ok(());
        }
        (i.shown_frame()?, i.size, i.px())
    };
    paint_raw(h, &img, size, x, y)
}

/// One flight frame: advance, then move and repaint in a single call. True when all is at rest.
fn tick(h: HWND, cell: &RefCell<Inner>) -> bool {
    let frame = {
        let Ok(mut i) = cell.try_borrow_mut() else {
            return false;
        };
        i.pacer.pending.store(false, Ordering::SeqCst);
        let now = Instant::now();
        if let Some(last) = i.last_frame.replace(now) {
            i.worst_gap = i.worst_gap.max(now - last);
        }
        i.frames += 1;
        let Some((p, rest)) = i.advance(now) else {
            i.pacer.stop();
            return true;
        };
        match i.shown_frame() {
            Ok(img) => Some((img, i.size, p, rest)),
            Err(_) => {
                i.pacer.stop();
                None
            }
        }
    };
    let Some((img, size, (x, y), rest)) = frame else {
        return true;
    };
    // The borrow is released: UpdateLayeredWindow can re-enter the window procedure.
    let _ = paint_raw(h, &img, size, x, y);
    if rest {
        if let Ok(mut i) = cell.try_borrow_mut() {
            i.pacer.stop();
            i.last_frame = None;
        }
        raise_window(h); // a fullscreen player may have gone topmost mid-flight
    }
    rest
}

fn arm_gesture(h: HWND) {
    unsafe { SetTimer(Some(h), GESTURE_TIMER, gesture_delay_ms(random()), None) };
}

fn kill(h: HWND, id: usize) {
    unsafe {
        let _ = KillTimer(Some(h), id);
    }
}

fn on_timer(h: HWND, cell: &RefCell<Inner>, id: usize) {
    match id {
        GESTURE_TIMER => {
            kill(h, GESTURE_TIMER); // one-shot
            let visible = unsafe { IsWindowVisible(h).as_bool() };
            let blink = cell.try_borrow_mut().is_ok_and(|mut i| {
                i.blink = i.gestures && visible && i.mood == Mood::Idle && i.target.is_none();
                i.blink
            });
            if blink && redraw(h, cell).is_ok() {
                unsafe { SetTimer(Some(h), BLINK_END_TIMER, BLINK_MS, None) };
                return;
            }
            let gestures = cell.try_borrow_mut().is_ok_and(|mut i| {
                i.blink = false;
                i.gestures
            });
            if gestures {
                arm_gesture(h);
            }
        }
        BLINK_END_TIMER => {
            kill(h, BLINK_END_TIMER);
            let gestures = cell.try_borrow_mut().is_ok_and(|mut i| {
                i.blink = false;
                i.gestures
            });
            let _ = redraw(h, cell);
            if gestures {
                arm_gesture(h);
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_FRAME {
        if let Some(cell) = inner_of(h) {
            tick(h, cell);
        }
        return LRESULT(0);
    }
    if m == WM_TIMER {
        if let Some(cell) = inner_of(h) {
            on_timer(h, cell, w.0);
        }
        return LRESULT(0);
    }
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
    /// Must be called on a thread that pumps messages (Tauri's main thread). Hidden, size 0
    /// (nothing painted) until `set_size`.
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
            let inner = Box::new(RefCell::new(Inner {
                at_dock: true,
                ..Default::default()
            }));
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, &*inner as *const _ as isize);
            Ok(Self { hwnd, inner })
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Pebble's size in physical pixels. Re-renders (dropping cached frames) when it changes.
    pub fn set_size(&self, px: u32) -> Result<()> {
        {
            let mut i = self.inner.borrow_mut();
            if i.size != px {
                i.size = px;
                i.cache.clear();
            }
        }
        redraw(self.hwnd, &self.inner)
    }

    pub fn size(&self) -> u32 {
        self.inner.borrow().size
    }

    pub fn set_mood(&self, mood: Mood) -> Result<()> {
        self.inner.borrow_mut().mood = mood;
        redraw(self.hwnd, &self.inner)
    }

    pub fn mood(&self) -> Mood {
        self.inner.borrow().mood
    }

    /// Eyes look toward screen point `target`, measured from where Pebble is flying to (or
    /// is). `None` looks straight ahead.
    pub fn look_at(&self, target: Option<(i32, i32)>) -> Result<()> {
        {
            let mut i = self.inner.borrow_mut();
            let at = i.target.unwrap_or(i.pos);
            let s = i.size as f32;
            // Eye centre in the master is (62, 46) of 100.
            let eye = ((at.0 + s * 0.62) as i32, (at.1 + s * 0.46) as i32);
            i.look = target.map_or((0, 0), |t| look_toward(eye, t));
        }
        redraw(self.hwnd, &self.inner)
    }

    /// Dock origin in screen pixels. Pebble jumps there now if it is resting at the dock.
    pub fn set_dock(&self, x: i32, y: i32) -> Result<()> {
        let rest = {
            let mut i = self.inner.borrow_mut();
            i.dock = (x, y);
            let rest = i.at_dock && i.target.is_none();
            if rest {
                i.pos = (x as f32, y as f32);
            }
            rest
        };
        if rest {
            redraw(self.hwnd, &self.inner)
        } else {
            Ok(())
        }
    }

    /// Jumps to (x, y) with no animation, cancelling any flight.
    pub fn place(&self, x: i32, y: i32) -> Result<()> {
        {
            let mut i = self.inner.borrow_mut();
            i.pacer.stop();
            i.squish = spring::Squish::default();
            (i.pos, i.vel, i.target, i.last) = ((x as f32, y as f32), (0.0, 0.0), None, None);
            i.at_dock = (x, y) == i.dock;
        }
        redraw(self.hwnd, &self.inner)
    }

    /// Flies to screen pixel (x, y) in about 300 ms on a soft arc, stretching along the way and
    /// settling with one small squash, and re-asserts topmost. The first frame is drawn before
    /// this returns; the display-synced clock runs only until everything is at rest.
    /// Re-targeting mid-flight keeps the current velocity. With Windows animations off it jumps.
    pub fn fly_to(&self, x: i32, y: i32) {
        if !animations_enabled() {
            let _ = self.place(x, y);
            self.raise();
            return;
        }
        {
            let mut i = self.inner.borrow_mut();
            let from_rest = i.target.is_none();
            i.target = Some((x as f32, y as f32));
            i.at_dock = false;
            if from_rest {
                i.arc_impulse();
            }
        }
        self.raise();
        if !tick(self.hwnd, &self.inner) {
            let pacer = self.inner.borrow().pacer.clone();
            pacer.start(self.hwnd);
        }
    }

    /// Flies back to the dock set by `set_dock`.
    pub fn dock(&self) {
        let (x, y) = self.inner.borrow().dock;
        self.fly_to(x, y);
    }

    pub fn is_flying(&self) -> bool {
        self.inner.borrow().target.is_some()
    }

    /// Top-left in screen pixels (mid-flight: the current frame).
    pub fn position(&self) -> (i32, i32) {
        self.inner.borrow().px()
    }

    /// Idle blink every 20-40 s from a one-shot timer re-armed after each gesture. A gesture
    /// is two repaints (close, reopen 140 ms later), never a loop.
    pub fn set_idle_gestures(&self, on: bool) {
        let was = std::mem::replace(&mut self.inner.borrow_mut().gestures, on);
        if on && !was {
            arm_gesture(self.hwnd);
        } else if !on {
            kill(self.hwnd, GESTURE_TIMER);
        }
    }

    /// Paints premultiplied BGRA `img` (`size`x`size`) at screen pixel (x, y). Does not show
    /// the window. Low level: normal frames come from `set_size`/`set_mood`.
    pub fn paint(&self, img: &[u8], size: u32, x: i32, y: i32) -> Result<()> {
        paint_raw(self.hwnd, img, size, x, y)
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

fn paint_raw(h: HWND, img: &[u8], size: u32, x: i32, y: i32) -> Result<()> {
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
                h,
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

impl Drop for PebbleWindow {
    fn drop(&mut self) {
        self.inner.borrow().pacer.stop();
        unsafe {
            SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn to_rect(r: RECT) -> teko_core::dock::Rect {
    teko_core::dock::Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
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
    to_rect(r)
}

/// Work area of the monitor nearest screen point (x, y), in physical pixels.
pub fn work_area_at(x: i32, y: i32) -> teko_core::dock::Rect {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(m, &mut mi).as_bool() {
            return primary_work_area();
        }
    }
    to_rect(mi.rcWork)
}

/// Mouse cursor in screen pixels.
pub fn cursor_pos() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// DPI scale of Pebble's monitor (1.0 = 96 DPI). Tauri marks the process per-monitor DPI aware.
pub fn dpi_scale(w: &PebbleWindow) -> f32 {
    // Per-window DPI follows the monitor's current scale; system DPI is frozen at sign-in.
    unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(w.hwnd) as f32 / 96.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn rect(w: &PebbleWindow) -> (i32, i32, i32, i32) {
        let mut r = RECT::default();
        unsafe { GetWindowRect(w.hwnd(), &mut r).unwrap() };
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    /// Pumps this thread's messages (only our own hidden windows live here) until `done`.
    fn pump_until(limit: Duration, mut done: impl FnMut() -> bool) -> Duration {
        let t0 = Instant::now();
        let mut msg = MSG::default();
        while !done() && t0.elapsed() < limit {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        t0.elapsed()
    }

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
        assert_eq!(rect(&w), (100, 120, 64, 64));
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

    fn make_topmost(w: &PebbleWindow) {
        unsafe {
            let _ = SetWindowPos(
                w.hwnd(),
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
            );
        }
    }

    #[test]
    fn raise_puts_pebble_above_a_later_topmost_window_without_activating() {
        let pebble = PebbleWindow::new().unwrap();
        let rival = PebbleWindow::new().unwrap(); // a topmost window that went on top later
        make_topmost(&rival);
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
    fn fly_to_raises_above_a_later_topmost_window() {
        let pebble = PebbleWindow::new().unwrap();
        let rival = PebbleWindow::new().unwrap();
        make_topmost(&rival);
        pebble.fly_to(300, 300);
        assert!(is_above(pebble.hwnd(), rival.hwnd()));
    }

    #[test]
    fn paint_rejects_wrong_buffer_length() {
        let w = PebbleWindow::new().unwrap();
        assert!(w.paint(&[0u8; 10], 64, 0, 0).is_err());
    }

    #[test]
    fn size_zero_paints_nothing_and_set_size_paints() {
        let w = PebbleWindow::new().unwrap();
        w.set_mood(Mood::Happy).unwrap();
        assert_eq!(rect(&w).2, 1, "still the 1x1 creation size");
        w.set_dock(40, 50).unwrap();
        w.set_size(72).unwrap();
        assert_eq!(rect(&w), (40, 50, 72, 72));
    }

    #[test]
    fn frames_are_cached_per_mood_and_size_only() {
        let w = PebbleWindow::new().unwrap();
        w.set_size(48).unwrap();
        w.set_mood(Mood::Thinking).unwrap();
        w.set_mood(Mood::Thinking).unwrap();
        w.look_at(Some((5000, 5000))).unwrap(); // looked frames are not cached
        w.set_mood(Mood::Idle).unwrap();
        let keys = |w: &PebbleWindow| {
            let mut k: Vec<_> = w.inner.borrow().cache.keys().copied().collect();
            k.sort_by_key(|(m, _)| m.name());
            k
        };
        w.look_at(None).unwrap();
        assert_eq!(keys(&w), vec![(Mood::Idle, 48), (Mood::Thinking, 48)]);
        w.set_size(64).unwrap();
        assert_eq!(
            keys(&w),
            vec![(Mood::Idle, 64)],
            "size change drops old frames"
        );
    }

    #[test]
    fn summon_starts_moving_within_150_ms() {
        let w = PebbleWindow::new().unwrap();
        w.set_dock(0, 0).unwrap();
        w.set_size(72).unwrap();
        let before = rect(&w);
        let t0 = Instant::now();
        w.set_mood(Mood::Thinking).unwrap(); // cold render included
        w.look_at(Some((900, 700))).unwrap();
        w.fly_to(800, 600);
        let moved = rect(&w) != before;
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(moved, "first frame must move before fly_to returns");
        assert!(ms < 150.0, "summon took {ms:.1} ms to start moving");
    }

    #[test]
    fn flight_arrives_in_about_300_ms_and_its_timer_stops() {
        let w = PebbleWindow::new().unwrap();
        w.set_dock(0, 0).unwrap();
        w.set_size(72).unwrap();
        w.fly_to(800, 400);
        let took = pump_until(Duration::from_secs(2), || !w.is_flying());
        assert!(!w.is_flying());
        assert_eq!(rect(&w), (800, 400, 72, 72));
        let ms = took.as_millis();
        assert!((200..=500).contains(&ms), "flight took {ms} ms");
        pump_until(Duration::from_secs(2), || w.inner.borrow().squish.at_rest());
        assert!(
            !w.inner.borrow().pacer.is_running(),
            "the frame clock must stop itself once Pebble is at rest"
        );
        assert_eq!(
            rect(&w),
            (800, 400, 72, 72),
            "the squash never moves the window"
        );
    }

    #[test]
    fn a_flight_is_drawn_on_every_refresh_without_judder() {
        let w = PebbleWindow::new().unwrap();
        w.set_dock(0, 0).unwrap();
        w.set_size(72).unwrap();
        w.fly_to(1200, 500);
        pump_until(Duration::from_secs(3), || {
            !w.is_flying() && w.inner.borrow().squish.at_rest()
        });
        let i = w.inner.borrow();
        assert!(
            i.frames >= 12,
            "only {} frames for a 300 ms flight",
            i.frames
        );
        assert!(
            i.worst_gap < Duration::from_millis(60),
            "a frame took {:?} to follow the last one",
            i.worst_gap
        );
    }

    #[test]
    fn flights_bend_and_the_picture_stretches_then_squashes() {
        let w = PebbleWindow::new().unwrap();
        w.set_dock(0, 0).unwrap();
        w.set_size(72).unwrap();
        w.fly_to(900, 0);
        let mut max_y = 0i32;
        let (mut stretched, mut squashed) = (false, false);
        pump_until(Duration::from_secs(3), || {
            let i = w.inner.borrow();
            max_y = max_y.max(i.px().1.abs());
            stretched |= i.squish.stretch > 0.05;
            squashed |= i.squish.squash > 0.05 && i.target.is_none();
            i.target.is_none() && i.squish.at_rest()
        });
        assert!(
            max_y >= 10,
            "a flat 900 px flight should arc sideways, it moved {max_y} px"
        );
        assert!(stretched, "it should stretch along the flight");
        assert!(squashed, "it should squash on arrival");
        assert_eq!(w.position(), (900, 0));
    }

    #[test]
    fn dock_flies_back_and_marks_docked() {
        let w = PebbleWindow::new().unwrap();
        w.set_dock(10, 20).unwrap();
        w.set_size(32).unwrap();
        w.place(500, 500).unwrap();
        w.dock();
        pump_until(Duration::from_secs(2), || !w.is_flying());
        assert_eq!(w.position(), (10, 20));
        w.set_dock(30, 40).unwrap(); // resting at the dock: follows it
        assert_eq!(rect(&w).0, 30);
        w.place(600, 600).unwrap();
        w.set_dock(50, 60).unwrap(); // away from the dock: stays put
        assert_eq!(w.position(), (600, 600));
    }

    #[test]
    fn idle_gesture_is_a_one_shot_timer() {
        let w = PebbleWindow::new().unwrap();
        let armed = |w: &PebbleWindow| unsafe { KillTimer(Some(w.hwnd()), GESTURE_TIMER) }.is_ok();
        assert!(!armed(&w), "no timers by default");
        w.set_idle_gestures(true);
        assert!(armed(&w));
        w.set_idle_gestures(false);
        w.set_idle_gestures(true);
        w.set_idle_gestures(false);
        assert!(!armed(&w), "turning gestures off kills the timer");
        for r in [0, 1, u64::MAX, 123_456_789] {
            assert!((20_000..=40_000).contains(&gesture_delay_ms(r)));
        }
    }

    #[test]
    fn blink_is_two_repaints_then_rearms() {
        let w = PebbleWindow::new().unwrap();
        w.set_size(32).unwrap();
        w.inner.borrow_mut().gestures = true;
        // Hidden test window: the gesture is skipped but still re-arms (no loop, no repaint).
        on_timer(w.hwnd(), &w.inner, GESTURE_TIMER);
        assert!(!w.inner.borrow().blink);
        assert!(unsafe { KillTimer(Some(w.hwnd()), GESTURE_TIMER) }.is_ok());
        // Blink end clears the blink frame and re-arms.
        w.inner.borrow_mut().blink = true;
        on_timer(w.hwnd(), &w.inner, BLINK_END_TIMER);
        assert!(!w.inner.borrow().blink);
        assert!(unsafe { KillTimer(Some(w.hwnd()), GESTURE_TIMER) }.is_ok());
    }
}
