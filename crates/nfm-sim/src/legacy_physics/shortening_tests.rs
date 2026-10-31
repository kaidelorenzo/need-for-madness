//! Local compression episodes, including crossing the minimum before one Java update.
use super::{Geometry, Orientation, free_alignment};

#[test]
fn short_tick_compression_is_not_erased_by_a_stretched_authored_endpoint() {
    let geometry = Geometry {
        keyx: [-65, 65, -65, 65],
        keyz: [100, 100, -100, -100],
        grat: 0,
    };
    let pose = Orientation {
        heading: 0.0,
        pitch: 0.0,
        roll: 30.0,
    };
    let velocity = [200.0, -200.0, 200.0, -200.0];
    // dy starts at 65 cm. At h=1/8 it is 15 cm (compression), but
    // extrapolating to h=1 gives -335 cm (stretch after crossing the minimum).
    let span = 130.0_f64;
    let dy = 65.0;
    let relative = -400.0;
    assert!(span * span + 2.0 * dy * relative + relative * relative > span * span);
    for elapsed in [0.125_f32, 0.0625, 0.03125] {
        let h = f64::from(elapsed);
        let squared_shortening =
            -(2.0 * dy * relative * h + relative * relative * h * h) / (span * span);
        assert!(squared_shortening > 0.0);
        let expected = -h
            * (squared_shortening / h)
                .clamp(0.0, 1.0)
                .sqrt()
                .asin()
                .to_degrees();
        let actual = free_alignment(geometry, velocity, pose, elapsed).1;
        assert!(
            (f64::from(actual) - expected).abs() < 0.0001,
            "h={h}: actual short-tick compression must rotate the car, got {actual} vs {expected}"
        );
        assert!(
            actual.abs() > elapsed,
            "must not fall back to the weak response"
        );
    }
}

#[test]
fn the_free_clock_has_its_derived_small_step_limit_and_native_endpoint() {
    let geometry = Geometry {
        keyx: [-100, 100, -100, 100],
        keyz: [100, 100, -100, -100],
        grat: 0,
    };
    let pose = Orientation {
        heading: 0.0,
        pitch: 0.0,
        roll: 30.0,
    };
    // |edge(h)|²/L² = 1 - 0.1*h + 0.01*h².
    let velocity = [20.0, 0.0, 20.0, 0.0];
    for h in [1.0_f32, 0.5, 0.125, 0.01, 0.0001] {
        let expected_rate = (0.1 - 0.01 * f64::from(h)).sqrt().asin().to_degrees();
        let actual = -f64::from(free_alignment(geometry, velocity, pose, h).1) / f64::from(h);
        assert!((actual - expected_rate).abs() < 0.0001);
    }
    let native = -f64::from(free_alignment(geometry, velocity, pose, 1.0).1);
    assert!((native - 0.09_f64.sqrt().asin().to_degrees()).abs() < 0.0001);
}
