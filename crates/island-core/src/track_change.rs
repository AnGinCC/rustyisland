//! The song-change animation, measured frame by frame from the reference recording:
//! the old title and artist fade out while moving up (0.17 s, accelerating); the new ones rise from the same distance below
//! (0.14 s, decelerating) while fading in (0.33 s); the cover turns once about its vertical axis (0.4 s).

pub const OUT: f64 = 0.17;
pub const RISE: f64 = 0.14;
pub const FADE_IN: f64 = 0.33;
pub const FLIP: f64 = 0.40;
/// How far the text travels, as a share of the title's font size.
pub const SHIFT: f32 = 0.55;
/// A skip that the player never answers is given up after this long.
pub const GIVE_UP: f64 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackChange {
    left_at: f64,
    arrived_at: Option<f64>,
}

/// What the title and artist look like at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextFrame {
    /// Still showing the track that is leaving.
    pub old: bool,
    pub alpha: f32,
    /// In units of the travel distance: negative is above the resting place, positive below.
    pub offset: f32,
}

impl TrackChange {
    /// The player changed track by itself: the new one is already known.
    pub fn changed(now: f64) -> Self {
        Self { left_at: now, arrived_at: Some(now) }
    }

    /// Next/previous was pressed: the text starts leaving before the player has answered.
    pub fn skipping(now: f64) -> Self {
        Self { left_at: now, arrived_at: None }
    }

    /// The new track is known (or the skip is given up and the same one comes back).
    pub fn arrive(&mut self, now: f64) {
        self.arrived_at.get_or_insert(now);
    }

    pub fn waiting(&self) -> bool {
        self.arrived_at.is_none()
    }

    pub fn gave_up(&self, now: f64) -> bool {
        self.waiting() && now - self.left_at > GIVE_UP
    }

    pub fn text(&self, now: f64) -> TextFrame {
        match self.arrived_at.map(|a| a.max(self.left_at + OUT)) {
            Some(swap) if now >= swap => {
                let t = now - swap;
                let rise = (t / RISE).clamp(0.0, 1.0) as f32;
                TextFrame { old: false, alpha: (t / FADE_IN).clamp(0.0, 1.0) as f32, offset: (1.0 - rise) * (1.0 - rise) }
            }
            _ => {
                let t = ((now - self.left_at) / OUT).clamp(0.0, 1.0) as f32;
                TextFrame { old: true, alpha: 1.0 - t * t, offset: -(t * t) }
            }
        }
    }

    /// The cover's angle in radians, in `-π/2..=π/2` (it shows the same art on both sides, never mirrored);
    /// `None` while it lies flat.
    pub fn angle(&self, now: f64) -> Option<f32> {
        let t = ((now - self.arrived_at?) / FLIP) as f32;
        if !(0.0..1.0).contains(&t) {
            return None;
        }
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        let a = std::f32::consts::PI * e;
        Some(if a <= std::f32::consts::FRAC_PI_2 { a } else { a - std::f32::consts::PI })
    }

    pub fn done(&self, now: f64) -> bool {
        self.arrived_at.is_some_and(|a| now >= a.max(self.left_at + OUT) + FADE_IN && now >= a + FLIP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_text_leaves_upwards_then_the_new_one_rises_from_below() {
        let c = TrackChange::changed(10.0);
        let start = c.text(10.0);
        assert!(start.old && start.alpha == 1.0 && start.offset == 0.0);
        let leaving = c.text(10.12);
        assert!(leaving.old && leaving.alpha < 1.0 && leaving.offset < 0.0);
        let entering = c.text(10.0 + OUT + 0.01);
        assert!(!entering.old && entering.offset > 0.5 && entering.alpha < 0.1);
        let rest = c.text(10.0 + OUT + FADE_IN);
        assert!(!rest.old && rest.alpha == 1.0 && rest.offset == 0.0);
        assert!(!c.done(10.3) && c.done(10.0 + OUT + FADE_IN));
    }

    #[test]
    fn the_cover_turns_once_and_never_shows_its_back() {
        let c = TrackChange::changed(0.0);
        assert!(c.angle(0.05).is_some_and(|a| a > 0.0));
        assert!(c.angle(FLIP * 0.75).is_some_and(|a| a < 0.0));
        assert_eq!(c.angle(FLIP + 0.01), None);
    }

    #[test]
    fn a_skip_waits_for_the_player_with_the_text_gone_and_the_cover_still() {
        let mut c = TrackChange::skipping(0.0);
        assert_eq!(c.angle(0.3), None);
        assert!(c.text(0.5).old && c.text(0.5).alpha == 0.0 && c.waiting() && !c.done(5.0));
        assert!(c.gave_up(GIVE_UP + 0.1));
        c.arrive(0.6);
        assert!(!c.text(0.65).old && c.angle(0.65).is_some());
    }
}
