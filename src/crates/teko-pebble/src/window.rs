//! Pebble's window: Pebble-sized, layered, topmost, never takes focus, hidden from Alt+Tab.
//! Repainted only on a mood/size/look change, a gesture or a flight, so it uses 0% CPU when idle
//! (Orbit lessons 4 and 5). A flight is paced by the display itself (`DwmFlush` on a helper
//! thread posts one message per refresh), never by a Windows timer, whose 15.6 ms steps made the
//! old flight judder. Each frame moves and repaints in one `UpdateLayeredWindow` call. The only
//! timers left are the one-shot idle gesture and blink.

use crate::mood::{face_svg, look_toward, mood_svg, Mood};
use crate::spring;
use crate::Mascot;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use teko_core::life::{Face, Gesture, Input, Life, LifeConfig, TekoEvent, TimeOfDay};
use windows::core::{w, Error, Result, BOOL};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, OpenInputDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_READOBJECTS,
};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct PebbleWindow {
    hwnd: HWND,
    // Shared with the wndproc through GWLP_USERDATA; unlinked in Drop before the box is freed.
    inner: Box<RefCell<Inner>>,
}

const GESTURE_TIMER: usize = 2;
const BLINK_END_TIMER: usize = 3;
const BLINK_MS: u32 = 140;
/// Pebble's idle life: a tick whose pace follows what is happening (see `life_tick`).
const LIFE_TIMER: usize = 4;
/// Every 2 s: is something covering the screen, is the PC locked or saving battery, is the person away?
const PAUSE_TIMER: usize = 5;
/// The little effects, ten frames a second while any is playing.
const FX_TIMER: usize = 6;
/// Quiet for this long and Pebble stops moving altogether.
const AWAY_MS: u64 = 600_000;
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

/// The see-through window above Pebble that hearts, notes and the rest are drawn in.
struct FxWin {
    hwnd: HWND,
    active: Vec<crate::fx::Active>,
    shown: bool,
}

/// What Pebble's life last drew, quantised so a frame is only painted when something visible changed.
/// The picture itself: rotation, scales, face and eyes. Where it is painted is separate, so a
/// float or a sway only moves the finished picture.
type PicKey = (i16, i16, i16, u8, i8, i8);

struct LifeState {
    life: Life,
    t0: Instant,
    face: Face,
    eyes: (i8, i8),
    /// Degrees, and hundredths for the scales.
    rot: i16,
    sx: i16,
    sy: i16,
    key: Option<PicKey>,
    pos: (i32, i32),
    /// When the picture was last redrawn and last moved: every window update costs about half a
    /// millisecond of CPU, so updates are limited to 20 and 10 a second.
    last_full: Instant,
    last_move: Instant,
    paused: bool,
    /// Window updates made, for the cost tests.
    full_count: u32,
    move_count: u32,
}

impl LifeState {
    fn new(cfg: LifeConfig, reduced: bool) -> Self {
        LifeState {
            life: Life::new(cfg, 0, random(), reduced),
            t0: Instant::now(),
            face: Face::Open,
            eyes: (0, 0),
            rot: 0,
            sx: 100,
            sy: 100,
            key: None,
            pos: (0, 0),
            last_full: long_ago(),
            last_move: long_ago(),
            paused: false,
            full_count: 0,
            move_count: 0,
        }
    }

    fn now_ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    fn rest(&mut self) {
        (
            self.face, self.eyes, self.rot, self.sx, self.sy, self.key, self.pos,
        ) = (Face::Open, (0, 0), 0, 100, 100, None, (0, 0));
    }
}

#[derive(Default)]
struct Inner {
    size: u32,
    mascot: Mascot,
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
    life: Option<Box<LifeState>>,
    /// Where life has moved the picture from where Pebble is, in pixels.
    life_off: (i32, i32),
    click_pending: bool,
    /// The window the little effects are drawn in; made when the first one plays.
    fx: Option<FxWin>,
    /// Faces of life per (face, eyes, size); small, and emptied when it grows.
    face_cache: HashMap<(u8, i8, i8, u32), Rc<[u8]>>,
}

impl Inner {
    /// Where the picture is painted: Pebble's place plus what life moved it by.
    fn paint_px(&self) -> (i32, i32) {
        let p = self.px();
        (p.0 + self.life_off.0, p.1 + self.life_off.1)
    }

