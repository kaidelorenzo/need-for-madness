//! Medium.follow's look-back recurrence, interpolated between authored updates.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L618>
#[derive(Default)]
pub(super) struct Motion {
    from: f64,
    to: f64,
    phase: f64,
    direction: i8,
}
impl Motion {
    fn degrees(&self) -> f64 {
        self.from + (self.to - self.from) * self.phase
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "Presentation angles are bounded to ±PI before conversion to Bevy f32 transforms"
    )]
    pub fn radians(&self) -> f32 {
        self.degrees().to_radians() as f32
    }
    fn begin(&mut self, degrees: f64, direction: i8) {
        self.from = degrees;
        let speed = (2.0 + (degrees.abs() / 4.0).floor()).min(20.0);
        self.to = if direction == 0 {
            degrees.signum() * (degrees.abs() - speed).max(0.0)
        } else {
            (degrees + f64::from(direction) * speed).clamp(-180.0, 180.0)
        };
        self.phase = 0.0;
        self.direction = direction;
    }
    pub fn advance(&mut self, input: f32, seconds: f32) -> f32 {
        let direction = if input > 0.0 {
            1
        } else if input < 0.0 {
            -1
        } else {
            0
        };
        if direction != self.direction {
            self.begin(self.degrees(), direction);
        }
        let mut remaining =
            f64::from(seconds) * f64::from(nfm_sim::race::LEGACY_UPDATES_PER_SECOND);
        while remaining > 0.0 {
            if self.phase >= 1.0 {
                self.begin(self.to, direction);
            }
            let elapsed = remaining.min(1.0 - self.phase);
            self.phase += elapsed;
            remaining -= elapsed;
        }
        self.radians()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn look_uses_javas_slow_start_capped_turn_and_fast_release() {
        let mut look = Motion::default();
        let dt = 1.0 / nfm_sim::race::LEGACY_UPDATES_PER_SECOND;
        for expected in [
            2, 4, 7, 10, 14, 19, 25, 33, 43, 55, 70, 89, 109, 129, 149, 169, 180,
        ] {
            look.advance(1.0, dt);
            assert!((look.degrees() - f64::from(expected)).abs() < 0.001);
        }
        look.advance(0.0, dt);
        assert!((look.degrees() - 160.0).abs() < 0.001);
    }
    #[test]
    fn reversing_or_releasing_between_updates_never_jumps_the_angle() {
        let mut look = Motion::default();
        look.advance(1.0, 0.37);
        let before = look.radians();
        assert_eq!(look.advance(-1.0, 0.0), before);
        assert!(look.advance(-1.0, 0.01) < before);
        let before = look.radians();
        assert_eq!(look.advance(0.0, 0.0), before);
    }
    #[test]
    fn display_refresh_rate_does_not_change_look_timing() {
        for hz in [30_u16, 60, 120, 240] {
            let mut look = Motion::default();
            for _ in 0..hz / 2 {
                look.advance(1.0, 1.0 / f32::from(hz));
            }
            let mut reference = Motion::default();
            reference.advance(1.0, 0.5);
            assert!((look.radians() - reference.radians()).abs() < 0.0001);
            for _ in 0..hz {
                look.advance(0.0, 1.0 / f32::from(hz));
            }
            assert_eq!(look.radians(), 0.0);
        }
    }
}
