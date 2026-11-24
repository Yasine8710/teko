//! Where Pebble rests: a corner of the monitor work area (taskbar excluded).

use crate::settings::Corner;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Top-left pixel for a `size`x`size` Pebble in `corner`, `margin` px from the edges.
/// Clamped so Pebble never leaves the work area, even when it is smaller than size + 2*margin.
pub fn dock_origin(work: Rect, corner: Corner, size: i32, margin: i32) -> (i32, i32) {
    let min_x = work.left + margin;
    let min_y = work.top + margin;
    let max_x = (work.right - margin - size).max(work.left);
    let max_y = (work.bottom - margin - size).max(work.top);
    let (x, y) = match corner {
        Corner::TopLeft => (min_x, min_y),
        Corner::TopRight => (max_x, min_y),
        Corner::BottomLeft => (min_x, max_y),
        Corner::BottomRight => (max_x, max_y),
    };
    (x.min(max_x).max(work.left), y.min(max_y).max(work.top))
}

/// Top-left for a `size`x`size` Pebble next to `point` (the cursor): above-right by `gap` px,
/// flipped left/below near the work-area edges, and always inside the work area.
pub fn beside(point: (i32, i32), size: i32, gap: i32, work: Rect) -> (i32, i32) {
    let (px, py) = point;
    let x = if px + gap + size <= work.right {
        px + gap
    } else {
        px - gap - size
    };
    let y = if py - gap - size >= work.top {
        py - gap - size
    } else {
        py + gap
    };
    let max_x = (work.right - size).max(work.left);
    let max_y = (work.bottom - size).max(work.top);
    (x.clamp(work.left, max_x), y.clamp(work.top, max_y))
}

/// Where the bubble goes beside Pebble: right of it, bottom edges aligned, so the bubble's small
/// corner points at Pebble. Flips left (`flip_x`) or below the top edge (`flip_y`) when it would
/// leave the work area, then clamps into it. Returns (x, y, flip_x, flip_y).
pub fn bubble_origin(pebble: Rect, w: i32, h: i32, gap: i32, work: Rect) -> (i32, i32, bool, bool) {
    let flip_x = pebble.right + gap + w > work.right;
    let x = if flip_x {
        pebble.left - gap - w
    } else {
        pebble.right + gap
    };
    let flip_y = pebble.bottom - h < work.top;
    let y = if flip_y {
        pebble.top
    } else {
        pebble.bottom - h
    };
    let max_x = (work.right - w).max(work.left);
    let max_y = (work.bottom - h).max(work.top);
    (
        x.clamp(work.left, max_x),
        y.clamp(work.top, max_y),
        flip_x,
        flip_y,
    )
}

/// How much room there is around `c` before the work area ends: left, right, up, down.
pub fn menu_room(c: (i32, i32), work: Rect) -> [i32; 4] {
    [
        c.0 - work.left,
        work.right - c.0,
        c.1 - work.top,
        work.bottom - c.1,
    ]
}

