//! Critically damped spring: fastest approach with no overshoot. Exact solution per step, so it is
//! stable for any frame time.

/// Stiffness (1/s). 32 settles 300-1500 px flights in about 250-350 ms.
pub const OMEGA: f32 = 32.0;

/// Advances position `x` with velocity `v` (px/s) toward `target` by `dt` seconds.
pub fn step(x: f32, v: f32, target: f32, dt: f32) -> (f32, f32) {
    let x0 = x - target;
    let c = v + OMEGA * x0;
    let e = (-OMEGA * dt).exp();
    (target + (x0 + c * dt) * e, (v - OMEGA * c * dt) * e)
}

/// How the picture deforms: stretched along the flight while it is fast, squashed once on arrival.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Squish {
    /// 0..MAX_STRETCH, grows with speed.
    pub stretch: f32,
    /// Direction of travel, radians.
    pub angle: f32,
    /// Flattening on arrival: positive squashes, rings once and settles.
    pub squash: f32,
    pub squash_v: f32,
}

pub const MAX_STRETCH: f32 = 0.2;
/// Speed (px/s) at which the stretch is at its maximum.
const FULL_STRETCH_SPEED: f32 = 6000.0;
const SQUASH_ON_ARRIVAL: f32 = 0.12;
const SQUASH_K: f32 = 170.0;
const SQUASH_C: f32 = 15.0;

impl Squish {
    /// Follows the flight: stretch with speed, along the direction of travel.
    pub fn fly(&mut self, vx: f32, vy: f32) {
        let speed = vx.hypot(vy);
        self.stretch = MAX_STRETCH * (speed / FULL_STRETCH_SPEED).min(1.0);
        if speed > 20.0 {
            self.angle = vy.atan2(vx);
        }
    }

    /// The flight just ended: stop stretching and give one small squash.
    pub fn arrive(&mut self) {
        self.stretch = 0.0;
        self.squash = SQUASH_ON_ARRIVAL;
        self.squash_v = 0.0;
    }

    /// Advances the squash spring (underdamped: it rings once). Exact enough at any frame time
    /// because `dt` is clamped by the caller.
    pub fn step(&mut self, dt: f32) {
        let a = -SQUASH_K * self.squash - SQUASH_C * self.squash_v;
        self.squash_v += a * dt;
        self.squash += self.squash_v * dt;
        if self.squash.abs() < 0.003 && self.squash_v.abs() < 0.05 {
            self.squash = 0.0;
            self.squash_v = 0.0;
        }
    }

    pub fn at_rest(&self) -> bool {
        self.stretch < 0.002 && self.squash == 0.0 && self.squash_v == 0.0
    }

    /// (scale along `angle`, scale across it, angle) for `render::deform`. Shrunk a little while
    /// stretched so a long Pebble never touches the edge of its window.
    pub fn scales(&self) -> (f32, f32, f32) {
        if self.stretch >= 0.002 {
            let shrink = 1.0 - 0.5 * self.stretch;
            (
                (1.0 + self.stretch) * shrink,
                (1.0 - 0.7 * self.stretch) * shrink,
                self.angle,
            )
        } else {
            (1.0 + 0.6 * self.squash, 1.0 - self.squash, 0.0)
        }
    }
}

/// Close enough to snap: under half a pixel away and nearly still.
pub fn settled(x: f32, v: f32, target: f32) -> bool {
    (x - target).abs() < 0.5 && v.abs() < 30.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Simulated flight at 60 fps; returns (ms to settle, max position reached).
    fn fly(dist: f32) -> (f32, f32) {
        let (mut x, mut v, mut t, mut max) = (0.0, 0.0, 0.0, 0.0f32);
        while !settled(x, v, dist) {
            (x, v) = step(x, v, dist, 1.0 / 60.0);
            t += 1000.0 / 60.0;
            max = max.max(x);
            assert!(t < 2000.0, "never settled");
        }
        (t, max)
    }

    #[test]
    fn stretch_follows_speed_along_the_direction_of_travel() {
        let mut q = Squish::default();
        q.fly(0.0, 0.0);
        assert!(q.stretch < 0.002 && q.at_rest());
        q.fly(3000.0, 0.0);
        assert!(
            (q.stretch - 0.1).abs() < 0.001 && q.angle.abs() < 1e-6,
            "half speed, half stretch: {q:?}"
        );
        q.fly(0.0, 9000.0);
        assert_eq!(q.stretch, MAX_STRETCH, "capped");
        assert!((q.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        let (along, across, _) = q.scales();
        assert!(along > across, "longer along the flight than across it");
        assert!(
            along <= 1.1 && across >= 0.75,
            "stays inside its window: {along} {across}"
        );
        q.fly(0.0, 5.0);
        assert_eq!(
            q.angle,
            std::f32::consts::FRAC_PI_2,
            "a crawl keeps the last direction"
        );
    }

    #[test]
    fn arrival_squashes_rings_once_and_settles_at_any_frame_rate() {
        for fps in [30.0f32, 60.0, 144.0, 240.0] {
            let mut q = Squish::default();
            q.fly(3000.0, 0.0);
            q.arrive();
            assert!(q.squash > 0.1 && !q.at_rest());
            let (mut crossed, mut frames, mut prev) = (0, 0, q.squash);
            while !q.at_rest() {
                q.step(1.0 / fps);
                if prev.signum() != q.squash.signum() && q.squash != 0.0 {
                    crossed += 1;
                }
                prev = q.squash;
                frames += 1;
                assert!(frames as f32 / fps < 1.5, "never settled at {fps} fps");
            }
            assert!(crossed <= 1, "rang {crossed} times at {fps} fps");
            let ms = frames as f32 / fps * 1000.0;
            assert!(
                (150.0..=900.0).contains(&ms),
                "settle took {ms} ms at {fps} fps"
            );
        }
    }

    #[test]
    fn at_rest_deform_is_the_identity() {
        let q = Squish::default();
        let (a, b, ang) = q.scales();
        assert_eq!((a, b, ang), (1.0, 1.0, 0.0));
    }

    #[test]
    fn squash_flattens_and_widens() {
        let mut q = Squish::default();
        q.arrive();
        let (sx, sy, _) = q.scales();
        assert!(sx > 1.0 && sy < 1.0);
    }

    #[test]
    fn typical_flights_take_250_to_350_ms() {
        for d in [300.0, 800.0, 1500.0] {
            let (ms, _) = fly(d);
            assert!((250.0..=350.0).contains(&ms), "{d} px took {ms} ms");
        }
    }

    #[test]
    fn never_overshoots_from_rest() {
        for d in [5.0, 300.0, 2500.0] {
            assert!(fly(d).1 <= d + 0.01);
        }
    }

    #[test]
    fn frame_rate_does_not_change_the_path() {
        let (mut a, mut va) = (0.0, 0.0);
        for _ in 0..6 {
            (a, va) = step(a, va, 1000.0, 1.0 / 60.0);
        }
        let (b, vb) = step(0.0, 0.0, 1000.0, 0.1);
        assert!((a - b).abs() < 0.01 && (va - vb).abs() < 0.1);
    }

    #[test]
    fn first_frame_already_moves() {
        let (x, _) = step(0.0, 0.0, 1000.0, 1.0 / 60.0);
        assert!(x > 1.0, "moved {x} px in the first frame");
    }
}
