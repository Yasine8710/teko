//! The pointer's glide when Teko drives (Do it for me): one gentle arc with ease-in-out. The
//! overlay draws the same curve from the same numbers, so the line and the real pointer move
//! together without sending every frame across.

/// One glide in screen pixels: start, end, the arc's control point, and how long it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glide {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub ctrl: (i32, i32),
    pub ms: u32,
}

/// Shortest and longest glide (milliseconds): quick, but slow enough for the eye to follow.
pub const MIN_MS: u32 = 150;
pub const MAX_MS: u32 = 380;

/// Plans the glide from `from` to `to`: longer trips take longer, and the path bends a little to
/// one side (at most 60 px) so it reads as a hand moving, not a jump.
pub fn plan(from: (i32, i32), to: (i32, i32)) -> Glide {
    let (dx, dy) = (f64::from(to.0 - from.0), f64::from(to.1 - from.1));
    let d = dx.hypot(dy);
    if d < 2.0 {
        return Glide {
            from,
            to,
            ctrl: to,
            ms: 0,
        };
    }
    let ms = (120.0 + d * 0.3).clamp(f64::from(MIN_MS), f64::from(MAX_MS)) as u32;
    let bend = (d * 0.14).min(60.0);
    let (nx, ny) = (-dy / d, dx / d);
    let mid = (
        f64::from(from.0 + to.0) / 2.0,
        f64::from(from.1 + to.1) / 2.0,
    );
    Glide {
        from,
        to,
        ctrl: (
            (mid.0 + nx * bend).round() as i32,
            (mid.1 + ny * bend).round() as i32,
        ),
        ms,
    }
}

/// Ease-in-out (cubic): 0 at 0, 1 at 1, slow at both ends.
pub fn ease(k: f64) -> f64 {
    let k = k.clamp(0.0, 1.0);
    if k < 0.5 {
        4.0 * k * k * k
    } else {
        1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
    }
}

impl Glide {
    /// Where the pointer is `t` milliseconds into the glide (the end once it is over).
    pub fn at(&self, t: u32) -> (i32, i32) {
        if t >= self.ms {
            return self.to;
        }
        let k = ease(f64::from(t) / f64::from(self.ms));
        let u = 1.0 - k;
        let p = |a: i32, c: i32, b: i32| {
            (u * u * f64::from(a) + 2.0 * u * k * f64::from(c) + k * k * f64::from(b)).round()
                as i32
        };
        (
            p(self.from.0, self.ctrl.0, self.to.0),
            p(self.from.1, self.ctrl.1, self.to.1),
        )
    }
}

/// How far (pixels, on either axis) the pointer must be from where Teko put it before Teko lets
/// go. A resting mouse drifts a few pixels over a long tour stop; a hand moves it much further.
pub const TAKE_BACK: i32 = 16;

/// The person moved the mouse: the pointer is no longer where Teko last put it.
pub fn taken_back(put: (i32, i32), now: (i32, i32)) -> bool {
    (put.0 - now.0).abs() > TAKE_BACK || (put.1 - now.1).abs() > TAKE_BACK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_glide_starts_and_ends_exactly_where_asked() {
        let g = plan((100, 600), (740, 220));
        assert_eq!(g.at(0), (100, 600));
        assert_eq!(g.at(g.ms), (740, 220));
        assert_eq!(g.at(g.ms + 500), (740, 220));
    }

    #[test]
    fn longer_trips_take_longer_within_bounds() {
        let short = plan((0, 0), (30, 0)).ms;
        let mid = plan((0, 0), (500, 0)).ms;
        let far = plan((0, 0), (3000, 2000)).ms;
        assert_eq!(short, MIN_MS);
        assert!(short < mid && mid <= far, "{short} {mid} {far}");
        assert_eq!(far, MAX_MS);
        assert_eq!(plan((5, 5), (6, 5)).ms, 0, "already there: no glide");
    }

    #[test]
    fn the_path_bends_a_little_to_one_side() {
        let g = plan((0, 0), (1000, 0));
        assert_eq!(g.ctrl, (500, 60), "60 px off the straight line at most");
        let (_, y) = g.at(g.ms / 2);
        assert!(y > 0 && y <= 60, "{y}");
    }

    #[test]
    fn ease_is_monotonic_and_bounded() {
        let mut last = -1.0;
        for i in 0..=100 {
            let v = ease(f64::from(i) / 100.0);
            assert!(v >= last, "step {i}");
            last = v;
        }
        assert_eq!((ease(0.0), ease(1.0), ease(2.0)), (0.0, 1.0, 1.0));
    }

    #[test]
    fn a_small_wobble_is_not_the_person_taking_over() {
        assert!(!taken_back((500, 300), (502, 297)));
        // A mouse left on the desk drifts a few pixels during a 5 s tour stop: not a take-over.
        assert!(!taken_back((500, 300), (508, 294)));
        assert!(!taken_back((500, 300), (490, 310)));
        // A hand on the mouse moves it much further at once.
        assert!(taken_back((500, 300), (530, 300)));
        assert!(taken_back((500, 300), (500, 270)));
    }
}
