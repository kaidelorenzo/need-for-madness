//! Display-only clearance for source rocking and the followed model pose.
//! Java's painter does not clip whole-car drawing at the ground depth. Native
//! depth rendering can expose a lagging model below a clear physical hull.
//! Preserve contact-anchor clearance, then repair only floor overlap introduced
//! by the final interpolated display pose. Actual physical burial remains visible.
use super::{model_position, physical_rotation, rotation};
use bevy::prelude::*;
use nfm_sim::race::CarSnapshot;

pub(super) fn contact_offset(car: &CarSnapshot) -> f32 {
    if !car.physics.wtouch || car.physics.capsized {
        return 0.0;
    }
    let physical = physical_rotation(car);
    let visual = rotation(car);
    let geometry = car.body.geometry;
    let mut physical_min = f32::INFINITY;
    let mut visual_min = f32::INFINITY;
    for k in 0..4 {
        let anchor = model_position([geometry.keyx[k], geometry.grat, geometry.keyz[k]]);
        physical_min = physical_min.min((physical * anchor).y);
        visual_min = visual_min.min((visual * anchor).y);
    }
    (physical_min - visual_min).max(0.0)
}

/// The legacy world floor is y=0. Remove only display-introduced penetration:
/// the model may remain as deeply buried as the physical hull. This continuous
/// bound avoids a pose jump when the physical hull crosses the floor. Use current
/// (including damaged) polygons and final interpolated transforms.
pub(super) fn floor_offset(
    polygons: &[nfm_sim::model::Polygon],
    physical: &Transform,
    visual: &Transform,
) -> f32 {
    if physical == visual {
        return 0.0;
    }
    let (mut physical_min, mut visual_min) = (f32::INFINITY, f32::INFINITY);
    for vertex in polygons.iter().flat_map(|p| p.vertices.iter().copied()) {
        let vertex = model_position(vertex);
        physical_min = physical_min.min(physical.transform_point(vertex).y);
        visual_min = visual_min.min(visual.transform_point(vertex).y);
    }
    (physical_min.min(0.0) - visual_min).max(0.0)
}

