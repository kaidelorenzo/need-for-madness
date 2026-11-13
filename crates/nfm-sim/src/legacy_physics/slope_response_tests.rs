//! Component diagnosis through the real movement boundary. Prescribing the pose
//! removes reconstruction and grip; these are not whole-car acceptance budgets.
use super::*;
use crate::input::Input;

struct FixedPlane {
    body: Body,
    physics: VehicleDynamics,
    integration: Integration,
    random: PhysicsRandom,
    tracker: Tracker,
    pitch: f32,
    depth: f32,
}
impl FixedPlane {
    fn new(pitch: i16, normal_velocity: f32) -> Self {
        let body = crate::race::Simulation::new(crate::race::Track::default())
            .snapshot()
            .cars
            .remove(0)
            .body;
        let angle = f32::from(pitch);
        Self {
            body,
            physics: VehicleDynamics {
                scy: [(normal_velocity - 200.0 * sin(angle)) / cos(angle); 4],
                scz: [200.0; 4],
                ..Default::default()
            },
            integration: Integration::default(),
            random: PhysicsRandom::new(0),
            tracker: Tracker {
                source_object: None,
                x: 0,
                y: -1000,
                z: 0,
                radx: 2000,
                rady: 2000,
                radz: 2000,
                xy: 0,
                zy: -i32::from(pitch),
                skid: 0,
                damage: 0,
                notwall: false,
            },
            pitch: angle,
            depth: 0.0,
        }
    }
    fn sideways(mut self) -> Self {
        self.tracker.xy = -self.tracker.zy;
        self.tracker.zy = 0;
        self.physics.scx = self.physics.scz.map(|v| -v);
        self.physics.scz = [0.0; 4];
        self
    }
    fn normal_velocity(&self) -> f32 {
        self.physics.scy.iter().sum::<f32>() * 0.25 * cos(self.pitch)
            + (self.physics.scz.iter().sum::<f32>() - self.physics.scx.iter().sum::<f32>())
                * 0.25
                * sin(self.pitch)
    }
    fn step(&mut self, timing: Step) {
        // Hold an aligned, zero-compression patch. Keep wheel velocities live;
        // discard only the body's reconstructed pose and the full-support latch.
        self.body.x = 0.0;
        self.body.z = 0.0;
        self.body.y = -1000.0
            + (self.depth - f32::from(i16::try_from(self.body.geometry.grat).unwrap()))
                / cos(self.pitch);
        self.body.xz = 0.0;
        self.body.xy = if self.tracker.xy == 0 {
            0.0
        } else {
            self.pitch
        };
        self.body.zy = if self.tracker.zy == 0 {
            0.0
        } else {
            self.pitch
        };
        self.physics.pxy = self.body.xy;
        self.physics.pzy = self.body.zy;
        self.physics.mtouch = false;
        self.physics.wtouch = true;
        advance_motion(
            &mut self.physics,
            &mut self.body,
            Input::NEUTRAL,
            TORNADO,
            std::slice::from_ref(&self.tracker),
            &mut self.random,
            &mut MotionStep::new(timing, &mut self.integration),
        );
    }
}

