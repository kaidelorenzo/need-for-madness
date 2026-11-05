//! Separate explicit duration dependence from pose feedback in the free clock.
//! Scalar controls are diagnostics, never selectable runtime physics.
use super::*;

struct PitchClock {
    span: f64,
    relative: f64,
    initial: f64,
}
impl PitchClock {
    fn from_saved(saved: &Snapshot) -> Self {
        let car = &saved.cars[0];
        let g = car.body.geometry;
        assert_eq!(g.keyx[0], g.keyx[2]);
        assert_eq!(g.keyx[1], g.keyx[3]);
        assert_eq!(g.keyz[0], g.keyz[1]);
        assert_eq!(g.keyz[2], g.keyz[3]);
        assert_eq!(car.physics.scy[0], car.physics.scy[1]);
        assert_eq!(car.physics.scy[2], car.physics.scy[3]);
        Self {
            span: f64::from(g.keyz[0].abs() + g.keyz[2].abs()),
            relative: f64::from(car.physics.scy[2]) - f64::from(car.physics.scy[0]),
            initial: f64::from(car.physics.pzy),
        }
    }
    fn coefficients(&self, pitch: f64) -> (f64, f64) {
        let separation = self.span * libm::sin(pitch.to_radians());
        (
            -2.0 * separation * self.relative / (self.span * self.span),
            self.relative * self.relative / (self.span * self.span),
        )
    }
    fn scalar(&self, pitch: f64, clock_h: f64) -> f64 {
        let (linear, quadratic) = self.coefficients(pitch);
        linear - quadratic * clock_h
    }
    fn rate(&self, pitch: f64, clock_h: f64) -> f64 {
        self.scalar(pitch, clock_h)
            .clamp(0.0, 1.0)
            .sqrt()
            .asin()
            .to_degrees()
            .max(1.0)
            * self.relative.signum()
    }
    fn evolve(&self, n: u32, clock_h: f64, frozen_pose: bool) -> f64 {
        let mut pitch = self.initial;
        for _ in 0..n {
            pitch +=
                self.rate(if frozen_pose { self.initial } else { pitch }, clock_h) / f64::from(n);
        }
        pitch - self.initial
    }
}

#[test]
fn post_impact_clock_saturates_before_any_pose_feedback_or_pair_arbitration() {
    let saved = isolated_post_impact_seed();
    let clock = PitchClock::from_saved(&saved);
    let (a, b) = clock.coefficients(clock.initial);
    assert!(a > 1.0 && a - b > 0.0 && a - b < 1.0);
    let threshold = (a - 1.0) / b;
    assert!(threshold > 0.5 && threshold < 1.0);
    // The exact domain crossing is determined by A-B*h=1, not a fitted cap.
    assert!((clock.scalar(clock.initial, threshold) - 1.0).abs() < 1e-12);
    assert!((clock.rate(clock.initial, 0.5).abs() - 90.0).abs() < 1e-12);
    assert!(clock.rate(clock.initial, 1.0).abs() < 90.0);
    // Freezing the pose removes reconstruction and motion feedback entirely.
    assert!((clock.evolve(6, 1.0, true) - clock.evolve(1, 1.0, true)).abs() < 1e-10);
    assert!(clock.evolve(6, 1.0 / 6.0, true).abs() > clock.evolve(1, 1.0, true).abs());
}

#[test]
fn scalar_clock_accounts_for_the_production_subdivision_response() {
    let saved = isolated_post_impact_seed();
    let clock = PitchClock::from_saved(&saved);
    for n in [1, 2, 6, 12, 24, 120] {
        let predicted = clock.evolve(n, 1.0 / f64::from(n), false);
        let actual = replay_isolated_turn(&saved, n);
        // Independent f64 scalar model vs f32 trigonometry/channel arithmetic.
        // This is a numerical identity check, not a desired bounce target.
        assert!(
            (predicted - f64::from(actual.pitch)).abs() < 0.002,
            "n={n}: {predicted} vs {}",
            actual.pitch
        );
        assert!(actual.roll.abs() < 1e-5);
    }
}

#[test]
#[ignore = "factor duration-dependent quadratic term, saturation and pose feedback without changing runtime"]
fn report_free_compression_clock_factors() {
    let saved = isolated_post_impact_seed();
    let clock = PitchClock::from_saved(&saved);
    let (a, b) = clock.coefficients(clock.initial);
    println!(
        "PITCH_CLOCK theta={} L={} u={} A={} B={} saturation_h={} native_zero_angle={} limit_saturation_angle={}",
        clock.initial,
        clock.span,
        clock.relative,
        a,
        b,
        (a - 1.0) / b,
        (clock.relative.abs() / (2.0 * clock.span))
            .asin()
            .to_degrees(),
        (clock.span / (2.0 * clock.relative.abs()))
            .asin()
            .to_degrees()
    );
    let mut csv = String::from(
        "subdivisions,initial_q,initial_rate,current_frozen_pose,authored_clock_frozen_pose,current_evolving_pose,authored_clock_evolving_pose,limit_clock_evolving_pose\n",
    );
    for n in [1, 2, 6, 12, 24, 120, 1000, 10000] {
        let h = 1.0 / f64::from(n);
        writeln!(
            csv,
            "{n},{},{},{},{},{},{},{}",
            clock.scalar(clock.initial, h),
            clock.rate(clock.initial, h),
            clock.evolve(n, h, true),
            clock.evolve(n, 1.0, true),
            clock.evolve(n, h, false),
            clock.evolve(n, 1.0, false),
            clock.evolve(n, 0.0, false)
        )
        .unwrap();
    }
    fs::write(
        std::env::temp_dir().join("nfm-compression-clock-factors.csv"),
        csv,
    )
    .unwrap();
}
