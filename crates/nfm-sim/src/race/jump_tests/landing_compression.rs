//! Reproduce the post-impact compression hidden by authored-endpoint extrapolation.
use super::*;
use crate::legacy_physics::contact_trace;

#[test]
fn staggered_landings_rotate_during_real_compression_and_replay() {
    for hz in [120, 60, 240] {
        for bank in [60.0_f32, 30.0, -30.0, -60.0] {
            for (height, descent) in [(1800.0, 220.0), (800.0, 220.0), (1800.0, 80.0)] {
                let definition = RaceDefinition::new(
                    Track {
                        trackers: Vec::new(),
                        ..Track::default()
                    },
                    vec![CarDefinition::tornado()],
                    0,
                )
                .unwrap()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(true)
                .with_contact_history(false);
                let mut sim = Simulation::from_definition(&definition);
                let mut initial = sim.snapshot();
                initial.cars[0].body.y = -height;
                initial.cars[0].body.xy = bank;
                initial.cars[0].physics.pxy = bank;
                initial.cars[0].physics.scy.fill(descent);
                sim.restore(&initial);
                let h = f64::from(LEGACY_UPDATES_PER_SECOND / hz as f32);
                let mut impacted = false;
                let mut witnessed = false;
                for _ in 0..hz * 2 {
                    let before = sim.snapshot();
                    let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                    let after = sim.snapshot();
                    impacted |= after.cars[0].physics.wtouch;
                    let car = &before.cars[0];
                    if !impacted || car.physics.wtouch || after.cars[0].physics.wtouch {
                        continue;
                    }
                    let free = phases.iter().find(|p| p.stage == "free").unwrap();
                    let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
                    if free.points != projected.points {
                        continue;
                    }
                    let span = f64::from(
                        car.body.geometry.keyx[0].abs() + car.body.geometry.keyx[1].abs(),
                    );
                    let dy = span * f64::from(car.physics.pxy).to_radians().sin();
                    let u = f64::from(car.physics.scy[1]) - f64::from(car.physics.scy[0]);
                    let native_q = -(2.0 * dy * u + u * u) / (span * span);
                    let observed_q = -(2.0 * dy * u * h + u * u * h * h) / (span * span);
                    if native_q >= 0.0 || observed_q <= 0.0 {
                        continue;
                    }
                    let strong = (observed_q / h).clamp(0.0, 1.0).sqrt().asin().to_degrees();
                    let weak = u.abs().atan2(span).to_degrees().min(1.0);
                    assert!(strong > weak);
                    let expected = u.signum() * strong * h;
                    let actual = f64::from(after.cars[0].physics.pxy - car.physics.pxy);
                    assert!(
                        (actual - expected).abs() < 0.001,
                        "{hz} Hz bank={bank}: missed actual post-impact compression, turn={actual} expected={expected}"
                    );
                    // Contact-free passive velocity changes only by gravity.
                    for (old, new) in car.physics.scy.into_iter().zip(after.cars[0].physics.scy) {
                        assert!((f64::from(new) - f64::from(old) - 7.0 * h).abs() < 0.0001);
                    }
                    sim.restore(&before);
                    sim.step([Input::NEUTRAL]);
                    assert_eq!(sim.snapshot(), after);
                    witnessed = true;
                    break;
                }
                assert!(
                    witnessed,
                    "{hz} Hz bank={bank} height={height} descent={descent}: fixture did not reach the missed-compression episode"
                );
            }
        }
    }
}