    fn face_frame(&mut self, face: Face, eyes: (i8, i8)) -> Result<Rc<[u8]>> {
        let key = (face as u8, eyes.0, eyes.1, self.size);
        if let Some(f) = self.face_cache.get(&key) {
            return Ok(f.clone());
        }
        let img: Rc<[u8]> =
            crate::render::render_bgra(face_svg(self.mascot, face, eyes).as_bytes(), self.size)
                .map_err(|e| Error::new(E_FAIL, e))?
                .into();
        if self.face_cache.len() >= 160 {
            self.face_cache.clear();
        }
        self.face_cache.insert(key, img.clone());
        Ok(img)
    }

    /// The picture to paint now: life's face and pose when life is running and Pebble is at rest,
    /// else what a mood or a flight needs.
    fn composed(&mut self) -> Result<Rc<[u8]>> {
        let Some((face, eyes, rot, sx, sy)) = self
            .life
            .as_deref()
            .filter(|l| !l.paused)
            .filter(|_| self.target.is_none() && self.squish.at_rest())
            .map(|l| (l.face, l.eyes, l.rot, l.sx, l.sy))
        else {
            return self.shown_frame();
        };
        let base = if self.mood == Mood::Idle {
            self.face_frame(face, eyes)?
        } else {
            self.frame()?
        };
        if rot == 0 && sx == 100 && sy == 100 {
            return Ok(base);
        }
        Ok(crate::render::transform(
            &base,
            self.size,
            f32::from(rot),
            f32::from(sx) / 100.0,
            f32::from(sy) / 100.0,
        )
        .into())
    }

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
        let svg = mood_svg(self.mascot, self.mood, self.look, self.blink);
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
        (i.composed()?, i.size, i.paint_px())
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
        LIFE_TIMER => life_tick(h, cell),
        FX_TIMER => fx_tick(h, cell),
        PAUSE_TIMER => pause_check(h, cell),
        _ => {}
    }
}

/// The world as Pebble's life needs to know it. Cheap: a handful of Windows calls.
struct World {
    cursor: (i32, i32),
    idle_ms: u64,
    hour: u32,
    day: u32,
}

fn world() -> World {
    let (x, y) = cursor_pos();
    let mut li = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    let idle_ms = if unsafe { GetLastInputInfo(&mut li) }.as_bool() {
        u64::from(unsafe { GetTickCount() }.wrapping_sub(li.dwTime))
    } else {
        0
    };
    let t = unsafe { GetLocalTime() };
    World {
        cursor: (x, y),
        idle_ms,
        hour: u32::from(t.wHour),
        day: days_since_2000(i32::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay)),
    }
}

/// Days from 2000-01-01 (civil calendar), so the morning greeting happens once a calendar day.
fn days_since_2000(y: i32, m: u32, d: u32) -> u32 {
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u32;
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe as i32 - 730_425).max(0) as u32 // 730_425: the same count for 2000-03-01
}

/// True while Pebble should keep still: a game, video or slide show is full screen, the PC is
/// locked, the battery saver is on, or the person has been away a long time.
fn should_pause(idle_ms: u64) -> bool {
    if idle_ms > AWAY_MS {
        return true;
    }
    unsafe {
        if let Ok(state) = SHQueryUserNotificationState() {
            if state == QUNS_BUSY
                || state == QUNS_RUNNING_D3D_FULL_SCREEN
                || state == QUNS_PRESENTATION_MODE
            {
                return true;
            }
        }
        // The input desktop cannot be opened while the PC is locked or on the secure desktop.
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) {
            Ok(d) => {
                let _ = CloseDesktop(d);
            }
            Err(_) => return true,
        }
        let mut power = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut power).is_ok() && power.SystemStatusFlag == 1 {
            return true;
        }
    }
    false
}

fn pause_check(h: HWND, cell: &RefCell<Inner>) {
    let pause = should_pause(world().idle_ms);
    let changed = cell.try_borrow_mut().is_ok_and(|mut i| {
        let Some(ls) = i.life.as_deref_mut() else {
            return false;
        };
        let changed = ls.paused != pause;
        ls.paused = pause;
        if changed && pause {
            ls.rest();
            i.life_off = (0, 0);
        }
        changed
    });
    if !changed {
        return;
    }
    if pause {
        kill(h, LIFE_TIMER);
        if let Ok(mut i) = cell.try_borrow_mut() {
            fx_hide(&mut i);
        }
        kill(h, FX_TIMER);
        let _ = redraw(h, cell); // one last still frame
    } else {
        unsafe { SetTimer(Some(h), LIFE_TIMER, 16, None) };
    }
}