/// Tires are separate child meshes and are not included in body polygons.
/// Match their actual cylinder geometry, steering and parent pose. The analytic
/// cylinder bound covers every disposable wheel-spin phase.
pub(super) fn tire_floor_offset(
    wheels: &[nfm_sim::model::Wheel],
    steering: f32,
    physical: &Transform,
    visual: &Transform,
) -> f32 {
    if physical == visual {
        return 0.0;
    }
    let bottom = |pose: &Transform| {
        wheels
            .iter()
            .map(|wheel| {
                let rotation =
                    pose.rotation * super::wheels::wheel_rotation(steering, 0.0, wheel.steering);
                let center = pose.transform_point(model_position(wheel.center));
                let tire = super::car_assets::tire_shape(wheel);
                let axis = rotation * Vec3::Y;
                let radial = tire.radius * (1.0 - axis.y * axis.y).max(0.0).sqrt();
                center.y - tire.half_height * axis.y.abs() - radial
            })
            .fold(f32::INFINITY, f32::min)
    };
    (bottom(physical).min(0.0) - bottom(visual)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::{
        car::CarDefinition,
        definition::RaceDefinition,
        input::Input,
        legacy_physics::Tracker,
        race::{Simulation, Track},
    };

    #[test]
    fn decorative_lean_preserves_physical_clearance_without_changing_state() {
        let definition =
            RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 1).unwrap();
        let mut car = Simulation::from_definition(&definition)
            .snapshot()
            .cars
            .remove(0);
        car.physics.wtouch = true;
        for (pitch, roll) in [(0.0_f32, 0.0_f32), (25.0, 30.0)] {
            car.physics.pzy = pitch;
            car.physics.pxy = roll;
            car.body.zy = pitch;
            car.body.xy = roll;
            assert!(contact_offset(&car).abs() < 0.000_001);
            car.body.zy += 3.0;
            car.body.xy -= 4.0;
            let before = car.clone();
            let lift = contact_offset(&car);
            assert!(lift > 0.0);
            let physical = Quat::from_rotation_y(car.body.xz.to_radians())
                * Quat::from_rotation_x(pitch.to_radians())
                * Quat::from_rotation_z((-roll).to_radians());
            let visual = rotation(&car);
            let anchors = (0..4)
                .map(|k| {
                    model_position([
                        car.body.geometry.keyx[k],
                        car.body.geometry.grat,
                        car.body.geometry.keyz[k],
                    ])
                })
                .collect::<Vec<_>>();
            let physical_min = anchors
                .iter()
                .map(|a| (physical * *a).y)
                .fold(f32::INFINITY, f32::min);
            let visual_min = anchors
                .iter()
                .map(|a| (visual * *a).y)
                .fold(f32::INFINITY, f32::min);
            assert!(visual_min + lift + 0.000_001 >= physical_min);
            assert_eq!(car, before);
            car.physics.wtouch = false;
            assert!(contact_offset(&car).abs() < f32::EPSILON);
            car.physics.wtouch = true;
            car.physics.capsized = true;
            assert!(contact_offset(&car).abs() < f32::EPSILON);
            car.physics.capsized = false;
        }
    }

    #[test]
    fn a_lagging_body_does_not_hover_and_physical_burial_is_not_hidden() {
        let definition =
            RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 1).unwrap();
        let mut car = Simulation::from_definition(&definition)
            .snapshot()
            .cars
            .remove(0);
        car.physics.wtouch = true;
        car.physics.pxy = 45.0;
        car.body.xy = 0.0;
        assert!(
            contact_offset(&car).abs() < 0.000_001,
            "the less-tilted body already clears the physical low point"
        );
        car.physics.pxy = 0.0;
        car.body.xy = 4.0;
        car.body.y = 350.0;
        let displayed = super::super::interpolated_transform(&car, &car, 1.0).translation;
        assert!(
            displayed.y < 0.0,
            "actual below-ground physics stays below ground"
        );
    }

    #[test]
    fn real_tan_shoulder_rocking_no_longer_puts_the_displayed_tires_through_the_road() {
        for hz in [21, 120] {
            let definition = RaceDefinition::new(
                Track {
                    trackers: vec![Tracker {
                        source_object: None,
                        x: 0,
                        y: 250,
                        z: 0,
                        radx: 100_000,
                        radz: 100_000,
                        rady: 0,
                        xy: 0,
                        zy: 0,
                        skid: 2,
                        damage: 1,
                        notwall: false,
                    }],
                    ..Track::default()
                },
                vec![CarDefinition::tornado()],
                1,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut old_overlap = 0.0_f32;
            let mut new_overlap = 0.0_f32;
            for _ in 0..hz * 5 {
                sim.step([Input::from_bits(Input::UP).unwrap()]);
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[0];
                let q = rotation(car);
                for wheel in car.wheels.iter() {
                    let axle = q * Vec3::X;
                    let center_y =
                        (q * model_position(wheel.center)).y + (250.0 - car.body.y) * 0.01;
                    let bottom =
                        center_y - wheel.height as f32 * 0.013 * (1.0 - axle.y * axle.y).sqrt();
                    old_overlap = old_overlap.max(-bottom);
                    new_overlap = new_overlap.max(-bottom - contact_offset(car));
                }
            }
            assert!(
                old_overlap > 0.01,
                "reproduces visible tire burial at {hz} Hz: {old_overlap}"
            );
            assert!(
                new_overlap < 0.005,
                "displayed tires stay above the shoulder at {hz} Hz: {new_overlap}"
            );
        }
    }
    #[test]
    fn actual_side_landings_keep_the_interpolated_model_above_a_clear_physical_hull() {
        use super::super::{interpolated_position, interpolated_transform};
        use ggrs::{GameStateCell, GgrsRequest, InputStatus};
        use nfm_sim::rollback::RollbackState;
        let mut reproduced = false;
        for history in [false, true] {
            for hz in [60, 120, 240] {
                for bank in [-60.0, -30.0, 30.0, 60.0] {
                    let definition = RaceDefinition::new(
                        Track {
                            trackers: vec![],
                            ..Track::default()
                        },
                        vec![CarDefinition::tornado()],
                        0,
                    )
                    .unwrap()
                    .with_contact_history(history)
                    .with_tick_hz(hz)
                    .unwrap();
                    let sim = Simulation::from_definition(&definition);
                    let mut initial = sim.snapshot();
                    initial.cars[0].body.y = -1800.0;
                    initial.cars[0].body.xy = bank;
                    initial.cars[0].physics.pxy = bank;
                    initial.cars[0].physics.scy.fill(220.0);
                    let mut state = RollbackState::new(sim);
                    let cell = GameStateCell::default();
                    cell.save(0, Some(initial), None);
                    state
                        .apply(vec![GgrsRequest::LoadGameState { cell, frame: 0 }])
                        .unwrap();
                    let mut landed = false;
                    for _ in 0..hz * 3 {
                        let before = state.snapshot();
                        state
                            .apply(vec![GgrsRequest::AdvanceFrame {
                                inputs: vec![(Input::NEUTRAL, InputStatus::Confirmed)],
                            }])
                            .unwrap();
                        let after = state.snapshot();
                        let old = &before.cars[0];
                        let new = &after.cars[0];
                        landed |= new.physics.wtouch;
                        if !landed {
                            continue;
                        }
                        for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
                            let physical = Transform::from_translation(
                                super::super::physical_position(old)
                                    .lerp(super::super::physical_position(new), alpha),
                            )
                            .with_rotation(
                                physical_rotation(old).slerp(physical_rotation(new), alpha),
                            );
                            let uncorrected =
                                Transform::from_translation(interpolated_position(old, new, alpha))
                                    .with_rotation(rotation(old).slerp(rotation(new), alpha));
                            let rendered = interpolated_transform(old, new, alpha);
                            let bottom = |pose: Transform| {
                                new.body
                                    .polygons
                                    .iter()
                                    .flat_map(|p| p.vertices.iter().copied())
                                    .map(|v| pose.transform_point(model_position(v)).y)
                                    .fold(f32::INFINITY, f32::min)
                            };
                            let roundoff =
                                16.0 * f32::EPSILON * (physical.translation.y.abs() + 5.0);
                            if bottom(physical) >= 0.0 {
                                reproduced |= bottom(uncorrected) < -roundoff;
                                assert!(
                                    bottom(rendered) >= -roundoff,
                                    "{hz} Hz bank={bank} alpha={alpha}: {}",
                                    bottom(rendered)
                                );
                            }
                        }
                        assert_eq!(
                            state.snapshot(),
                            after,
                            "display correction cannot change simulation state"
                        );
                    }
                    assert!(landed);
                }
            }
        }
        assert!(
            reproduced,
            "exercise the previous lag/interpolation floor clipping"
        );
    }

    #[test]
    fn floor_clearance_preserves_actual_burial_and_is_continuous_at_the_floor() {
        let definition =
            RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap();
        let state = Simulation::from_definition(&definition).snapshot();
        let polygons = &state.cars[0].body.polygons;
        let bottom = |pose: Transform| {
            polygons
                .iter()
                .flat_map(|p| p.vertices.iter().copied())
                .map(|v| pose.transform_point(model_position(v)).y)
                .fold(f32::INFINITY, f32::min)
        };
        let mut physical = Transform::from_xyz(0.0, -10.0, 0.0);
        let mut visual = physical.with_rotation(Quat::from_rotation_z(0.6));
        visual.translation.y += floor_offset(polygons, &physical, &visual);
        assert!(bottom(visual) < 0.0, "physical burial must remain visible");
        assert!(bottom(visual) + 0.00001 >= bottom(physical));
        physical.translation.y = 10.0;
        visual.translation.y = 10.0;
        assert_eq!(floor_offset(polygons, &physical, &visual), 0.0);
        assert_eq!(floor_offset(polygons, &physical, &physical), 0.0);
        let origin = -bottom(Transform::IDENTITY);
        let mut previous: Option<f32> = None;
        for dy in [-0.001, 0.0, 0.001] {
            let physical = Transform::from_xyz(0.0, origin + dy, 0.0);
            let visual = physical.with_rotation(Quat::from_rotation_z(1.0));
            let lift = floor_offset(polygons, &physical, &visual);
            assert!(lift > 0.0, "reproduce a lagged model entering the floor");
            if let Some(last) = previous {
                assert!((lift - last).abs() < 0.0011);
            }
            previous = Some(lift);
        }
    }

    #[test]
    #[ignore = "separate Garden touchdown rendering lift from physical rebound"]
    fn report_garden_landing_lift() {
        let def = nfm_content::RaceOptions {
            stage: "17".into(),
            tick_hz: 120,
            ..Default::default()
        }
        .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
        .unwrap();
        for (trick, roll_ticks) in [(false, 0), (true, 0), (false, 18), (false, 36), (false, 72)] {
            let mut sim = Simulation::from_definition(&def);
            let mut airborne = false;
            let mut flight_ticks = 0;
            let mut lifted = 0.0_f32;
            let mut previous_ground = true;
            let mut previous_y = 0.0;
            let mut previous_velocity = 0.0;
            let mut previous_supported = true;
            let mut unforced_impulses = 0;
            for tick in 0..120 * 15 {
                let control = if !airborne {
                    Input::from_bits(Input::UP).unwrap()
                } else if flight_ticks < roll_ticks {
                    Input::from_bits(Input::HANDBRAKE | Input::LEFT).unwrap()
                } else if trick {
                    Input::from_bits(Input::HANDBRAKE | Input::UP | Input::DOWN).unwrap()
                } else {
                    Input::NEUTRAL
                };
                if airborne {
                    flight_ticks += 1;
                }
                sim.step([control]);
                let state = sim.snapshot();
                let car = &state.cars[0];
                let contact = car.physics.wtouch;
                if tick > 120 && previous_ground && !contact {
                    airborne = true;
                }
                let lift = super::super::interpolated_transform(car, car, 1.0)
                    .translation
                    .y
                    - super::super::physical_position(car).y;
                let velocity = car.physics.motion_velocity()[1];
                let gravity = 7.0 * nfm_sim::race::LEGACY_UPDATES_PER_SECOND / 120.0;
                let residual = velocity - previous_velocity - gravity;
                if airborne
                    && !previous_supported
                    && !contact
                    && !car.physics.mtouch
                    && !control.pressed(Input::HANDBRAKE)
                    && residual.abs() > 0.1
                {
                    unforced_impulses += 1;
                    println!(
                        "AIR_IMPULSE roll_ticks={roll_ticks} tick={tick} residual={residual} dy={} pose={:?}",
                        car.continuous_world_position()[1] - previous_y,
                        [car.physics.pxy, car.physics.pzy]
                    );
                }
                previous_velocity = velocity;
                previous_supported = contact || car.physics.mtouch;
                if airborne && (contact != previous_ground || lift > lifted + 0.02) {
                    println!(
                        "LANDING_LIFT trick={trick} roll_ticks={roll_ticks} tick={tick} lift={lift} physical_dy={} vy={:?} touch={} settled={} physical={:?} visual={:?}",
                        car.continuous_world_position()[1] - previous_y,
                        car.physics.scy,
                        contact,
                        car.physics.mtouch,
                        [car.physics.pxy, car.physics.pzy],
                        [car.body.xy, car.body.zy]
                    );
                }
                lifted = lifted.max(lift);
                previous_ground = contact;
                previous_y = car.continuous_world_position()[1];
            }
            println!(
                "LANDING_LIFT_SUMMARY trick={trick} roll_ticks={roll_ticks} airborne={airborne} maximum={lifted} unforced_impulses={unforced_impulses}"
            );
        }
    }
}

#[cfg(test)]
mod landing_layers;
