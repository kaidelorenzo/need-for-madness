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
        }
    }
    fn normal_velocity(&self) -> f32 {
        self.physics.scy.iter().sum::<f32>() * 0.25 * cos(self.pitch)
            + self.physics.scz.iter().sum::<f32>() * 0.25 * sin(self.pitch)
    }
    fn step(&mut self, timing: Step) {
        // Hold an aligned, zero-compression patch. Keep wheel velocities live;
        // discard only the body's reconstructed pose and the full-support latch.
        self.body.x = 0.0;
        self.body.z = 0.0;
        self.body.y =
            -1000.0 - f32::from(i16::try_from(self.body.geometry.grat).unwrap()) / cos(self.pitch);
        self.body.xz = 0.0;
        self.body.xy = 0.0;
        self.body.zy = self.pitch;
        self.physics.pxy = 0.0;
        self.physics.pzy = self.pitch;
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
fn fixed_slope_feedback_follows_the_sampled_penetration_recurrence() {
    for pitch in [15, 30, 60] {
        for incoming in [20.0, 80.0] {
            for subdivisions in [1_u16, 2, 6, 12] {
                let mut plane = FixedPlane::new(pitch, incoming);
                let h = 1.0 / f32::from(subdivisions);
                let c = cos(f32::from(pitch));
                let divisor = (1.0 + f32::from(50 - pitch) / 30.0).max(1.0);
                let mut expected = incoming;
                for _ in 0..subdivisions {
                    // Actual zero-compression depth is w*h + g*c*h²/2.
                    // The solver changes only vertical velocity by depth/D.
                    expected += 7.0 * c * h - c / divisor * (expected * h + 3.5 * c * h * h);
                    plane.step(
                        Step {
                            scale: h,
                            ..Step::SOURCE
                        }
                        .with_experimental_scaling(true),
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
    println!("FIXED slope incoming subdivisions measured euler_limit source");
    for pitch in [15, 30, 60] {
        for incoming in [20.0, 80.0] {
            let c = cos(f32::from(pitch));
            let divisor = (1.0 + f32::from(50 - pitch) / 30.0).max(1.0);
            let limit = 7.0 * divisor + (incoming - 7.0 * divisor) * libm::expf(-c / divisor);
            let mut source = FixedPlane::new(pitch, incoming);
            source.step(Step::SOURCE);
            for subdivisions in [1_u16, 2, 6, 12, 48] {
                let mut plane = FixedPlane::new(pitch, incoming);
                for _ in 0..subdivisions {
                    plane.step(
                        Step {
                            scale: 1.0 / f32::from(subdivisions),
                            ..Step::SOURCE
                        }
                        .with_experimental_scaling(true),
                    );
                }
                println!(
                    "FIXED {pitch} {incoming} {subdivisions} {:.6} {limit:.6} {:.6}",
                    plane.normal_velocity(),
                    source.normal_velocity()
                );
            }
        }
    }
}