#[test]
fn ordinary_fixed_slope_feedback_keeps_the_source_penetration_recurrence() {
    for pitch in [15, 30, 60] {
        for incoming in [20.0, 80.0] {
            for subdivisions in [1_u16, 2, 6, 12] {
                let mut plane = FixedPlane::new(pitch, incoming);
                let h = 1.0 / f32::from(subdivisions);
                let c = cos(f32::from(pitch));
                let divisor = (1.0 + f32::from(50 - pitch) / 30.0).max(1.0);
                let mut expected = incoming;
                for _ in 0..subdivisions {
                    // Ordinary kick-then-drift depth is w*h + g*c*h².
                    // The solver changes only vertical velocity by depth/D.
                    expected += 7.0 * c * h - c / divisor * (expected * h + 7.0 * c * h * h);
                    plane.step(
                        Step {
                            authored_dt: h,
                            ..Step::SOURCE
                        }
                        .with_experimental_scaling(false),
                    );
                    assert!(
                        (plane.normal_velocity() - expected).abs() < 0.03,
                        "{pitch}° ×{subdivisions}: {} vs {expected}",
                        plane.normal_velocity()
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "fixed-pose slope feedback observations, not a gameplay closeness bound"]
fn report_fixed_slope_feedback() {
    println!("FIXED slope incoming subdivisions measured sampled_rule_limit retained_clock source");
    for pitch in [15, 30, 60] {
        for incoming in [20.0, 80.0] {
            let c = cos(f32::from(pitch));
            let divisor = (1.0 + f32::from(50 - pitch) / 30.0).max(1.0);
            let limit = 7.0 * divisor + (incoming - 7.0 * divisor) * libm::expf(-c / divisor);
            let rate = -libm::log1pf(-c / divisor);
            let equilibrium = 7.0 * c / rate;
            let retained = equilibrium + (incoming - equilibrium) * libm::expf(-rate);
            let mut source = FixedPlane::new(pitch, incoming);
            source.step(Step::SOURCE);
            for subdivisions in [1_u16, 2, 6, 12, 48] {
                let mut plane = FixedPlane::new(pitch, incoming);
                for _ in 0..subdivisions {
                    plane.step(
                        Step {
                            authored_dt: 1.0 / f32::from(subdivisions),
                            ..Step::SOURCE
                        }
                        .with_experimental_scaling(true),
                    );
                }
                println!(
                    "FIXED {pitch} {incoming} {subdivisions} {:.6} {limit:.6} {retained:.6} {:.6}",
                    plane.normal_velocity(),
                    source.normal_velocity()
                );
            }
        }
    }
}

#[test]
fn experimental_slope_motion_retention_composes_with_gravity() {
    for pitch in [15, 30, 60] {
        let c = cos(f32::from(pitch));
        let divisor = (1.0 + f32::from(50 - pitch) / 30.0).max(1.0);
        let rate = -libm::log1pf(-c / divisor);
        let equilibrium = 7.0 * c / rate;
        for incoming in [0.0, 20.0, 80.0] {
            let expected = equilibrium + (incoming - equilibrium) * libm::expf(-rate);
            for sideways in [false, true] {
                for subdivisions in [1_u16, 2, 6, 12, 48] {
                    let mut plane = FixedPlane::new(pitch, incoming);
                    if sideways {
                        plane = plane.sideways();
                    }
                    for _ in 0..subdivisions {
                        plane.step(
                            Step {
                                authored_dt: 1.0 / f32::from(subdivisions),
                                ..Step::SOURCE
                            }
                            .with_experimental_scaling(true),
                        );
                    }
                    assert!(
                        (plane.normal_velocity() - expected).abs() < 0.03,
                        "{pitch}° ×{subdivisions} sideways={sideways}: {} vs {expected}",
                        plane.normal_velocity()
                    );
                }
            }
        }
    }
}

#[test]
fn existing_slope_error_follows_the_same_controller_clock_as_damping() {
    for pitch in [15, 30, 60] {
        let c = cos(f32::from(pitch));
        let divisor = (1.0 + f32::from(50 - pitch) / 30.0).max(1.0);
        for sideways in [false, true] {
            for h in [1.0, 0.5, 1.0 / 6.0, 1.0 / 48.0] {
                let run = |depth| {
                    let mut plane = FixedPlane::new(pitch, 80.0);
                    if sideways {
                        plane = plane.sideways();
                    }
                    plane.depth = depth;
                    plane.step(
                        Step {
                            authored_dt: h,
                            ..Step::SOURCE
                        }
                        .with_experimental_scaling(true),
                    );
                    plane.normal_velocity()
                };
                // Hold a position-error input constant, not an impact impulse.
                // Both affine terms share r^h; source geometry projection itself
                // is still applied without a duration multiplier.
                let difference = run(20.0) - run(0.0);
                assert!(
                    (difference + 20.0 * (1.0 - libm::powf(1.0 - c / divisor, h))).abs() < 0.03,
                    "{pitch}° h={h} sideways={sideways}: overlap contribution {difference}"
                );
            }
        }
    }
}

#[test]
fn slope_entry_uses_only_time_after_the_free_trajectory_reaches_the_plane() {
    for pitch in [15, 30, 60] {
        let c = f64::from(cos(f32::from(pitch)));
        let divisor = (1.0 + f64::from(50 - pitch) / 30.0).max(1.0);
        let rate = -libm::log1p(-c / divisor);
        for h in [1.0_f32, 0.5, 1.0 / 6.0, 1.0 / 48.0] {
            for sideways in [false, true] {
                let mut plane = FixedPlane::new(pitch, 80.0);
                if sideways {
                    plane = plane.sideways();
                }
                plane.depth = -5.0;
                let entry = (libm::sqrt(80.0 * 80.0 + 2.0 * 7.0 * c * 5.0) - 80.0) / (7.0 * c);
                let expected = if entry >= f64::from(h) {
                    80.0 + 7.0 * c * f64::from(h)
                } else {
                    let duration = f64::from(h) - entry;
                    let equilibrium = 7.0 * c / rate;
                    equilibrium
                        + (80.0 + 7.0 * c * entry - equilibrium) * libm::exp(-rate * duration)
                };
                plane.step(
                    Step {
                        authored_dt: h,
                        ..Step::SOURCE
                    }
                    .with_experimental_scaling(true),
                );
                assert!(
                    (f64::from(plane.normal_velocity()) - expected).abs() < 0.03,
                    "{pitch}° h={h} sideways={sideways}: {} vs {expected}",
                    plane.normal_velocity()
                );
            }
        }
    }
}

#[test]
fn separating_slope_overlap_is_projected_without_attractive_damping() {
    for pitch in [15, 30, 60] {
        for sideways in [false, true] {
            let mut plane = FixedPlane::new(pitch, -40.0);
            if sideways {
                plane = plane.sideways();
            }
            plane.depth = 10.0;
            let h = 1.0 / 6.0;
            plane.step(
                Step {
                    authored_dt: h,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(true),
            );
            let expected = -40.0 + 7.0 * cos(f32::from(pitch)) * h;
            assert!(
                plane.normal_velocity() <= expected + 0.01,
                "{pitch}° sideways={sideways}: slope pulled the separating patch inward"
            );
        }
    }
}
