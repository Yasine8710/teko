//! A low-level mouse hook that tells a hand on the mouse from Teko moving the pointer
//! (`hand_moves`): Teko's SetCursorPos never reaches a low-level hook and its clicks come marked
//! injected, so only the person's own mouse counts. It sees every mouse event, so it does the
//! least it can and passes everything through untouched, except, when the person turned it on,
//! a held right button that opens the choice menu (#255).

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{mpsc, Mutex, OnceLock};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEINPUT,
    MOUSE_EVENT_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
    WM_RBUTTONUP,
};

/// Injected events (Teko's or another program's clicks) never count as a hand.
const LLMHF_INJECTED: u32 = 0x1;

/// Physical moves this far apart (ms) belong to one movement of the hand.
const BURST_GAP_MS: u32 = 120;
/// A hand moved the mouse: this many pixels in one movement. A mouse resting on the desk only
/// sends a stray event now and then, far below this.
const HAND_PX: u32 = 24;

static HANDS: AtomicU64 = AtomicU64::new(0);
static LAST_X: AtomicI32 = AtomicI32::new(0);
static LAST_Y: AtomicI32 = AtomicI32::new(0);
static LAST_T: AtomicU32 = AtomicU32::new(0);
static BURST: AtomicU32 = AtomicU32::new(0);

/// How many times the person's own hand moved, clicked or scrolled the mouse since Teko started.
/// Compare two readings: a change means the person took the mouse.
pub fn hand_moves() -> u64 {
    HANDS.load(Ordering::Relaxed)
}

/// One physical move: the pixels of the movement so far (0 starts a new one after a pause).
fn burst(last: (i32, i32, u32), now: (i32, i32, u32), sum: u32) -> u32 {
    if now.2.wrapping_sub(last.2) > BURST_GAP_MS {
        return 0;
    }
    sum + now.0.abs_diff(last.0) + now.1.abs_diff(last.1)
}

/// Counts what the person's own mouse does. Runs inside the hook: atomics only.
fn note_hand(wparam: u32, info: &MSLLHOOKSTRUCT) {
    if info.flags & LLMHF_INJECTED != 0 {
        return;
    }
    match wparam {
        WM_MOUSEMOVE => {
            let now = (info.pt.x, info.pt.y, info.time);
            let last = (
                LAST_X.swap(now.0, Ordering::Relaxed),
                LAST_Y.swap(now.1, Ordering::Relaxed),
                LAST_T.swap(now.2, Ordering::Relaxed),
            );
            let sum = burst(last, now, BURST.load(Ordering::Relaxed));
            if sum >= HAND_PX {
                HANDS.fetch_add(1, Ordering::Relaxed);
                BURST.store(0, Ordering::Relaxed);
            } else {
                BURST.store(sum, Ordering::Relaxed);
            }
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            HANDS.fetch_add(1, Ordering::Relaxed);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- hold the right button (#255)

/// Hold the right button this long (ms) to open the choice menu; 0 is off (the default).
static HOLD_MS: AtomicU32 = AtomicU32::new(0);
/// A right press moving this far (px) before the menu opens is a right-drag: it goes to the app.
const DRAG_PX: u32 = 12;
static RIGHT: AtomicU8 = AtomicU8::new(Right::Idle as u8);
static PRESS: AtomicU64 = AtomicU64::new(0);
static DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOWN_Y: AtomicI32 = AtomicI32::new(0);
static ON_HOLD: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static JOBS: Mutex<Option<mpsc::Sender<Job>>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Right {
    Idle,
    /// Pressed and held back from the app, waiting for the hold time.
    Held,
    /// The menu opened: the release is held back too.
    Fired,
    /// Moved while held: the press was given back, the rest passes through.
    Dragging,
}

impl Right {
    fn from(v: u8) -> Self {
        match v {
            1 => Right::Held,
            2 => Right::Fired,
            3 => Right::Dragging,
            _ => Right::Idle,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    /// Open the menu if press `n` is still held after the hold time.
    Wait(u64),
    /// A short right click: give the app its click back.
    Click,
    /// A right-drag: give the app its press back.
    Press,
}

/// What the hook does with one physical right-button event: the next state, whether the event
/// is held back from the app, and work for the worker thread. `moved` is the distance from the
/// press. Pure, so it is tested without a mouse.
fn right_step(state: Right, msg: u32, moved: u32, on: bool) -> (Right, bool, Option<Job>) {
    match (state, msg) {
        (Right::Idle, WM_RBUTTONDOWN) if on => (Right::Held, true, Some(Job::Wait(0))),
        (Right::Held, WM_MOUSEMOVE) if moved > DRAG_PX => {
            (Right::Dragging, false, Some(Job::Press))
        }
        (Right::Held, WM_RBUTTONUP) => (Right::Idle, true, Some(Job::Click)),
        (Right::Fired, WM_RBUTTONUP) => (Right::Idle, true, None),
        (Right::Dragging, WM_RBUTTONUP) => (Right::Idle, false, None),
        (s, _) => (s, false, None),
    }
}

/// Turns hold-to-open on (`ms` > 0) or off. `on_hold` runs on a worker thread when it fires.
pub fn set_right_hold(ms: u32, on_hold: impl Fn() + Send + Sync + 'static) {
    let _ = ON_HOLD.set(Box::new(on_hold));
    HOLD_MS.store(ms, Ordering::Relaxed);
    let mut jobs = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    if jobs.is_none() && ms > 0 {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                work(job);
            }
        });
        *jobs = Some(tx);
    }
}

fn work(job: Job) {
    match job {
        Job::Wait(n) => {
            std::thread::sleep(std::time::Duration::from_millis(
                HOLD_MS.load(Ordering::Relaxed).into(),
            ));
            let still = PRESS.load(Ordering::Relaxed) == n
                && RIGHT
                    .compare_exchange(
                        Right::Held as u8,
                        Right::Fired as u8,
                        Ordering::AcqRel,
                        Ordering::Relaxed,
                    )
                    .is_ok();
            if still {
                if let Some(f) = ON_HOLD.get() {
                    f();
                }
            }
        }
        Job::Click => send_right(&[MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP]),
        Job::Press => send_right(&[MOUSEEVENTF_RIGHTDOWN]),
    }
}

/// Injected, so the hook lets these through untouched.
fn send_right(flags: &[MOUSE_EVENT_FLAGS]) {
    let inputs: Vec<INPUT> = flags
        .iter()
        .map(|f| INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dwFlags: *f,
                    ..Default::default()
                },
            },
        })
        .collect();
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
}

