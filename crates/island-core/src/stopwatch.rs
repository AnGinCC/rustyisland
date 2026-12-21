//! Pure stopwatch with laps (no OS or GPUI dependencies). Times are seconds on the caller's clock.

#[derive(Clone, Debug, Default)]
pub struct Stopwatch {
    /// Elapsed time banked by earlier runs.
    banked: f64,
    /// When the current run started (None when stopped).
    since: Option<f64>,
    /// Elapsed time at each lap press, oldest first.
    laps: Vec<f64>,
}

impl Stopwatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    /// Nothing to show or reset: never started, or reset.
    pub fn is_zero(&self) -> bool {
        self.since.is_none() && self.banked == 0.0 && self.laps.is_empty()
    }

    pub fn start(&mut self, now: f64) {
        if self.since.is_none() {
            self.since = Some(now);
        }
    }

    pub fn pause(&mut self, now: f64) {
        if let Some(t) = self.since.take() {
            self.banked += (now - t).max(0.0);
        }
    }

    pub fn toggle(&mut self, now: f64) {
        if self.running() {
            self.pause(now);
        } else {
            self.start(now);
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn elapsed(&self, now: f64) -> f64 {
        self.banked + self.since.map_or(0.0, |t| (now - t).max(0.0))
    }

    /// Records a lap while running (a stopped watch has nothing to lap).
    pub fn lap(&mut self, now: f64) {
        if self.running() {
            let e = self.elapsed(now);
            self.laps.push(e);
        }
    }

    /// Laps newest first as `(number, split, total)`: the split is the time since the previous lap.
    pub fn laps(&self) -> Vec<(usize, f64, f64)> {
        let mut prev = 0.0;
        let mut out: Vec<(usize, f64, f64)> = self
            .laps
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                let split = t - prev;
                prev = t;
                (i + 1, split, t)
            })
            .collect();
        out.reverse();
        out
    }
}

/// `mm:ss.cc` (or `h:mm:ss.cc` from one hour on).
pub fn format_elapsed(secs: f64) -> String {
    let cs = if secs.is_finite() && secs > 0.0 { (secs * 100.0).floor() as u64 } else { 0 };
    let (h, m, s, c) = (cs / 360_000, (cs / 6000) % 60, (cs / 100) % 60, cs % 100);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{c:02}")
    } else {
        format!("{m:02}:{s:02}.{c:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_while_running() {
        let mut w = Stopwatch::new();
        assert!(w.is_zero());
        w.start(10.0);
        assert!((w.elapsed(12.5) - 2.5).abs() < 1e-9);
        w.pause(13.0);
        assert!((w.elapsed(99.0) - 3.0).abs() < 1e-9);
        w.start(100.0);
        assert!((w.elapsed(101.0) - 4.0).abs() < 1e-9);
        w.reset();
        assert!(w.is_zero() && w.elapsed(200.0) == 0.0);
    }

    #[test]
    fn laps_are_splits_newest_first_and_need_a_running_watch() {
        let mut w = Stopwatch::new();
        w.lap(1.0);
        assert!(w.laps().is_empty());
        w.start(0.0);
        w.lap(5.0);
        w.lap(12.0);
        let l = w.laps();
        assert_eq!(l[0].0, 2);
        assert!((l[0].1 - 7.0).abs() < 1e-9 && (l[0].2 - 12.0).abs() < 1e-9);
        assert_eq!(l[1].0, 1);
        assert!((l[1].1 - 5.0).abs() < 1e-9);
    }

    #[test]
    fn formats_centiseconds_and_hours() {
        assert_eq!(format_elapsed(0.0), "00:00.00");
        assert_eq!(format_elapsed(75.456), "01:15.45");
        assert_eq!(format_elapsed(3723.5), "1:02:03.50");
        assert_eq!(format_elapsed(-3.0), "00:00.00");
    }
}
