//! Flat-to-incline contact over two authored updates, starting at identical state.
//! The no-ramp run controls for free driving, gravity and horizontal support.
#![allow(clippy::cast_possible_truncation)]
use super::*;
use crate::legacy_physics::{Step, Tracker};

fn definition(ramp: bool) -> RaceDefinition {
    RaceDefinition::new(
        Track {
            trackers: if ramp {
                vec![Tracker {
                    source_object: None,
                    x: 0,
                    y: 250,
                    z: 8_000,
                    radx: 2_000,
                    rady: 2_000,
                    radz: 2_000,
                    xy: 0,
                    zy: -30,
                    skid: 0,
                    damage: 0,
                    notwall: false,
                }]
            } else {
                vec![]
            },
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
}

fn initial(definition: &RaceDefinition) -> Snapshot {
    let mut simulation = Simulation::from_definition(definition);
    let entity = simulation.entities[0];
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.y = (250 - body.geometry.grat) as f32;
        // The front axle is ten legacy centimetres before the plane meets
        // the global floor. Heading zero removes pitch/roll coupling here.
        body.z = 8_000.0 - *body.geometry.keyz.iter().max().unwrap() as f32 - 10.0;
        body.xz = 0.0;
    }
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.power = 98.0;
        // Protect power so the two-update window isolates contact response.
        physics.xtpower = 200;
        physics.speed = 200.0;
        physics.scz = [200.0; 4];
        physics.mtouch = true;
        physics.wtouch = true;
    }
    simulation.snapshot()
}

#[test]
#[ignore = "short contact trace, not a cross-rate acceptance bound"]
fn report_incline_transition() {
    println!(
        "TRANSITION ramp clock time_ms y z pitch speed front_vy rear_vy full_support wheel_support"
    );
    for ramp in [false, true] {
        let definition = definition(ramp);
        let initial = initial(&definition);
        for hz in [
            None,
            Some(20),
            Some(60),
            Some(120),
            Some(240),
            Some(480),
            Some(960),
        ] {
            let mut simulation = Simulation::from_definition(&definition);
            simulation.restore(&initial);
            let step = hz.map_or(1.0, |hz| {
                f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(hz)
            });
            let mut elapsed = 0.0_f64;
            while elapsed < 2.0 {
                let scale = step.min(2.0 - elapsed);
                if hz.is_none() {
                    simulation.step_legacy_reference([Input::NEUTRAL]);
                } else {
                    simulation.step_with_timing(
                        &[Input::NEUTRAL],
                        Step {
                            authored_dt: scale as f32,
                            ..Step::SOURCE
                        },
                    );
                }
                elapsed += scale;
                let state = simulation.snapshot();
                let car = &state.cars[0];
                assert!(
                    [car.body.y, car.body.z, car.physics.pzy, car.physics.speed]
                        .into_iter()
                        .chain(car.physics.scy)
                        .all(f32::is_finite)
                );
                if !ramp {
                    // The control must remain on the floor without rotating;
                    // otherwise this fixture does not isolate ramp contact.
                    assert!(car.physics.pzy.abs() < 0.01);
                    assert!(car.physics.mtouch && car.physics.wtouch);
                    assert!((car.body.y - initial.cars[0].body.y).abs() < 0.01);
                }
                let clock = hz.map_or_else(|| "source".to_owned(), |hz| hz.to_string());
                println!(
                    "TRANSITION {ramp} {clock} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {} {}",
                    elapsed * 1_000.0 / f64::from(LEGACY_UPDATES_PER_SECOND),
                    car.body.y,
                    car.body.z,
                    car.physics.pzy,
                    car.physics.speed,
                    car.physics.scy[0],
                    car.physics.scy[2],
                    car.physics.mtouch,
                    car.physics.wtouch
                );
            }
        }
    }
}