/// Runs inside the hook: atomics and a channel send only. true holds the event back.
fn note_right(msg: u32, info: &MSLLHOOKSTRUCT) -> bool {
    if info.flags & LLMHF_INJECTED != 0
        || !matches!(msg, WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MOUSEMOVE)
    {
        return false;
    }
    let state = Right::from(RIGHT.load(Ordering::Acquire));
    if msg == WM_MOUSEMOVE && state != Right::Held {
        return false; // the common case: one load, nothing else
    }
    let moved = info.pt.x.abs_diff(DOWN_X.load(Ordering::Relaxed))
        + info.pt.y.abs_diff(DOWN_Y.load(Ordering::Relaxed));
    let on = HOLD_MS.load(Ordering::Relaxed) > 0;
    let (next, swallow, job) = right_step(state, msg, moved, on);
    // The worker may have fired meanwhile: then this release belongs to Fired.
    if RIGHT
        .compare_exchange(state as u8, next as u8, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        let (next, swallow, _) = right_step(Right::Fired, msg, moved, on);
        RIGHT.store(next as u8, Ordering::Release);
        return swallow;
    }
    let job = match job {
        Some(Job::Wait(_)) => {
            DOWN_X.store(info.pt.x, Ordering::Relaxed);
            DOWN_Y.store(info.pt.y, Ordering::Relaxed);
            Some(Job::Wait(PRESS.fetch_add(1, Ordering::Relaxed) + 1))
        }
        j => j,
    };
    if let Some(j) = job {
        let sent = JOBS
            .try_lock()
            .ok()
            .and_then(|g| g.as_ref().map(|tx| tx.send(j).is_ok()))
            .unwrap_or(false);
        if !sent {
            // No worker: never keep the person's click.
            RIGHT.store(Right::Idle as u8, Ordering::Release);
            return false;
        }
    }
    swallow
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL with code >= 0, lparam points at a MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        note_hand(wparam.0 as u32, info);
        if note_right(wparam.0 as u32, info) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs the hook once, on a thread of its own with a message loop (a low-level hook only
/// works while its thread pumps messages).
pub fn start() -> Result<(), String> {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if STARTED.swap(true, Ordering::Relaxed) {
        return Err("the mouse hook is already started".into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let module = unsafe { GetModuleHandleW(None) }.map(|m| HINSTANCE(m.0));
        let installed = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook), module.ok(), 0) };
        let failed = installed.is_err();
        let _ = tx.send(installed.map(|_| ()).map_err(|e| e.to_string()));
        if failed {
            return;
        }
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {}
    });
    rx.recv().map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_is_a_real_movement_not_a_stray_event() {
        assert_eq!(burst((100, 100, 1000), (103, 101, 1008), 0), 4);
        assert_eq!(
            burst((100, 100, 1000), (130, 100, 1500), 20),
            0,
            "after a pause it starts over"
        );
        let mut sum = 0;
        let mut last = (500, 500, 0u32);
        for i in 1..=6u32 {
            let now = (500 + 5 * i as i32, 500, 8 * i);
            sum = burst(last, now, sum);
            last = now;
        }
        assert!(sum >= HAND_PX, "a hand moving 30 px in 50 ms: {sum}");
        let (mut sum, mut last) = (0, (500, 500, 0u32));
        for i in 1..=20u32 {
            let now = (500 + i as i32, 500, 400 * i);
            sum = burst(last, now, sum);
            last = now;
        }
        assert!(
            sum < HAND_PX,
            "a resting mouse drifting 1 px now and then: {sum}"
        );
    }

    #[test]
    fn a_held_right_button_opens_the_menu_and_a_short_one_stays_a_click() {
        let on = true;
        // press: held back, the timer starts
        let (s, swallow, job) = right_step(Right::Idle, WM_RBUTTONDOWN, 0, on);
        assert_eq!((s, swallow, job), (Right::Held, true, Some(Job::Wait(0))));
        // short release: the app gets its whole click back (context menu not lost)
        assert_eq!(
            right_step(s, WM_RBUTTONUP, 0, on),
            (Right::Idle, true, Some(Job::Click))
        );
        // held past the time (the worker sets Fired): the release is held back too
        assert_eq!(
            right_step(Right::Fired, WM_RBUTTONUP, 0, on),
            (Right::Idle, true, None)
        );
        // a small wobble is still a hold; a real move is a right-drag given back to the app
        assert_eq!(
            right_step(Right::Held, WM_MOUSEMOVE, DRAG_PX, on).0,
            Right::Held
        );
        assert_eq!(
            right_step(Right::Held, WM_MOUSEMOVE, DRAG_PX + 1, on),
            (Right::Dragging, false, Some(Job::Press))
        );
        assert_eq!(
            right_step(Right::Dragging, WM_RBUTTONUP, 50, on),
            (Right::Idle, false, None)
        );
    }

    #[test]
    fn off_by_default_every_right_click_passes_untouched() {
        assert_eq!(HOLD_MS.load(Ordering::Relaxed), 0);
        assert_eq!(
            right_step(Right::Idle, WM_RBUTTONDOWN, 0, false),
            (Right::Idle, false, None)
        );
        assert_eq!(
            right_step(Right::Idle, WM_RBUTTONUP, 0, false),
            (Right::Idle, false, None)
        );
        let info = MSLLHOOKSTRUCT::default();
        assert!(
            !note_right(WM_RBUTTONDOWN, &info),
            "off: the hook never holds a click back"
        );
        let injected = MSLLHOOKSTRUCT {
            flags: LLMHF_INJECTED,
            ..Default::default()
        };
        assert!(
            !note_right(WM_RBUTTONDOWN, &injected),
            "Teko's own replayed click passes"
        );
    }

    #[test]
    fn injected_events_never_count_as_a_hand() {
        let mut info = MSLLHOOKSTRUCT {
            flags: LLMHF_INJECTED,
            ..Default::default()
        };
        let before = hand_moves();
        note_hand(WM_LBUTTONDOWN, &info);
        assert_eq!(hand_moves(), before, "Teko's own click");
        info.flags = 0;
        note_hand(WM_LBUTTONDOWN, &info);
        assert_eq!(hand_moves(), before + 1, "the person's click");
    }
}
