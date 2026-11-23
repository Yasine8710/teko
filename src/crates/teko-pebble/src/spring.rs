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
