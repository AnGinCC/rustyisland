//! A title too long for its box scrolls the way Spotify's does: a hover starts one round trip, it carries on without the pointer,
//! goes to the end, rests, and comes back at the same speed; a pointer that comes back while it moves holds it still.
//! (The same machine also loops by itself, for the mini bar and notifications where there is no hover to wait for.)

/// How long it rests at the start (loop mode only) and at the far end, in seconds.
pub const HOLD_START: f32 = 1.2;
pub const HOLD_END: f32 = 1.0;
/// Scrolling speed in px per second at 100 % size, the same in both directions.
pub const SPEED: f32 = 34.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Marquee {
    running: bool,
    t: f32,
    hovered: bool,
    /// The pointer has left since the round trip began: only then does it pause the text when it returns.
    left_since_start: bool,
}

impl Marquee {
    /// The pointer entered (`true`) or left (`false`) the title. `can_scroll`: the text is wider than its box.
    pub fn hover(&mut self, inside: bool, can_scroll: bool) {
        self.hovered = inside;
        if inside {
            if !self.running && can_scroll {
                self.running = true;
                self.t = 0.0;
                self.left_since_start = false;
            }
        } else if self.running {
            self.left_since_start = true;
        }
    }

    pub fn moving(&self) -> bool {
        self.running
    }

    fn paused(&self, auto: bool) -> bool {
        !auto && self.hovered && self.left_since_start
    }

    /// Moves time on by `dt` seconds and returns how far the text is shifted left (0 ..= `dist`). `dist` is how far the text must
    /// travel (its width minus its box), `speed` in the same unit per second.
    pub fn advance(&mut self, dt: f32, dist: f32, speed: f32, auto: bool) -> f32 {
        if dist <= 0.5 || speed <= 0.0 {
            *self = Marquee { hovered: self.hovered, ..Marquee::default() };
            return 0.0;
        }
        if !self.running {
            if !auto {
                return 0.0;
            }
            self.running = true;
            self.t = -HOLD_START;
        }
        if !self.paused(auto) {
            self.t += dt.clamp(0.0, 0.1);
        }
        match offset(self.t, dist, speed) {
            Some(o) => o,
            None => {
                self.running = false;
                self.t = 0.0;
                self.left_since_start = false;
                0.0
            }
        }
    }
}

/// Where the text is `t` seconds into a round trip; `None` once it is back.
pub fn offset(t: f32, dist: f32, speed: f32) -> Option<f32> {
    let go = dist / speed;
    if t <= 0.0 {
        Some(0.0)
    } else if t < go {
        Some(t * speed)
    } else if t < go + HOLD_END {
        Some(dist)
    } else if t < 2.0 * go + HOLD_END {
        Some(dist - (t - go - HOLD_END) * speed)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut Marquee, secs: f32, dist: f32, auto: bool) -> f32 {
        let mut o = 0.0;
        for _ in 0..(secs * 100.0) as i32 {
            o = m.advance(0.01, dist, 34.0, auto);
        }
        o
    }

    #[test]
    fn it_does_nothing_until_hovered() {
        let mut m = Marquee::default();
        assert_eq!(run(&mut m, 5.0, 100.0, false), 0.0);
        assert!(!m.moving());
    }

    #[test]
    fn a_hover_starts_one_round_trip_that_goes_on_without_the_pointer() {
        let mut m = Marquee::default();
        m.hover(true, true);
        m.hover(false, true);
        let mid = run(&mut m, 1.0, 100.0, false);
        assert!((mid - 34.0).abs() < 1.0, "{mid}");
        let end = run(&mut m, 2.2, 100.0, false);
        assert!((end - 100.0).abs() < 0.5, "rests at the end: {end}");
        // and back to the start, then it is idle again
        let back = run(&mut m, 5.0, 100.0, false);
        assert_eq!(back, 0.0);
        assert!(!m.moving());
    }

    #[test]
    fn the_way_back_is_as_fast_as_the_way_there() {
        let (dist, speed) = (100.0, 34.0);
        let go = dist / speed;
        let there = offset(1.0, dist, speed).unwrap();
        let back = dist - offset(go + HOLD_END + 1.0, dist, speed).unwrap();
        assert!((there - back).abs() < 1e-3);
    }

    #[test]
    fn the_hover_that_started_it_does_not_pause_it_but_a_returning_pointer_does() {
        let mut m = Marquee::default();
        m.hover(true, true);
        let a = run(&mut m, 1.0, 100.0, false);
        assert!(a > 30.0, "still scrolling under the pointer that started it");
        m.hover(false, true);
        let b = run(&mut m, 0.5, 100.0, false);
        assert!(b > a);
        m.hover(true, true);
        let c = run(&mut m, 2.0, 100.0, false);
        assert_eq!(c, b, "held still while the pointer is on it");
        m.hover(false, true);
        assert!(run(&mut m, 0.5, 100.0, false) > c, "and goes on when it leaves");
    }

    #[test]
    fn text_that_fits_never_starts() {
        let mut m = Marquee::default();
        m.hover(true, false);
        assert_eq!(run(&mut m, 3.0, 0.0, false), 0.0);
        assert!(!m.moving());
    }

    #[test]
    fn loop_mode_rests_then_scrolls_forever() {
        let mut m = Marquee::default();
        assert_eq!(run(&mut m, 1.0, 100.0, true), 0.0, "rests at the start first");
        assert!(run(&mut m, 1.0, 100.0, true) > 0.0);
        for _ in 0..4 {
            run(&mut m, 8.0, 100.0, true);
            assert!(m.moving(), "never stops");
        }
    }
}
