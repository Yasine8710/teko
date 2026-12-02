//! A mouse side button as a trigger. A low-level hook sees every mouse event, so it does the
//! least it can: only the chosen side button is swallowed (down and up, so no app sees half a
//! click), everything else passes untouched. The callback runs on the hook thread, so it must
//! only hand the work to another thread.
//! The same hook tells a hand on the mouse from Teko moving the pointer (`hand_moves`): Teko's
//! SetCursorPos never reaches a low-level hook and its clicks come marked injected, so only the
//! person's own mouse counts.

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::OnceLock;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, SetWindowsHookExW, MSG, MSLLHOOKSTRUCT, WH_MOUSE_LL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN,
    WM_XBUTTONDOWN, WM_XBUTTONUP,
};

/// Injected events (another program's clicks) never trigger it.
const LLMHF_INJECTED: u32 = 0x1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Off,
    Back,
    Forward,
}

impl Button {
    /// "back" and "forward" name the side buttons; anything else is off.
    pub fn parse(value: &str) -> Self {
        match value {
            "back" => Self::Back,
            "forward" => Self::Forward,
            _ => Self::Off,
        }
    }

    /// The XBUTTON number Windows reports: 1 is Back, 2 is Forward.
    fn xbutton(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Back => 1,
            Self::Forward => 2,
        }
    }
}

static WANTED: AtomicU8 = AtomicU8::new(0);
static ON_PRESS: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

pub fn set_button(button: Button) {
    WANTED.store(button.xbutton(), Ordering::Relaxed);
}

/// Which XBUTTON an event carries: the high word of `mouseData`.
fn xbutton_of(mouse_data: u32) -> u8 {
    ((mouse_data >> 16) & 0xffff) as u8
}

/// Whether the hook takes this event: the chosen side button, from a real device.
fn swallows(wanted: u8, mouse_data: u32, flags: u32) -> bool {
    wanted != 0 && flags & LLMHF_INJECTED == 0 && xbutton_of(mouse_data) == wanted
}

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

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL with code >= 0, lparam points at a MSLLHOOKSTRUCT.
        note_hand(wparam.0 as u32, unsafe {
            &*(lparam.0 as *const MSLLHOOKSTRUCT)
        });
    }
    if code >= 0 && matches!(wparam.0 as u32, WM_XBUTTONDOWN | WM_XBUTTONUP) {
        // SAFETY: for WH_MOUSE_LL with code >= 0, lparam points at a MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if swallows(WANTED.load(Ordering::Relaxed), info.mouseData, info.flags) {
            if wparam.0 as u32 == WM_XBUTTONDOWN {
                if let Some(f) = ON_PRESS.get() {
                    f();
                }
            }
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs the hook once, on a thread of its own with a message loop (a low-level hook only
/// works while its thread pumps messages). Until `set_button` picks a button it passes
/// everything through.
pub fn start(on_press: impl Fn() + Send + Sync + 'static) -> Result<(), String> {
    ON_PRESS
        .set(Box::new(on_press))
        .map_err(|_| "the mouse hook is already started".to_string())?;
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

    #[test]
    fn settings_words_name_the_side_buttons() {
        assert_eq!(Button::parse("back"), Button::Back);
        assert_eq!(Button::parse("forward"), Button::Forward);
        assert_eq!(Button::parse("off"), Button::Off);
        assert_eq!(Button::parse("middle"), Button::Off);
    }

    #[test]
    fn only_the_chosen_real_side_button_is_swallowed() {
        let back = 1 << 16;
        let forward = 2 << 16;
        assert!(swallows(1, back, 0));
        assert!(!swallows(1, forward, 0));
        assert!(!swallows(0, back, 0), "off passes everything");
        assert!(
            !swallows(1, back, LLMHF_INJECTED),
            "another program's click"
        );
        assert!(swallows(2, forward | 0x1234, 0), "the low word is ignored");
    }
}
