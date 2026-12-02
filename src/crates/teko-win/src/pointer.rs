//! Do it for me: Teko moves the person's real pointer, clicks and turns the wheel. The glide
//! itself is planned in `teko_core::glide`; this only places the pointer and sends the buttons.
//! Windows drops these for an elevated window when Teko is not elevated (`foreground::input_blocked`).
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;

/// One wheel notch, as Windows counts it.
const NOTCH: i32 = 120;

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32, // a negative wheel turn travels as its two's complement
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Left button down and up where the pointer is.
pub fn click_inputs() -> [INPUT; 2] {
    [mouse(MOUSEEVENTF_LEFTDOWN, 0), mouse(MOUSEEVENTF_LEFTUP, 0)]
}

/// `notches` turns of the wheel: positive scrolls the page down (the wheel turns toward the
/// person, which Windows counts as negative).
pub fn wheel_input(notches: i32) -> INPUT {
    mouse(MOUSEEVENTF_WHEEL, -notches * NOTCH)
}

fn send(inputs: &[INPUT]) -> bool {
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

/// Puts the pointer at (x, y), in screen pixels.
pub fn place(x: i32, y: i32) -> bool {
    unsafe { SetCursorPos(x, y) }.is_ok()
}

pub fn click() -> bool {
    send(&click_inputs())
}

pub fn wheel(notches: i32) -> bool {
    send(&[wheel_input(notches)])
}

// No test here moves the real pointer: the person's desktop is never touched by tests.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_left_down_then_left_up_in_place() {
        let [down, up] = click_inputs();
        for (i, flags) in [(down, MOUSEEVENTF_LEFTDOWN), (up, MOUSEEVENTF_LEFTUP)] {
            assert_eq!(i.r#type, INPUT_MOUSE);
            let mi = unsafe { i.Anonymous.mi };
            assert_eq!(mi.dwFlags, flags);
            assert_eq!(
                (mi.dx, mi.dy),
                (0, 0),
                "no move: it clicks where Teko put the pointer"
            );
        }
    }

    #[test]
    fn scrolling_down_turns_the_wheel_toward_the_person() {
        let down = unsafe { wheel_input(3).Anonymous.mi };
        assert_eq!(down.dwFlags, MOUSEEVENTF_WHEEL);
        assert_eq!(down.mouseData as i32, -360);
        let up = unsafe { wheel_input(-2).Anonymous.mi };
        assert_eq!(up.mouseData as i32, 240);
    }
}