/// The window for a menu around Pebble's centre `c`: `need` is the room wanted on each side
/// (left, right, up, down). The window slides back inside `work` when that room is not there.
/// Returns the window and where `c` sits inside it, so the page can centre the menu on Pebble.
pub fn menu_window(c: (i32, i32), need: [i32; 4], work: Rect) -> (Rect, (i32, i32)) {
    let (w, h) = (need[0] + need[1], need[2] + need[3]);
    let x = (c.0 - need[0]).min(work.right - w).max(work.left);
    let y = (c.1 - need[2]).min(work.bottom - h).max(work.top);
    (
        Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        },
        (c.0 - x, c.1 - y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // 1920x1040 work area: 1080p screen with a 40 px bottom taskbar.
    const WORK: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };

    #[test]
    fn bottom_right_sits_inside_margin() {
        assert_eq!(dock_origin(WORK, Corner::BottomRight, 90, 24), (1806, 926));
    }
    #[test]
    fn top_left_is_margin() {
        assert_eq!(dock_origin(WORK, Corner::TopLeft, 90, 24), (24, 24));
    }
    #[test]
    fn top_right_and_bottom_left() {
        assert_eq!(dock_origin(WORK, Corner::TopRight, 90, 24), (1806, 24));
        assert_eq!(dock_origin(WORK, Corner::BottomLeft, 90, 24), (24, 926));
    }
    #[test]
    fn respects_offset_work_area() {
        // Secondary monitor left of primary, taskbar on top (40 px).
        let w = Rect {
            left: -1280,
            top: 40,
            right: 0,
            bottom: 1024,
        };
        assert_eq!(dock_origin(w, Corner::TopLeft, 90, 24), (-1256, 64));
        assert_eq!(dock_origin(w, Corner::BottomRight, 90, 24), (-114, 910));
    }
    #[test]
    fn never_leaves_tiny_work_area() {
        let w = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let (x, y) = dock_origin(w, Corner::BottomRight, 90, 24);
        assert!(x >= 0 && y >= 0 && x + 90 <= 100 && y + 90 <= 100);
    }

    #[test]
    fn beside_sits_above_right_of_the_cursor() {
        assert_eq!(beside((500, 500), 72, 12, WORK), (512, 416));
    }
    #[test]
    fn beside_flips_at_the_right_and_top_edges() {
        assert_eq!(beside((1900, 30), 72, 12, WORK), (1816, 42));
    }
    #[test]
    fn beside_stays_inside_the_work_area() {
        let (x, y) = beside((-50, 2000), 72, 12, WORK);
        assert!(x >= 0 && y >= 0 && x + 72 <= 1920 && y + 72 <= 1040);
    }

    fn peb(x: i32, y: i32) -> Rect {
        Rect {
            left: x,
            top: y,
            right: x + 72,
            bottom: y + 72,
        }
    }

    #[test]
    fn bubble_sits_right_of_pebble_bottom_aligned() {
        assert_eq!(
            bubble_origin(peb(500, 500), 400, 200, 0, WORK),
            (572, 372, false, false)
        );
    }

    #[test]
    fn bubble_flips_left_at_the_right_edge_and_down_at_the_top() {
        assert_eq!(
            bubble_origin(peb(1800, 20), 400, 200, 0, WORK),
            (1400, 20, true, true)
        );
    }

    #[test]
    fn bubble_is_clamped_into_the_work_area() {
        // Taller than the space above and below: pinned to the work area.
        let (x, y, _, _) = bubble_origin(peb(10, 1000), 400, 1200, 0, WORK);
        assert_eq!((x, y), (82, 0));
        // Wider than the screen on both sides of Pebble.
        let (x, _, _, _) = bubble_origin(peb(900, 500), 2000, 100, 0, WORK);
        assert_eq!(x, 0);
    }

    #[test]
    fn menu_window_centres_on_pebble_when_there_is_room() {
        let (win, anchor) = menu_window((900, 500), [160, 160, 160, 160], WORK);
        assert_eq!(
            (win.left, win.top, win.right, win.bottom),
            (740, 340, 1060, 660)
        );
        assert_eq!(anchor, (160, 160));
    }

    #[test]
    fn menu_window_slides_in_at_an_edge_and_reports_where_pebble_is() {
        let (win, anchor) = menu_window((20, 30), [160, 160, 160, 160], WORK);
        assert_eq!((win.left, win.top), (0, 0));
        assert_eq!(anchor, (20, 30));
        let (win, anchor) = menu_window((1910, 1070), [160, 160, 160, 160], WORK);
        assert_eq!((win.right, win.bottom), (WORK.right, WORK.bottom));
        assert_eq!(anchor, (1910 - win.left, 1070 - win.top));
    }

    #[test]
    fn menu_room_is_the_distance_to_each_edge() {
        assert_eq!(
            menu_room((100, 50), WORK),
            [100, WORK.right - 100, 50, WORK.bottom - 50]
        );
    }
}
