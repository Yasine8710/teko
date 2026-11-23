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
}
