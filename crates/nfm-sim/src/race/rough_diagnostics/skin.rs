//! Controlled kick strengths on ordinary and rough ground, without later bursts.
use super::*;

#[test]
#[ignore = "contact-margin experiment report; no fitted cross-rate acceptance thresholds"]
fn report_contact_margin_kicks() {
    println!(
        "SKIN,grade,pattern,kick,hz,peak_rise_cm,peak_angle,travel_z_cm,forward_speed,first_loss_seconds,first_return_seconds,final_support"
    );
    for grade in [0, 3] {
        for pattern in ["one", "diagonal", "all"] {
            for kick in [6.0, 12.0, 20.0, 32.0, 40.0, 80.0] {
                // Zero labels the exact source-step clock, not a configured rate.
                for hz in [0, 20, 21, 59, 120, 144, 240] {
                    let mut c = initial();
                    c.physics.scy = match pattern {
                        "one" => [-kick, 0.0, 0.0, 0.0],
                        "diagonal" => [-kick, 0.0, 0.0, -kick],
                        _ => [-kick; 4],
                    };
                    let mut integration = Integration {
                        rough_cooldown: 1000.0,
                        ..Default::default()
                    };
                    let mut rng = PhysicsRandom::new(0);
                    let nominal = if hz == 0 {
                        1.0
                    } else {
                        f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz)
                    };
                    let mut elapsed = 0.0_f64;
                    let mut rise = 0.0_f32;
                    let mut angle = 0.0_f32;
                    let mut loss = None;
                    let mut regained = None;
                    while elapsed < 16.0 {
                        let scale = nominal.min(16.0 - elapsed);
                        #[allow(clippy::cast_possible_truncation)] // Bounded timestep.
                        let step = Step {
                            scale: scale as f32,
                        };
                        advance_motion(
                            &mut c.physics,
                            &mut c.body,
                            Input::from_bits(Input::UP).unwrap(),
                            TORNADO,
                            &[tracker(grade)],
                            &[],
                            &mut rng,
                            &mut MotionStep::new(step, &mut integration),
                        );
                        elapsed += scale;
                        rise = rise.max(206.0 - c.body.y);
                        angle = angle.max(c.physics.pxy.abs()).max(c.physics.pzy.abs());
                        if !c.physics.mtouch {
                            loss.get_or_insert(elapsed);
                        } else if loss.is_some() {
                            regained.get_or_insert(elapsed);
                        }
                        assert!(
                            [c.body.y, c.body.z, c.physics.pxy, c.physics.pzy]
                                .into_iter()
                                .chain(c.physics.scy)
                                .all(f32::is_finite)
                        );
                    }
                    let seconds = |time: Option<f64>| {
                        time.map_or(-1.0, |t| t / f64::from(LEGACY_UPDATES_PER_SECOND))
                    };
                    println!(
                        "SKIN,{grade},{pattern},{kick},{hz},{rise:.6},{angle:.6},{:.6},{:.6},{:.6},{:.6},{}",
                        c.body.z,
                        c.physics.scz.iter().sum::<f32>() / 4.0,
                        seconds(loss),
                        seconds(regained),
                        c.physics.mtouch
                    );
                }
            }
        }
    }
}