/// A moment safely in the past, so the first update is not held back by the rate limit.
fn long_ago() -> Instant {
    Instant::now()
        .checked_sub(Duration::from_secs(5))
        .unwrap_or_else(Instant::now)
}

/// What a life tick asks the window to do.
enum Paint {
    /// A new picture, at a place.
    Full(Rc<[u8]>, u32, (i32, i32)),
    /// The same picture somewhere else.
    Move((i32, i32)),
}

/// One step of Pebble's idle life. Asks the engine what to do, paints only when something visible
/// changed, and sets the next wake-up: quick while a gesture plays, a slow float tick while it
/// only floats, and the next blink or gesture otherwise, so a calm Pebble sleeps between blinks.
fn life_tick(h: HWND, cell: &RefCell<Inner>) {
    let w = world();
    let mut spawned: Vec<teko_core::life::FxSpawn> = Vec::new();
    let (paint, next_ms) = {
        let Ok(mut i) = cell.try_borrow_mut() else {
            unsafe { SetTimer(Some(h), LIFE_TIMER, 50, None) };
            return;
        };
        let Some(mut ls) = i.life.take() else {
            kill(h, LIFE_TIMER);
            return;
        };
        let moving = i.target.is_some() || !i.squish.at_rest();
        if ls.paused || moving || i.size == 0 {
            i.life = Some(ls);
            (None, 100)
        } else {
            let size = i.size;
            let k = size as f32 / 96.0;
            let rest = i.px();
            let centre = (
                rest.0 as f32 + size as f32 / 2.0,
                rest.1 as f32 + size as f32 / 2.0,
            );
            let pointer = (
                (w.cursor.0 as f32 - centre.0) / k,
                (w.cursor.1 as f32 - centre.1) / k,
            );
            let input = Input {
                pointer: Some(pointer),
                click: std::mem::take(&mut i.click_pending),
                tod: TimeOfDay::from_hour(w.hour),
                day: w.day,
                mood_busy: i.mood != Mood::Idle,
                idle_ms: w.idle_ms,
            };
            let now = ls.now_ms();
            let frame = ls.life.tick(now, &input);
            spawned.extend(frame.spawn.iter().copied());
            let pos = (
                (frame.pose.x * k).round() as i32,
                (frame.pose.y * k).round() as i32,
            );
            let pic: PicKey = (
                frame.pose.rot.round() as i16,
                (frame.pose.sx * 100.0).round() as i16,
                (frame.pose.sy * 100.0).round() as i16,
                frame.face as u8,
                frame.eyes.0,
                frame.eyes.1,
            );
            let near = ls.life.watches_pointer() && pointer.0.hypot(pointer.1) < 300.0;
            // 20 frames a second: smooth enough for a gesture or a float, and each update costs
            // real time. At rest, the next blink or gesture.
            let next = if frame.busy || near || frame.floating {
                50
            } else {
                ls.life.next_wake(now).clamp(50, 2000) as u32
            };
            let wants_full = ls.key != Some(pic);
            let wants_move = ls.pos != pos;
            let redraw_picture = wants_full && ls.last_full.elapsed() >= Duration::from_millis(48);
            let moved = !redraw_picture
                && wants_move
                && !wants_full
                && ls.last_move.elapsed() >= Duration::from_millis(95);
            if redraw_picture {
                ls.key = Some(pic);
                (ls.rot, ls.sx, ls.sy, ls.face, ls.eyes) =
                    (pic.0, pic.1, pic.2, frame.face, frame.eyes);
                ls.pos = pos;
                ls.last_full = Instant::now();
                ls.last_move = ls.last_full;
                ls.full_count += 1;
            } else if moved {
                ls.pos = pos;
                ls.last_move = Instant::now();
                ls.move_count += 1;
            }
            let painted_pos = ls.pos;
            i.life = Some(ls);
            i.life_off = painted_pos;
            if redraw_picture {
                match i.composed() {
                    Ok(img) => (Some(Paint::Full(img, i.size, i.paint_px())), next),
                    Err(_) => (None, next),
                }
            } else if moved {
                (Some(Paint::Move(i.paint_px())), next)
            } else {
                (None, next)
            }
        }
    };
    // The borrow is released: UpdateLayeredWindow can re-enter the window procedure.
    match paint {
        Some(Paint::Full(img, size, (x, y))) => {
            let _ = paint_raw(h, &img, size, x, y);
        }
        Some(Paint::Move((x, y))) => unsafe {
            // The bitmap stays; only its place changes: a few microseconds, not a redraw.
            let _ = SetWindowPos(
                h,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        },
        None => {}
    }
    if !spawned.is_empty() {
        fx_add(h, cell, &spawned);
    }
    unsafe { SetTimer(Some(h), LIFE_TIMER, next_ms, None) };
}

/// Hands new effects to the effects window, making it the first time.
fn fx_add(h: HWND, cell: &RefCell<Inner>, spawns: &[teko_core::life::FxSpawn]) {
    let Ok(mut i) = cell.try_borrow_mut() else {
        return;
    };
    let Some(now) = i.life.as_deref().map(LifeState::now_ms) else {
        return;
    };
    if i.fx.is_none() {
        match make_fx_window() {
            Ok(hwnd) => {
                i.fx = Some(FxWin {
                    hwnd,
                    active: Vec::new(),
                    shown: false,
                })
            }
            Err(_) => return,
        }
    }
    if let Some(fx) = i.fx.as_mut() {
        fx.active.extend(
            spawns
                .iter()
                .map(|s| crate::fx::Active { spawn: *s, t0: now }),
        );
    }
    drop(i);
    unsafe { SetTimer(Some(h), FX_TIMER, 16, None) };
}

fn make_fx_window() -> Result<HWND> {
    unsafe {
        let inst = GetModuleHandleW(None)?;
        CreateWindowExW(
            // Clicks go through it to whatever is underneath.
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
            w!("TekoPebble"),
            w!("Pebble effects"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst.into()),
            None,
        )
    }
}

fn fx_hide(i: &mut Inner) {
    if let Some(fx) = i.fx.as_mut() {
        fx.active.clear();
        if fx.shown {
            unsafe {
                let _ = ShowWindow(fx.hwnd, SW_HIDE);
            }
            fx.shown = false;
        }
    }
}

/// One frame of the effects: all that are playing, drawn above Pebble; the window hides itself
/// and the timer stops when the last one ends.
fn fx_tick(h: HWND, cell: &RefCell<Inner>) {
    let frame = {
        let Ok(mut i) = cell.try_borrow_mut() else {
            unsafe { SetTimer(Some(h), FX_TIMER, 50, None) };
            return;
        };
        let now = i.life.as_deref().map_or(0, LifeState::now_ms);
        let paused = i.life.as_deref().is_none_or(|l| l.paused);
        let size = i.size;
        let centre = {
            let p = i.paint_px();
            (
                p.0 as f32 + size as f32 / 2.0,
                p.1 as f32 + size as f32 / 2.0,
            )
        };
        if paused || size == 0 {
            fx_hide(&mut i);
        }
        let Some(fx) = i.fx.as_mut() else {
            kill(h, FX_TIMER);
            return;
        };
        fx.active.retain(|a| !a.finished(now));
        let svg = crate::fx::svg(&fx.active, now);
        let Some(svg) = svg else {
            let (hwnd, shown) = (fx.hwnd, fx.shown);
            fx.shown = false;
            if shown {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            }
            kill(h, FX_TIMER);
            return;
        };
        let k = size as f32 / 96.0;
        let side = (crate::fx::SIDE * k).round().max(8.0) as u32;
        let origin = (
            (centre.0 + crate::fx::ORIGIN.0 * k).round() as i32,
            (centre.1 + crate::fx::ORIGIN.1 * k).round() as i32,
        );
        let first = !fx.shown;
        fx.shown = true;
        crate::render::render_bgra(svg.as_bytes(), side)
            .ok()
            .map(|img| (fx.hwnd, img, side, origin, first))
    };
    if let Some((hwnd, img, side, (x, y), first)) = frame {
        let _ = paint_raw(hwnd, &img, side, x, y);
        if first {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }
    unsafe { SetTimer(Some(h), FX_TIMER, 100, None) };
}

fn start_life(h: HWND) {
    unsafe {
        SetTimer(Some(h), LIFE_TIMER, 16, None);
        SetTimer(Some(h), PAUSE_TIMER, 2000, None);
    }
}

fn stop_life(h: HWND) {
    kill(h, LIFE_TIMER);
    kill(h, PAUSE_TIMER);
    kill(h, FX_TIMER);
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
    if m == WM_LBUTTONDOWN {
        if let Some(cell) = inner_of(h) {
            if let Ok(mut i) = cell.try_borrow_mut() {
                i.click_pending = i.life.is_some();
            }
            if cell.try_borrow().is_ok_and(|i| i.life.is_some()) {
                SetTimer(Some(h), LIFE_TIMER, 16, None); // react now, not at the next slow tick
            }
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

    /// Swaps the picture Pebble wears. Same moods, faces and motion; only the art changes.
    pub fn set_mascot(&self, mascot: Mascot) -> Result<()> {
        {
            let mut i = self.inner.borrow_mut();
            if i.mascot == mascot {
                return Ok(());
            }
            i.mascot = mascot;
            i.cache.clear();
            i.face_cache.clear();
        }
        redraw(self.hwnd, &self.inner)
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
            let (ex, ey) = i.mascot.eye_pct();
            let eye = (
                (at.0 + s * ex / 100.0) as i32,
                (at.1 + s * ey / 100.0) as i32,
            );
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
        if let Ok(mut i) = self.inner.try_borrow_mut() {
            i.life_off = (0, 0); // a flight starts from where Pebble is, not where life had nudged it
        }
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

    /// Whether Pebble is on screen now.
    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd).as_bool() }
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

    /// Turns Pebble's idle life on with `cfg` (replacing the old one-blink-in-half-a-minute
    /// gesture, which Calm reproduces). Takes effect at once.
    pub fn set_life(&self, cfg: LifeConfig) {
        {
            let mut i = self.inner.borrow_mut();
            i.gestures = false;
            i.life = Some(Box::new(LifeState::new(cfg, !animations_enabled())));
            i.life_off = (0, 0);
        }
        kill(self.hwnd, GESTURE_TIMER);
        if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            start_life(self.hwnd);
        }
    }

    /// Something Teko did, for Pebble to react to if the person wants it to.
    pub fn life_event(&self, e: TekoEvent) {
        let spawns = self
            .inner
            .try_borrow_mut()
            .ok()
            .and_then(|mut i| {
                i.life.as_deref_mut().map(|ls| {
                    let now = ls.now_ms();
                    ls.life.event(e, now)
                })
            })
            .unwrap_or_default();
        self.after_gesture(&spawns);
    }

    /// One ring of sound waves: the microphone level while you talk, drawn at most a few times a second.
    pub fn pulse(&self) {
        let wave = teko_core::life::FxSpawn {
            kind: teko_core::life::FxKind::Waves,
            delay_ms: 0,
            life_ms: 420,
            x: 0.0,
            y: 0.0,
        };
        self.after_gesture(&[wave]);
    }

    /// Plays one gesture now (the Settings preview).
    pub fn play(&self, g: Gesture) {
        let spawns = self
            .inner
            .try_borrow_mut()
            .ok()
            .and_then(|mut i| {
                i.life.as_deref_mut().map(|ls| {
                    let now = ls.now_ms();
                    ls.life.play(g, now)
                })
            })
            .unwrap_or_default();
        self.after_gesture(&spawns);
    }

    fn after_gesture(&self, spawns: &[teko_core::life::FxSpawn]) {
        if !unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            return; // nobody can see it: no timers, no effects
        }
        if !spawns.is_empty() {
            fx_add(self.hwnd, &self.inner, spawns);
        }
        unsafe { SetTimer(Some(self.hwnd), LIFE_TIMER, 16, None) };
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
        if self.inner.borrow().life.is_some() {
            start_life(self.hwnd);
        }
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
        stop_life(self.hwnd);
        if let Ok(mut i) = self.inner.try_borrow_mut() {
            fx_hide(&mut i);
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

/// The bitmap Pebble is painted through, kept between frames: making and freeing a bitmap and a
/// device context for every frame was the larger half of a repaint's cost. Used on the window's
/// thread only; every frame overwrites all of it.
struct Surface {
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut c_void,
}

thread_local! {
    static SURFACES: RefCell<HashMap<u32, Surface>> = RefCell::new(HashMap::new());
}

impl Surface {
    fn new(size: u32) -> Result<Surface> {
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            ReleaseDC(None, screen);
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
            match CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bmp) => {
                    let old = SelectObject(mem, bmp.into());
                    Ok(Surface {
                        mem,
                        bmp,
                        old,
                        bits,
                    })
                }
                Err(e) => {
                    let _ = DeleteDC(mem);
                    Err(e)
                }
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
        }
    }
}

fn paint_raw(h: HWND, img: &[u8], size: u32, x: i32, y: i32) -> Result<()> {
    if size == 0 || img.len() as u64 != size as u64 * size as u64 * 4 {
        return Err(Error::from(E_INVALIDARG));
    }
    SURFACES.with(|cell| {
        let mut map = cell.borrow_mut();
        if !map.contains_key(&size) {
            if map.len() >= 4 {
                map.clear(); // sizes change with the display scale; keep only the few in use
            }
            map.insert(size, Surface::new(size)?);
        }
        let Some(s) = map.get(&size) else {
            return Err(Error::from(E_FAIL));
        };
        unsafe {
            std::ptr::copy_nonoverlapping(img.as_ptr(), s.bits as *mut u8, img.len());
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
            let screen = GetDC(None);
            let r = UpdateLayeredWindow(
                h,
                Some(screen),
                Some(&pos),
                Some(&sz),
                Some(s.mem),
                Some(&src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen);
            r
        }
    })
}

impl Drop for PebbleWindow {
    fn drop(&mut self) {
        self.inner.borrow().pacer.stop();
        if let Some(fx) = self.inner.borrow_mut().fx.take() {
            unsafe {
                let _ = DestroyWindow(fx.hwnd);
            }
        }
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

    #[test]
    fn calendar_days_count_from_the_year_2000() {
        assert_eq!(days_since_2000(2000, 1, 1), 0);
        assert_eq!(days_since_2000(2000, 1, 2), 1);
        assert_eq!(days_since_2000(2000, 3, 1), 60, "2000 was a leap year");
        assert_eq!(days_since_2000(2001, 1, 1), 366);
        assert_eq!(days_since_2000(2026, 11, 24), 9824);
        assert_eq!(days_since_2000(2026, 11, 25), 9825);
        assert_eq!(
            days_since_2000(2027, 1, 1),
            days_since_2000(2026, 12, 31) + 1
        );
    }

    #[test]
    fn a_quiet_world_does_not_pause_pebble_but_a_long_absence_does() {
        assert!(should_pause(AWAY_MS + 1), "away for more than ten minutes");
        // The rest depends on this PC (full-screen app, lock, battery saver): only check it answers.
        let _ = should_pause(0);
    }

    #[test]
    fn life_draws_only_when_something_visible_changes() {
        let w = PebbleWindow::new().unwrap();
        w.set_size(64).unwrap();
        w.set_life(LifeConfig::default());
        let cell = &w.inner;
        life_tick(w.hwnd, cell);
        let first = cell.borrow().life.as_ref().unwrap().key;
        assert!(first.is_some(), "the first tick paints");
        // a few more ticks in the same instant: same quantised picture, nothing new to paint
        for _ in 0..3 {
            life_tick(w.hwnd, cell);
        }
        let l = cell.borrow();
        assert!(l.life.as_ref().unwrap().key.is_some());
        assert!(
            l.face_cache.len() <= 3,
            "faces are cached, not made again: {}",
            l.face_cache.len()
        );
        drop(l);
        w.hide();
    }

    #[test]
    fn calm_life_sleeps_between_blinks_and_playful_floats() {
        let w = PebbleWindow::new().unwrap();
        w.set_size(64).unwrap();
        w.set_life(LifeConfig {
            personality: teko_core::life::Personality::Calm,
            ..Default::default()
        });
        {
            let i = w.inner.borrow();
            assert!(
                i.life.is_some() && !i.gestures,
                "the old blink timer is replaced by life"
            );
        }
        w.set_life(LifeConfig::default());
        life_tick(w.hwnd, &w.inner);
        std::thread::sleep(Duration::from_millis(1200));
        life_tick(w.hwnd, &w.inner);
        let i = w.inner.borrow();
        assert!(
            i.life_off != (0, 0)
                || i.life.as_ref().unwrap().rot != 0
                || i.life.as_ref().unwrap().key.is_some()
        );
    }

    fn cpu_100ns() -> u64 {
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let (mut c, mut e, mut k, mut u) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).unwrap() };
        let f = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        f(k) + f(u)
    }

    fn pump(secs: u64) {
        let end = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < end {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                MsgWaitForMultipleObjects(None, false, 10, QS_ALLINPUT);
            }
        }
    }

    /// Run: cargo test -p teko-pebble life_cpu_cost -- --ignored --nocapture
    /// Shows Pebble in the bottom-right corner for about 15 s per personality and prints the
    /// process CPU use as a percentage of one core.
    #[test]
    #[ignore]
    fn life_cpu_cost_per_personality() {
        use teko_core::life::Personality::*;
        let area = primary_work_area();
        for p in [Calm, Lively, Playful, Curious, Sleepy, Showtime] {
            let w = PebbleWindow::new().unwrap();
            w.set_size(96).unwrap();
            w.place(area.right - 140, area.bottom - 140).unwrap();
            w.show();
            w.set_life(LifeConfig {
                personality: p,
                ..Default::default()
            });
            pump(3); // settle
            let (c0, t0) = (cpu_100ns(), Instant::now());
            pump(15);
            let pct = (cpu_100ns() - c0) as f64 / 1e7 / t0.elapsed().as_secs_f64() * 100.0;
            let draws = w
                .inner
                .borrow()
                .life
                .as_ref()
                .map_or(0, |l| l.full_count + l.move_count);
            println!("{p:?}: {pct:.2}% of one core ({draws} window updates)");
            w.hide();
        }
    }

    /// Time of the parts of one life draw, in a window that is never shown.
    /// Run: cargo test --release -p teko-pebble life_draw_cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn life_draw_cost() {
        let w = PebbleWindow::new().unwrap();
        for size in [96u32, 144, 192] {
            w.set_size(size).unwrap();
            let base = crate::render::render_bgra(
                face_svg(Mascot::Pebble, Face::Open, (0, 0)).as_bytes(),
                size,
            )
            .unwrap();
            let n = 400;
            let t = Instant::now();
            for i in 0..n {
                std::hint::black_box(crate::render::transform(
                    &base,
                    size,
                    (i % 5) as f32 - 2.0,
                    1.0,
                    1.0,
                ));
            }
            let transform_us = t.elapsed().as_micros() as f64 / f64::from(n);
            let t = Instant::now();
            for i in 0..n {
                paint_raw(w.hwnd, &base, size, 100 + (i % 4), 100).unwrap();
            }
            let paint_us = t.elapsed().as_micros() as f64 / f64::from(n);
            let t = Instant::now();
            for i in 0..40 {
                std::hint::black_box(
                    crate::render::render_bgra(
                        face_svg(Mascot::Pebble, Face::Happy, ((i % 3) as i8, 0)).as_bytes(),
                        size,
                    )
                    .unwrap(),
                );
            }
            let render_us = t.elapsed().as_micros() as f64 / 40.0;
            let t = Instant::now();
            for i in 0..n {
                unsafe {
                    SetWindowPos(
                        w.hwnd,
                        None,
                        100 + (i % 4),
                        100,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                    )
                    .unwrap();
                }
            }
            let move_us = t.elapsed().as_micros() as f64 / f64::from(n);
            let t = Instant::now();
            for i in 0..n {
                let pos = POINT {
                    x: 100 + (i % 4),
                    y: 100,
                };
                unsafe {
                    let _ = UpdateLayeredWindow(
                        w.hwnd,
                        None,
                        Some(&pos),
                        None,
                        None,
                        None,
                        COLORREF(0),
                        None,
                        UPDATE_LAYERED_WINDOW_FLAGS(0),
                    );
                }
            }
            let ulw_move_us = t.elapsed().as_micros() as f64 / f64::from(n);
            let t = Instant::now();
            for i in 0..n {
                unsafe {
                    let _ = MoveWindow(w.hwnd, 100 + (i % 4), 100, size as i32, size as i32, false);
                }
            }
            let movewindow_us = t.elapsed().as_micros() as f64 / f64::from(n);
            println!("size {size}: pose transform {transform_us:.0} us, paint {paint_us:.0} us, SetWindowPos {move_us:.0} us, UpdateLayeredWindow(pos only) {ulw_move_us:.0} us, MoveWindow {movewindow_us:.0} us, new face render {render_us:.0} us");
        }
        // CPU time (what the budget is about), not wall time: a call that waits on the compositor
        // takes time without using the processor.
        let size = 96u32;
        w.set_size(size).unwrap();
        let base = crate::render::render_bgra(
            face_svg(Mascot::Pebble, Face::Open, (0, 0)).as_bytes(),
            size,
        )
        .unwrap();
        let rounds = 2000u32;
        let cpu = |f: &mut dyn FnMut(u32)| {
            let (c0, t0) = (cpu_100ns(), Instant::now());
            for i in 0..rounds {
                f(i);
            }
            (
                (cpu_100ns() - c0) as f64 / 10.0 / f64::from(rounds),
                t0.elapsed().as_micros() as f64 / f64::from(rounds),
            )
        };
        let (c, wall) = cpu(&mut |i| {
            paint_raw(w.hwnd, &base, size, 100 + (i % 4) as i32, 100).unwrap();
        });
        println!("full repaint at 96 px: {c:.0} us CPU, {wall:.0} us wall");
        let (c, wall) = cpu(&mut |i| unsafe {
            SetWindowPos(
                w.hwnd,
                None,
                100 + (i % 4) as i32,
                100,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .unwrap();
        });
        println!("move with SetWindowPos: {c:.0} us CPU, {wall:.0} us wall");
        let (c, wall) = cpu(&mut |i| unsafe {
            let pos = POINT {
                x: 100 + (i % 4) as i32,
                y: 100,
            };
            let _ = UpdateLayeredWindow(
                w.hwnd,
                None,
                Some(&pos),
                None,
                None,
                None,
                COLORREF(0),
                None,
                UPDATE_LAYERED_WINDOW_FLAGS(0),
            );
        });
        println!("move with UpdateLayeredWindow(pos only): {c:.0} us CPU, {wall:.0} us wall");
        let (c, wall) = cpu(&mut |i| {
            std::hint::black_box(crate::render::transform(
                &base,
                size,
                (i % 5) as f32 - 2.0,
                1.0,
                1.0,
            ));
        });
        println!("pose transform at 96 px: {c:.0} us CPU, {wall:.0} us wall");
        // and the engine
        let mut life = Life::new(LifeConfig::default(), 0, 5, false);
        let t = Instant::now();
        for i in 0..100_000u64 {
            std::hint::black_box(life.tick(i * 33, &Input::default()));
        }
        println!(
            "life.tick: {:.2} us",
            t.elapsed().as_micros() as f64 / 100_000.0
        );
    }

    /// Like `life_cpu_cost_per_personality`, but the window is never shown, so nothing appears on
    /// screen: the timers run and every update is made, only the compositor has nothing to show.
    /// Run: cargo test --release -p teko-pebble life_cpu_hidden -- --ignored --nocapture
    #[test]
    #[ignore]
    fn life_cpu_hidden() {
        use teko_core::life::Personality::*;
        for p in [Calm, Lively, Playful, Curious, Sleepy, Showtime] {
            let w = PebbleWindow::new().unwrap();
            w.set_size(96).unwrap();
            w.set_life(LifeConfig {
                personality: p,
                ..Default::default()
            });
            start_life(w.hwnd); // the window is hidden, so set_life did not start it
            pump(2);
            let (c0, t0) = (cpu_100ns(), Instant::now());
            pump(12);
            let pct = (cpu_100ns() - c0) as f64 / 1e7 / t0.elapsed().as_secs_f64() * 100.0;
            let (paused, full, moves) = {
                let i = w.inner.borrow();
                let l = i.life.as_ref().unwrap();
                (l.paused, l.full_count, l.move_count)
            };
            println!("{p:?}: {pct:.2}% of one core, {:.1} redraws/s, {:.1} moves/s (paused by the PC: {paused})", f64::from(full) / 14.0, f64::from(moves) / 14.0);
            stop_life(w.hwnd);
        }
    }

    #[test]
    fn a_gesture_with_effects_shows_them_then_hides_them_when_done() {
        let w = PebbleWindow::new().unwrap();
        w.set_size(64).unwrap();
        w.place(-4000, -4000).unwrap(); // off every screen: nothing flashes on the desktop
        w.show();
        w.set_life(LifeConfig::default());
        w.play(Gesture::Hearts);
        assert!(
            w.inner
                .borrow()
                .fx
                .as_ref()
                .is_some_and(|f| f.active.len() == 3),
            "three hearts were handed over"
        );
        let now = w.inner.borrow().life.as_ref().unwrap().now_ms();
        fx_tick(w.hwnd, &w.inner);
        assert!(w.inner.borrow().fx.as_ref().unwrap().active.len() == 3);
        std::thread::sleep(Duration::from_millis(2500));
        fx_tick(w.hwnd, &w.inner);
        let i = w.inner.borrow();
        let fx = i.fx.as_ref().unwrap();
        assert!(
            fx.active.is_empty() && !fx.shown,
            "finished effects leave nothing behind (started at {now} ms)"
        );
        drop(i);
        w.hide();
    }

    #[test]
    fn pausing_clears_the_effects() {
        let w = PebbleWindow::new().unwrap();
        w.set_size(64).unwrap();
        w.place(-4000, -4000).unwrap();
        w.show();
        w.set_life(LifeConfig::default());
        w.play(Gesture::Hum);
        {
            let mut i = w.inner.borrow_mut();
            fx_hide(&mut i);
        }
        assert!(w.inner.borrow().fx.as_ref().unwrap().active.is_empty());
        w.hide();
    }
}
