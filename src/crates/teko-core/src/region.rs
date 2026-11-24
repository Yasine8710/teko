//! The screen area a person drags on a picker page, mapped to real screen pixels.
//!
//! One picker window covers one monitor, so its page measures in that monitor's CSS pixels. The
//! monitor's scale factor and position turn those into the physical pixels Windows captures.

/// A monitor in physical screen pixels. `x` and `y` can be negative (a monitor left of or above
/// the main one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

/// A rectangle in the picker page's CSS pixels, from the top left of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dragged {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A screen rectangle in physical pixels, absolute (not relative to a monitor).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Smaller than this is a stray click, not an area. Physical pixels.
pub const MIN_EDGE: i32 = 12;

/// `dragged` in screen pixels, kept inside the monitor. None for a click, a NaN or a bad scale.
pub fn to_screen(dragged: &Dragged, scale: f64, mon: &Monitor) -> Option<Area> {
    let values = [dragged.x, dragged.y, dragged.w, dragged.h, scale];
    if values.iter().any(|v| !v.is_finite()) || scale <= 0.0 {
        return None;
    }
    // Normalise a drag that went up or left.
    let (x0, x1) = (
        dragged.x.min(dragged.x + dragged.w),
        dragged.x.max(dragged.x + dragged.w),
    );
    let (y0, y1) = (
        dragged.y.min(dragged.y + dragged.h),
        dragged.y.max(dragged.y + dragged.h),
    );
    let clamp = |v: f64, max: u32| (v * scale).round().clamp(0.0, f64::from(max)) as i32;
    let (left, right) = (clamp(x0, mon.w), clamp(x1, mon.w));
    let (top, bottom) = (clamp(y0, mon.h), clamp(y1, mon.h));
    let (w, h) = (right - left, bottom - top);
    (w >= MIN_EDGE && h >= MIN_EDGE).then_some(Area {
        x: mon.x + left,
        y: mon.y + top,
        w,
        h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Monitor = Monitor {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };

    fn drag(x: f64, y: f64, w: f64, h: f64) -> Dragged {
        Dragged { x, y, w, h }
    }

    #[test]
    fn css_pixels_become_screen_pixels_with_the_scale() {
        assert_eq!(
            to_screen(&drag(100.0, 50.0, 300.0, 200.0), 1.0, &MAIN),
            Some(Area {
                x: 100,
                y: 50,
                w: 300,
                h: 200
            })
        );
        assert_eq!(
            to_screen(&drag(100.0, 50.0, 300.0, 200.0), 1.5, &MAIN),
            Some(Area {
                x: 150,
                y: 75,
                w: 450,
                h: 300
            })
        );
        assert_eq!(
            to_screen(&drag(10.0, 10.0, 100.0, 100.0), 2.0, &MAIN),
            Some(Area {
                x: 20,
                y: 20,
                w: 200,
                h: 200
            })
        );
    }

    #[test]
    fn a_monitor_left_of_or_above_the_main_one_keeps_its_offset() {
        let left = Monitor {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        };
        assert_eq!(
            to_screen(&drag(100.0, 100.0, 200.0, 100.0), 1.0, &left),
            Some(Area {
                x: -1820,
                y: 100,
                w: 200,
                h: 100
            })
        );
        let above = Monitor {
            x: 300,
            y: -1080,
            w: 1920,
            h: 1080,
        };
        assert_eq!(
            to_screen(&drag(0.0, 0.0, 50.0, 50.0), 1.0, &above),
            Some(Area {
                x: 300,
                y: -1080,
                w: 50,
                h: 50
            })
        );
    }

    #[test]
    fn a_drag_that_went_up_or_left_is_the_same_area() {
        let down = to_screen(&drag(100.0, 100.0, 200.0, 150.0), 1.0, &MAIN);
        let up = to_screen(&drag(300.0, 250.0, -200.0, -150.0), 1.0, &MAIN);
        assert_eq!(up, down);
        assert!(up.is_some());
    }

    #[test]
    fn the_area_stays_inside_the_monitor() {
        assert_eq!(
            to_screen(&drag(1800.0, 1000.0, 500.0, 500.0), 1.0, &MAIN),
            Some(Area {
                x: 1800,
                y: 1000,
                w: 120,
                h: 80
            })
        );
        assert_eq!(
            to_screen(&drag(-50.0, -50.0, 100.0, 100.0), 1.0, &MAIN),
            Some(Area {
                x: 0,
                y: 0,
                w: 50,
                h: 50
            })
        );
        assert_eq!(
            to_screen(&drag(2000.0, 0.0, 100.0, 100.0), 1.0, &MAIN),
            None,
            "wholly outside"
        );
    }

    #[test]
    fn a_stray_click_or_bad_numbers_pick_nothing() {
        assert_eq!(
            to_screen(&drag(10.0, 10.0, 11.0, 200.0), 1.0, &MAIN),
            None,
            "too narrow"
        );
        assert_eq!(
            to_screen(&drag(10.0, 10.0, 200.0, 5.0), 1.0, &MAIN),
            None,
            "too short"
        );
        assert_eq!(
            to_screen(&drag(10.0, 10.0, 12.0, 12.0), 1.0, &MAIN).map(|a| (a.w, a.h)),
            Some((12, 12)),
            "exactly the minimum"
        );
        assert_eq!(
            to_screen(&drag(f64::NAN, 0.0, 100.0, 100.0), 1.0, &MAIN),
            None
        );
        assert_eq!(
            to_screen(&drag(0.0, 0.0, f64::INFINITY, 100.0), 1.0, &MAIN),
            None
        );
        assert_eq!(to_screen(&drag(0.0, 0.0, 100.0, 100.0), 0.0, &MAIN), None);
        assert_eq!(to_screen(&drag(0.0, 0.0, 100.0, 100.0), -1.0, &MAIN), None);
    }
}
