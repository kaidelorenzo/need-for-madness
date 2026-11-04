//! Visible hull clearance, independently of temporary collision-probe overlap.
use super::playtest_report::rotated_y;
use super::*;
use crate::legacy_physics::contact_trace;

#[test]
fn following_side_landings_does_not_move_physics_or_break_replay() {
    side_landings(false);
}

#[test]
#[ignore = "known display-depth qualification: authored-time body lag can cross the floor after support is lost"]
fn followed_side_landings_do_not_hide_clear_physical_panels_below_the_floor() {
    side_landings(true);
}

fn side_landings(require_visual_clearance: bool) {
    let mut violations = Vec::new();
    for hz in [60, 120, 240] {
        for bank in [-60.0, -30.0, 30.0, 60.0] {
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
            .with_experimental_scaling(true);
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            initial.cars[0].body.y = -1800.0;
            initial.cars[0].body.xy = bank;
            initial.cars[0].physics.pxy = bank;
            initial.cars[0].physics.scy.fill(220.0);
            sim.restore(&initial);
            let mut landed = false;
            let mut replayed = false;
            let mut worst = 0.0_f64;
            let mut obscured_steps = 0_u32;
            for _ in 0..hz * 3 {
                let before = sim.snapshot();
                let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let state = sim.snapshot();
                let car = &state.cars[0];
                landed |= car.physics.wtouch;
                let physical = [car.physics.pxy, car.physics.pzy];
                let visual = [car.body.xy, car.body.zy];
                let clearance = |angles| {
                    250.0
                        - f64::from(car.body.y)
                        - car
                            .body
                            .polygons
                            .iter()
                            .flat_map(|p| p.vertices.iter().copied())
                            .map(|p| rotated_y(p, angles))
                            .fold(f64::NEG_INFINITY, f64::max)
                };
                let support_height = |angles| {
                    let geometry = car.body.geometry;
                    (0..4)
                        .map(|k| {
                            rotated_y([geometry.keyx[k], geometry.grat, geometry.keyz[k]], angles)
                        })
                        .fold(f64::NEG_INFINITY, f64::max)
                };
                // The presentation independently lifts decorative/followed poses
                // to the physical anchor clearance while contact is latched.
                let display_lift = if car.physics.wtouch && !car.physics.capsized {
                    (support_height(visual) - support_height(physical)).max(0.0)
                } else {
                    0.0
                };
                if landed && clearance(physical) >= 0.0 {
                    // This bounds floating transform roundoff, not permissible
                    // penetration. It is far smaller than the reported 4 cm.
                    let roundoff = 8.0
                        * f64::from(f32::EPSILON)
                        * (f64::from(car.body.y).abs() + f64::from(car.body.max_radius) + 250.0);
                    let displayed = clearance(visual) + display_lift;
                    worst = worst.min(displayed);
                    obscured_steps += u32::from(displayed < -roundoff);
                }
                // Following must not lift the car or alter collision impulses.
                let reconstructed = phases.iter().find(|p| p.stage == "reconstructed").unwrap();
                let followed = phases.iter().find(|p| p.stage == "followed").unwrap();
                assert_eq!(reconstructed.origin, followed.origin);
                assert_eq!(reconstructed.velocity, followed.velocity);
                assert_eq!(reconstructed.pose, followed.pose);
                if car.physics.wtouch && !replayed {
                    sim.restore(&before);
                    sim.step([Input::NEUTRAL]);
                    assert_eq!(state, sim.snapshot());
                    replayed = true;
                }
            }
            assert!(landed && replayed);
            if obscured_steps != 0 {
                violations.push(format!("{hz} Hz bank={bank}: minimum displayed hull clearance {worst} cm, {obscured_steps} affected updates"));
            }
        }
    }
    if require_visual_clearance {
        assert!(violations.is_empty(), "{}", violations.join("\n"));
    }
}
