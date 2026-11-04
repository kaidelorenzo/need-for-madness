//! Keep decorative body rocking above its physical wheel anchors.
//!
//! Mad.drive adds steering lean/rough-road rocking after reconstructing its
//! physical pose. Java's painter can draw the tires over the road; native depth
//! rendering exposes their intersection. Translate only the display pose by the
//! minimum lift that preserves the lowest physical anchor's vertical clearance.
//! Physical penetration, collision impulses and airborne poses are untouched.
use super::{model_position, rotation};
use bevy::prelude::*;
use nfm_sim::race::CarSnapshot;

pub(super) fn offset(car: &CarSnapshot) -> f32 {
    if !car.physics.wtouch || car.physics.capsized {
        return 0.0;
    }
    let physical = Quat::from_rotation_y(car.body.xz.to_radians())
        * Quat::from_rotation_x(car.physics.pzy.to_radians())
        * Quat::from_rotation_z((-car.physics.pxy).to_radians());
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
            assert!(offset(&car).abs() < 0.000_001);
            car.body.zy += 3.0;
            car.body.xy -= 4.0;
            let before = car.clone();
            let lift = offset(&car);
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
            assert!(offset(&car).abs() < f32::EPSILON);
            car.physics.wtouch = true;
            car.physics.capsized = true;
            assert!(offset(&car).abs() < f32::EPSILON);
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
            offset(&car).abs() < 0.000_001,
            "the less-tilted body already clears the physical low point"
        );
        car.physics.pxy = 0.0;
        car.body.xy = 4.0;
        car.body.y = 350.0;
        let displayed = super::super::position(&car);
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
                    new_overlap = new_overlap.max(-bottom - offset(car));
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
                let lift = offset(car);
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
