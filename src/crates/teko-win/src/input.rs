//! Keyboard injection. Orbit lesson 2: never emit a stray Alt key-up (it opens KeyTips and eats Ctrl+C).
use std::{
    thread,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE,
    VK_LBUTTON, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};

pub use windows::Win32::UI::Input::KeyboardAndMouse::{VK_C, VK_V};

const MODIFIERS: [VIRTUAL_KEY; 5] = [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    /// The user kept holding Ctrl/Shift/Alt/Win past the timeout.
    ModifiersHeld,
    /// The foreground window is not the one we meant to type into.
    WrongWindow,
    /// SendInput injected fewer events than asked (blocked by another input source).
    Blocked,
}

/// Read-only: whether the left mouse button is held (never injects input).
pub fn left_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 }
}

/// Read-only: the mouse position in screen pixels.
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// Read-only, for the cheat sheet: (Ctrl and Alt are down, any other key or Shift/Win is down).
pub fn ctrl_alt_state() -> (bool, bool) {
    let down = |vk: i32| unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 };
    let ctrl_alt = down(VK_CONTROL.0 as i32) && down(VK_MENU.0 as i32);
    if !ctrl_alt {
        return (false, false);
    }
    // 0x08..=0xFE minus Ctrl/Alt (generic 0x11-0x12, left/right 0xA2-0xA5); mouse buttons below 0x08.
    let other = (0x08..=0xFE)
        .filter(|vk| !matches!(vk, 0x11 | 0x12 | 0xA2..=0xA5))
        .any(down);
    (true, other)
}

/// Read-only check for speech cancellation; never injects keyboard input.
pub fn escape_down() -> bool {
    unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000 != 0 }
}

/// Read-only: whether the digit key `d` (top row or number pad) is held. For the Guide choice.
/// Read-only: whether Enter is held.
pub fn enter_down() -> bool {
    unsafe { GetAsyncKeyState(0x0D) as u16 & 0x8000 != 0 }
}

pub fn digit_down(d: u8) -> bool {
    let (top, pad) = (0x30 + i32::from(d), 0x60 + i32::from(d));
    unsafe { (GetAsyncKeyState(top) | GetAsyncKeyState(pad)) as u16 & 0x8000 != 0 }
}

/// When the last keyboard or mouse input happened (milliseconds since Windows started). Teko's
/// own typing counts too: read it right after typing to notice input that came later.
pub fn last_input_tick() -> u32 {
    let mut info = windows::Win32::UI::Input::KeyboardAndMouse::LASTINPUTINFO {
        cbSize: std::mem::size_of::<windows::Win32::UI::Input::KeyboardAndMouse::LASTINPUTINFO>()
            as u32,
        dwTime: 0,
    };
    let _ = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetLastInputInfo(&mut info) };
    info.dwTime
}

/// True while any of Ctrl, Shift, Alt or Win is physically down.
pub fn modifiers_down() -> bool {
    MODIFIERS
        .iter()
        .any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0)
}

/// True while the person presses a mouse button, or a key that types or moves the cursor. Keys
/// pressed with Ctrl, Alt, Shift or Win held are shortcuts and do not count; neither does Esc.
pub fn foreign_input() -> bool {
    let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8000 != 0;
    if [0x01u16, 0x02, 0x04].into_iter().any(down) {
        return true; // left, right or middle mouse button
    }
    if modifiers_down() {
        return false;
    }
    // Everything else from Backspace to the OEM keys, minus modifiers, Esc and injected
    // characters (VK_PACKET).
    (0x08u16..=0xFE)
        .filter(|vk| !matches!(vk, 0x10..=0x12 | 0x1B | 0x5B | 0x5C | 0xA0..=0xA5 | 0xE7))
        .any(down)
}

/// Waits until no modifier is held. Returns false on timeout.
pub fn wait_modifiers_released(timeout: Duration) -> bool {
    let end = Instant::now() + timeout;
    loop {
        if !modifiers_down() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unsafe { MapVirtualKeyW(vk.0 as u32, MAPVK_VK_TO_VSC) } as u16,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Ctrl down, vk down, vk up, Ctrl up. Nothing else, Alt never appears.
pub fn ctrl_key_inputs(vk: VIRTUAL_KEY) -> [INPUT; 4] {
    [
        key(VK_CONTROL, false),
        key(vk, false),
        key(vk, true),
        key(VK_CONTROL, true),
    ]
}

/// Sends Ctrl+`vk` only after every modifier is released (Ctrl+Shift+C opens devtools)
/// and only if `target` is still the foreground window.
pub fn send_ctrl_key(vk: VIRTUAL_KEY, target: isize, wait: Duration) -> Result<(), InputError> {
    if !wait_modifiers_released(wait) {
        return Err(InputError::ModifiersHeld);
    }
    if target == 0 || unsafe { GetForegroundWindow() }.0 as isize != target {
        return Err(InputError::WrongWindow);
    }
    let inputs = ctrl_key_inputs(vk);
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(InputError::Blocked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LMENU, VK_RMENU};

    #[test]
    fn ctrl_combo_is_balanced_and_has_no_alt() {
        let seq = ctrl_key_inputs(VK_C);
        let keys: Vec<(u16, bool)> = seq
            .iter()
            .map(|i| unsafe {
                (
                    i.Anonymous.ki.wVk.0,
                    i.Anonymous.ki.dwFlags.contains(KEYEVENTF_KEYUP),
                )
            })
            .collect();
        assert_eq!(
            keys,
            [
                (VK_CONTROL.0, false),
                (VK_C.0, false),
                (VK_C.0, true),
                (VK_CONTROL.0, true)
            ]
        );
        for (vk, _) in keys {
            assert!(![VK_MENU.0, VK_LMENU.0, VK_RMENU.0].contains(&vk));
        }
    }

    #[test]
    fn wrong_window_is_refused_before_any_input() {
        // Target 0 is refused outright, so this returns before SendInput. Safe on the live desktop.
        if modifiers_down() {
            return; // owner is holding a key right now; nothing to check
        }
        assert_eq!(
            send_ctrl_key(VK_C, 0, Duration::from_millis(50)),
            Err(InputError::WrongWindow)
        );
    }
}
