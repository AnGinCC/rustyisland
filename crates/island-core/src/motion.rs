//! A damped spring in closed form: where it is at time `t` is a formula, not a sum of frames, so it looks the same at
//! any frame rate, and a motion sent to a new target half way keeps its position and speed (no jump, no restart).

const REST_DISTANCE: f64 = 5e-4;
const REST_SPEED: f64 = 5e-3;

/// Natural frequency in radians a second (higher is quicker) and damping ratio (1 settles without overshoot, below 1
/// swings past the target and back).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f64,
    pub zeta: f64,
}

impl Spring {
    pub const fn new(omega: f64, zeta: f64) -> Self {
        Self { omega, zeta }
    }

    /// The opening: quick, with a small, soft overshoot like the iPhone's island.
    pub const OPEN: Spring = Spring::new(26.0, 0.72);
    /// The closing: a little quicker and without bounce.
    pub const CLOSE: Spring = Spring::new(30.0, 0.95);
    /// For small things (a fade, a hover lift).
    pub const SNAP: Spring = Spring::new(40.0, 1.0);

    /// Position and speed `t` seconds after leaving `x0` at speed `v0` for `target`.
    pub fn eval(self, x0: f64, v0: f64, target: f64, t: f64) -> (f64, f64) {
        let t = t.max(0.0);
        let a = x0 - target;
        let (w, z) = (self.omega.max(1e-6), self.zeta.max(1e-6));
        if (z - 1.0).abs() < 1e-9 {
            let b = v0 + w * a;
            let e = (-w * t).exp();
            return (target + (a + b * t) * e, (b - w * (a + b * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let k = z * w;
            let b = (v0 + k * a) / wd;
            let e = (-k * t).exp();
            let (s, c) = (wd * t).sin_cos();
            return (target + e * (a * c + b * s), e * ((b * wd - k * a) * c - (a * wd + k * b) * s));
        }
        let root = (z * z - 1.0).sqrt();
        let (r1, r2) = (-w * (z - root), -w * (z + root));
        let c2 = (v0 - r1 * a) / (r2 - r1);
        let c1 = a - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }
}

/// One animated number. Times are seconds on one clock the caller keeps.
#[derive(Clone, Copy, Debug)]
pub struct Anim {
    from: f64,
    v0: f64,
    target: f64,
    t0: f64,
    spring: Spring,
}

impl Anim {
    pub fn new(value: f64, spring: Spring) -> Self {
        Self { from: value, v0: 0.0, target: value, t0: 0.0, spring }
    }

    pub fn at(&self, now: f64) -> (f64, f64) {
        if self.done(now) && now >= self.t0 {
            // exact at rest, not 0.9998
            let (x, v) = self.spring.eval(self.from, self.v0, self.target, now - self.t0);
            if (x - self.target).abs() < REST_DISTANCE && v.abs() < REST_SPEED {
                return (self.target, 0.0);
            }
            return (x, v);
        }
        self.spring.eval(self.from, self.v0, self.target, now - self.t0)
    }

    pub fn value(&self, now: f64) -> f64 {
        self.at(now).0
    }

    pub fn target(&self) -> f64 {
        self.target
    }

    pub fn done(&self, now: f64) -> bool {
        let (x, v) = self.spring.eval(self.from, self.v0, self.target, now - self.t0);
        (x - self.target).abs() < REST_DISTANCE && v.abs() < REST_SPEED
    }

    /// Sends it to a new target (with a new spring), carrying over where it is and how fast it moves.
    pub fn retarget(&mut self, now: f64, target: f64, spring: Spring) {
        if (target - self.target).abs() < f64::EPSILON && self.spring == spring {
            return;
        }
        let (x, v) = self.at(now);
        *self = Anim { from: x, v0: v, target, t0: now, spring };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_spring_reaches_target_without_overshoot() {
        let s = Spring::new(30.0, 1.0);
        let mut last = 0.0;
        for i in 0..200 {
            let (x, _) = s.eval(0.0, 0.0, 1.0, i as f64 * 0.01);
            assert!(x <= 1.0 + 1e-9, "overshoot at step {i}: {x}");
            assert!(x >= last - 1e-9);
            last = x;
        }
        assert!((last - 1.0).abs() < 1e-3);
    }

    #[test]
    fn underdamped_spring_overshoots_then_settles() {
        let s = Spring::OPEN;
        let peak = (0..300).map(|i| s.eval(0.0, 0.0, 1.0, i as f64 * 0.005).0).fold(0.0, f64::max);
        assert!(peak > 1.0 && peak < 1.2, "peak {peak}");
        assert!((s.eval(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn overdamped_spring_never_passes_target() {
        let s = Spring::new(20.0, 1.6);
        for i in 0..300 {
            assert!(s.eval(0.0, 0.0, 1.0, i as f64 * 0.01).0 <= 1.0 + 1e-9);
        }
    }

    #[test]
    fn retarget_keeps_position_and_speed() {
        let mut a = Anim::new(0.0, Spring::OPEN);
        a.retarget(0.0, 1.0, Spring::OPEN);
        let (x, v) = a.at(0.08);
        a.retarget(0.08, 0.0, Spring::CLOSE);
        let (x2, v2) = a.at(0.08);
        assert!((x - x2).abs() < 1e-9 && (v - v2).abs() < 1e-9);
    }

    #[test]
    fn rests_exactly_on_the_target() {
        let mut a = Anim::new(0.0, Spring::CLOSE);
        a.retarget(0.0, 1.0, Spring::CLOSE);
        assert!(!a.done(0.05));
        assert_eq!(a.value(5.0), 1.0);
        assert!(a.done(5.0));
    }

    #[test]
    fn same_target_does_not_restart() {
        let mut a = Anim::new(0.0, Spring::OPEN);
        a.retarget(0.0, 1.0, Spring::OPEN);
        let before = a.value(0.1);
        a.retarget(0.1, 1.0, Spring::OPEN);
        assert_eq!(before, a.value(0.1));
    }
}
