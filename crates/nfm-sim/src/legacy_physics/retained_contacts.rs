//! Opt-in contact geometry from the pose which free reconstruction would retain.
//! Source virtual compression remains the angular signal. Nothing persists here.
use super::{
    Body, MotionStep, VehicleDynamics,
    chassis::{self, AlignmentFrame, Orientation},
};
type Points = [[f32; 4]; 3];

pub(super) struct FreeResponse {
    pub frame: AlignmentFrame,
    pub points: Points,
    pub command: [f32; 3],
}
pub(super) struct Prediction {
    pub points: Points,
    virtual_points: Points,
    origin: [f32; 3],
    local_mean: [f32; 3],
}
impl FreeResponse {
    pub fn predict(
        &self,
        body: &Body,
        grat: i32,
        zyinv: bool,
        proposed: Points,
        channels: &VehicleDynamics,
        step: &MotionStep<'_>,
    ) -> Prediction {
        let mut frame = self.frame;
        frame.orientation.heading =
            body.xz + step.source_integer(step.integrate_angular_rate(channels.yaw_rate()));
        let solve = || {
            chassis::alignment(
                body.geometry,
                channels.scy,
                self.points,
                proposed,
                step.elapsed(),
                frame,
                step.experimental(),
            )
        };
        // Prediction must not masquerade as an applied turn in solver traces.
        #[cfg(test)]
        let (pitch, roll) = super::contact_trace::without_alignment(solve);
        #[cfg(not(test))]
        let (pitch, roll) = solve();
        let orientation = Orientation {
            heading: frame.orientation.heading,
            roll: frame.orientation.roll + roll * frame.signs[1],
            pitch: frame.orientation.pitch + pitch * frame.signs[0],
        };
        let origin = if frame.java_bug_fixes {
            chassis::reconstruct_origin(body.geometry, grat, orientation, proposed)
        } else {
            chassis::reconstruct(
                body.geometry,
                grat,
                orientation,
                zyinv,
                &proposed[0],
                &proposed[1],
                &proposed[2],
            )
        };
        let origin = std::array::from_fn(|a| step.source_integer(origin[a] + self.command[a]));
        let local = chassis::wheel_points(body.geometry, grat, orientation, [0.0; 3]);
        Prediction {
            points: chassis::wheel_points(body.geometry, grat, orientation, origin),
            virtual_points: proposed,
            origin,
            local_mean: local.map(chassis::mean),
        }
    }
}
impl Prediction {
    /// Apply the actual rigid contact correction to the source compression
    /// probes. The free angular contribution is neither removed nor applied twice.
    pub fn response_points(&self, corrected: Points) -> Points {
        std::array::from_fn(|a| {
            std::array::from_fn(|k| {
                self.virtual_points[a][k] + (corrected[a][k] - self.points[a][k])
            })
        })
    }
    /// Retain the free origin, apply actual mean contact displacement once,
    /// and rotate the fixed layout about that centroid. In the no-contact case
    /// this is the free origin exactly, including the selected source policy.
    pub fn reconstruct(
        &self,
        geometry: super::Geometry,
        grat: i32,
        orientation: Orientation,
        corrected: Points,
    ) -> [f32; 3] {
        let local = chassis::wheel_points(geometry, grat, orientation, [0.0; 3]).map(chassis::mean);
        std::array::from_fn(|a| {
            let delta = std::array::from_fn(|k| corrected[a][k] - self.points[a][k]);
            self.origin[a] + chassis::mean(delta) + (self.local_mean[a] - local[a])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input::Input,
        legacy_physics::{self, Integration, PhysicsRandom, Step, TORNADO},
    };

    #[test]
    fn free_prediction_retains_the_existing_angular_rule_and_motion() {
        for scaling in [false, true] {
            for fixes in [false, true] {
                for h in [1.0, 0.173, 1.0 / 12.0] {
                    for (roll, pitch) in [
                        (0.0, 0.0),
                        (10.0, 7.0),
                        (20.0, 65.0),
                        (-30.0, 30.0),
                        (125.0, -135.0),
                        (180.0, 0.0),
                    ] {
                        for buttons in [0, Input::HANDBRAKE | Input::UP | Input::DOWN | Input::LEFT]
                        {
                            let (mut body, mut channels) =
                                legacy_physics::free_rotation_tests::state(0, pitch, 0.0);
                            body.y = -10_000.0;
                            body.xy = roll;
                            channels.pxy = roll;
                            body.xz = 37.5;
                            channels.loop_state = 2;
                            let input = Input::from_bits(buttons).unwrap();
                            channels.scy = [109.0, -56.595_78, -90.200_01, -90.200_01];
                            channels.scx = [5.0, -3.0, 2.0, 7.0];
                            channels.scz = [240.0, 231.0, 210.0, 220.0];
                            let mut other_body = body.clone();
                            let mut other_channels = channels.clone();
                            let timing = Step {
                                authored_dt: h,
                                ..Step::SOURCE
                            }
                            .with_experimental_scaling(scaling)
                            .with_java_bug_fixes(fixes);
                            let mut rng = PhysicsRandom::default();
                            let mut other_rng = rng.clone();
                            let mut integration = Integration::default();
                            let mut other_integration = integration.clone();
                            legacy_physics::advance_motion(
                                &mut channels,
                                &mut body,
                                input,
                                TORNADO,
                                &[],
                                &mut rng,
                                &mut MotionStep::new(timing, &mut integration),
                            );
                            let trace = legacy_physics::contact_trace::capture(|| {
                                legacy_physics::advance_motion(
                                    &mut other_channels,
                                    &mut other_body,
                                    input,
                                    TORNADO,
                                    &[],
                                    &mut other_rng,
                                    &mut MotionStep::new(
                                        timing.with_experimental_contacts(true),
                                        &mut other_integration,
                                    ),
                                );
                            });
                            assert_eq!(channels, other_channels);
                            assert_eq!(
                                body, other_body,
                                "no contact must preserve the old free update exactly"
                            );
                            assert_eq!(integration, other_integration);
                            assert_eq!(rng, other_rng);
                            let prediction = trace
                                .iter()
                                .find(|s| s.stage == "contact_prediction")
                                .unwrap();
                            let rebuilt =
                                trace.iter().find(|s| s.stage == "reconstructed").unwrap();
                            assert_eq!(prediction.points, rebuilt.points);
                        }
                    }
                }
            }
        }
    }
}
