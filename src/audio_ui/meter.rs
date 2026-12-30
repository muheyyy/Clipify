use std::time::Instant;

/// Visual ballistics only. Peak callbacks and UI frames run at different rates.
#[derive(Clone, Copy, Default)]
pub(crate) struct Meter {
    last: Option<Instant>,
    held: f32,
    hold: f32,
    shown: f32,
}

impl Meter {
    pub(crate) fn update(&mut self, now: Instant, input: f32, enabled: bool) -> f32 {
        if !enabled {
            *self = Self::default();
            return 0.;
        }
        let elapsed = self
            .last
            .map_or(0.016, |t| now.saturating_duration_since(t).as_secs_f32());
        if elapsed > 0.5 {
            *self = Self::default();
        }
        self.last = Some(now);
        self.step(input.clamp(0., 1.), elapsed.min(0.1))
    }

    fn step(&mut self, input: f32, dt: f32) -> f32 {
        // Keep short hits visible over redraws with no new audio, then
        // fall at 120 dB/s on the 60 dB scale, independent of frame rate.
        let release = (dt - self.hold).max(0.);
        self.hold = (self.hold - dt).max(0.);
        self.held = (self.held - 2. * release).max(0.);
        if input >= self.held && input > 0. {
            self.held = input;
            self.hold = 0.09;
        }
        let tau = if self.held > self.shown { 0.033 } else { 0.055 };
        self.shown += (self.held - self.shown) * (1. - (-dt / tau).exp());
        if self.shown < 0.003 && self.held == 0. {
            self.shown = 0.;
        }
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_hits_bridge_empty_frames_and_clear_on_pause() {
        let mut m = Meter::default();
        let rise = m.step(1., 0.016);
        assert!(rise > 0. && rise < 0.6);
        for _ in 0..5 {
            assert!(m.step(0., 0.016) >= rise);
        }
        assert!(m.shown > 0.9);
        assert_eq!(m.update(Instant::now(), 1., false), 0.);
        assert_eq!(m.step(0., 0.016), 0.);
    }
    #[test]
    fn decay_is_consistent_across_refresh_rates() {
        for fps in [30, 60, 120, 240] {
            let dt = 1. / fps as f32;
            let mut m = Meter::default();
            for _ in 0..fps {
                m.step(1., dt);
            }
            for _ in 0..fps / 3 {
                m.step(0., dt);
            }
            assert!((0.55..0.65).contains(&m.shown));
            for _ in 0..fps {
                m.step(0., dt);
            }
            assert_eq!(m.shown, 0.);
        }
    }
}
