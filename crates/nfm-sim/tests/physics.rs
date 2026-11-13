#![cfg(feature = "legacy-oracle")]

use nfm_sim::{
    input::Input,
    legacy_physics::{TORNADO, VehicleDynamics},
};
#[test]
fn longitudinal_physics_matches_java_bits_for_all_controls_and_gear_boundaries() {
    let csv = include_str!("fixtures/acceleration.csv");
    let mut count = 0;
    for line in csv.lines() {
        let fields: Vec<_> = line.split(',').collect();
        let speed = f32::from_bits(u32::from_str_radix(fields[0], 16).unwrap());
        let power = f32::from_bits(u32::from_str_radix(fields[1], 16).unwrap());
        let input = Input::from_bits(fields[2].parse().unwrap()).unwrap();
        let expected = u32::from_str_radix(fields[3], 16).unwrap();
        let mut physics = VehicleDynamics {
            speed,
            power,
            ..VehicleDynamics::default()
        };
        physics.accelerate(input, TORNADO);
        assert_eq!(
            physics.speed.to_bits(),
            expected,
            "speed={speed} power={power} input={input:?}"
        );
        count += 1;
    }
    assert_eq!(count, 1760);
}
#[test]
#[allow(clippy::too_many_lines, clippy::cast_precision_loss)]
fn four_wheel_movement_matches_java_reference() {
    use nfm_sim::{
        legacy_physics::PhysicsRandom,
        legacy_physics::{Body, Geometry},
    };
    for (scenario, csv) in [
        ("flat", include_str!("fixtures/drive.csv")),
        ("ramp", include_str!("fixtures/ramp.csv")),
        ("wall", include_str!("fixtures/wall.csv")),
        ("air", include_str!("fixtures/air.csv")),
        ("rear", include_str!("fixtures/rear_landing.csv")),
        ("kick:6", include_str!("fixtures/rough_small_kick6.csv")),
        ("kick:12", include_str!("fixtures/rough_small_kick12.csv")),
        ("rough:3:0", include_str!("fixtures/rough3_tornado.csv")),
        ("rough:4:0", include_str!("fixtures/rough4_tornado.csv")),
        ("rough:3:8", include_str!("fixtures/rough3_slot8.csv")),
        ("rough:4:8", include_str!("fixtures/rough4_slot8.csv")),
        ("rough:3:11", include_str!("fixtures/rough3_slot11.csv")),
        ("rough:4:11", include_str!("fixtures/rough4_slot11.csv")),
        ("landing:0:20", include_str!("fixtures/landing_pitch20.csv")),
        ("landing:0:45", include_str!("fixtures/landing_pitch45.csv")),
        ("landing:20:0", include_str!("fixtures/landing_roll20.csv")),
        ("drop:0:0", include_str!("fixtures/drop_upright.csv")),
        ("drop:0:20", include_str!("fixtures/drop_pitch20.csv")),
        ("drop:0:60", include_str!("fixtures/drop_pitch60.csv")),
        ("drop:0:120", include_str!("fixtures/drop_pitch120.csv")),
        ("drop:0:180", include_str!("fixtures/drop_inverted.csv")),
        ("drop:40:20", include_str!("fixtures/drop_combined.csv")),
        ("drop:90:0", include_str!("fixtures/drop_side.csv")),
        (
            "drop:150:20",
            include_str!("fixtures/drop_inverted_combined.csv"),
        ),
    ] {
        let trackers = match scenario {
            "ramp" => vec![nfm_sim::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: -200,
                z: 8000,
                radx: 1000,
                rady: 600,
                radz: 1500,
                xy: 0,
                zy: -15,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            "wall" => vec![nfm_sim::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: 0,
                z: 4000,
                radx: 2000,
                rady: 1000,
                radz: 100,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            _ if scenario.starts_with("rough:") => vec![nfm_sim::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: 250,
                z: 0,
                radx: 100_000,
                rady: 0,
                radz: 100_000,
                xy: 0,
                zy: 0,
                skid: scenario.split(':').nth(1).unwrap().parse().unwrap(),
                damage: 0,
                notwall: false,
            }],
            _ => vec![],
        };
        let spec = if scenario.starts_with("rough:") {
            nfm_sim::car::BUILTIN_SPECS[scenario
                .split(':')
                .nth(2)
                .unwrap()
                .parse::<usize>()
                .unwrap()]
        } else {
            TORNADO
        };
        let mut dynamics = VehicleDynamics::default();
        let mut rng = PhysicsRandom::default();
        let mut body = Body {
            x: -300.0,
            y: 206.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            polygons: vec![].into(),
            max_radius: 220,
            geometry: Geometry {
                keyx: [-65, 65, -65, 65],
                keyz: [55, 55, -147, -147],
                grat: 44,
            },
        };
        dynamics.forca = VehicleDynamics::for_geometry(body.geometry, spec).forca;
        if scenario == "air" {
            body.y = -1000.0;
        }
        if scenario == "rear" {
            body.y = 40.0;
            dynamics.pzy = 45.0;
            dynamics.scy = [80.0; 4];
        }
        if scenario.starts_with("drop:") || scenario.starts_with("landing:") {
            let angles = scenario
                .split(':')
                .skip(1)
                .map(|value| value.parse::<f32>().unwrap())
                .collect::<Vec<_>>();
            body.y = -800.0;
            body.xy = angles[0];
            body.zy = angles[1];
            dynamics.pxy = angles[0];
            dynamics.pzy = angles[1];
            dynamics.scy = [80.0; 4];
        }
        if let Some(kick) = scenario.strip_prefix("kick:") {
            body.x = 0.0;
            dynamics.speed = 200.0;
            dynamics.mtouch = true;
            dynamics.wtouch = true;
            dynamics.scz = [200.0; 4];
            dynamics.scy = [-kick.parse::<f32>().unwrap(); 4];
        }
        for (frame, line) in csv.lines().enumerate() {
            let f: Vec<_> = line.split(',').collect();
            let num = |i: usize| f[i].parse::<i32>().unwrap();
            dynamics.power = 98.0;
            dynamics.drive(
                Input::from_bits(f[0].parse().unwrap()).unwrap(),
                &mut body,
                spec,
                &trackers,
                &mut rng,
            );
            let actual_pose = [body.x, body.y, body.z, body.xz, body.xy, body.zy];
            let expected_pose = [num(1), num(2), num(3), num(4), num(5), num(6)];
            assert!(
                actual_pose
                    .into_iter()
                    .zip(expected_pose)
                    .all(|(actual, expected)| (actual - expected as f32).abs() < 0.001),
                "{scenario} frame {frame}: {actual_pose:?} != {expected_pose:?}"
            );
            assert_eq!(
                dynamics.speed.to_bits(),
                u32::from_str_radix(f[7], 16).unwrap(),
                "{scenario} speed at frame {frame}"
            );
            let actual_physics = [dynamics.pxy, dynamics.pzy, body.wxz];
            let expected_physics = [num(8), num(9), num(12)];
            assert!(
                actual_physics
                    .into_iter()
                    .zip(expected_physics)
                    .all(|(actual, expected)| (actual - expected as f32).abs() < 0.001),
                "{scenario} physics at frame {frame}: {actual_physics:?} != {expected_physics:?}"
            );
            assert_eq!(
                [dynamics.mtouch, dynamics.wtouch],
                [num(10) != 0, num(11) != 0],
                "{scenario} contact at frame {frame}"
            );
            let records_wheels = scenario.starts_with("rough:")
                || scenario.starts_with("landing:")
                || scenario.starts_with("drop:")
                || scenario.starts_with("kick:");
            assert_eq!(
                f.len(),
                if records_wheels { 26 } else { 14 },
                "{scenario} fixture columns at frame {frame}"
            );
            if records_wheels {
                // Java integer targets produce +0 while continuous float
                // targets can produce -0. Compare their physical zero equally;
                // every nonzero wheel velocity must match bit-for-bit.
                let actual = [dynamics.scx, dynamics.scy, dynamics.scz]
                    .into_iter()
                    .flatten()
                    .map(|value| if value == 0.0 { 0 } else { value.to_bits() })
                    .collect::<Vec<_>>();
                let expected = f[14..]
                    .iter()
                    .map(|value| {
                        let bits = u32::from_str_radix(value, 16).unwrap();
                        if f32::from_bits(bits) == 0.0 { 0 } else { bits }
                    })
                    .collect::<Vec<_>>();
                assert_eq!(
                    actual, expected,
                    "{scenario} wheel velocities at frame {frame}"
                );
            }
        }
    }
}
#[test]
fn random_stream_matches_seeded_java_across_reseeds() {
    let mut random = nfm_sim::legacy_physics::PhysicsRandom::default();
    let csv = include_str!("fixtures/random.csv");
    for (draw, line) in csv.lines().enumerate() {
        assert_eq!(
            random.random().to_bits(),
            u32::from_str_radix(line, 16).unwrap(),
            "draw {draw}"
        );
    }
    assert_eq!(csv.lines().count(), 256);
}

#[test]
#[allow(clippy::cast_precision_loss, clippy::too_many_lines)]
fn isolated_movement_branches_match_java_including_random_consumption() {
    use nfm_sim::{
        car::BUILTIN_SPECS,
        legacy_physics::{Body, Geometry, PhysicsRandom, Tracker},
    };
    for line in include_str!("fixtures/branches.csv").lines() {
        let fields = line.split(',').collect::<Vec<_>>();
        let number = |index: usize| fields[index].parse::<i32>().unwrap();
        let scenario = number(0);
        let mut body = Body {
            x: -300.0,
            y: -1000.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry: Geometry {
                keyx: [-65, 65, -65, 65],
                keyz: [55, 55, -147, -147],
                grat: 44,
            },
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut dynamics = VehicleDynamics::default();
        let mut random = PhysicsRandom::default();
        let mut trackers = Vec::new();
        let mut input = Input::NEUTRAL;
        let mut spec = TORNADO;
        match scenario {
            0 => dynamics.scy = [0.0, 0.0, 20.0, 20.0],
            1 => dynamics.scy = [0.0, 20.0, 0.0, 20.0],
            2 => {
                spec = BUILTIN_SPECS[8];
                dynamics.speed = 100.0;
                dynamics.mtouch = true;
                body.xz = 45.0;
            }
            3 => {
                body.y = 0.0;
                dynamics.scy = [80.0; 4];
                dynamics.scz = [200.0; 4];
                trackers.push(Tracker {
                    source_object: None,
                    x: 0,
                    y: 100,
                    z: 0,
                    radx: 1000,
                    rady: 1000,
                    radz: 1000,
                    xy: 0,
                    zy: 0,
                    skid: 0,
                    damage: 0,
                    notwall: false,
                });
            }
            4 => {
                dynamics.pushed = true;
                input = Input::from_bits(Input::HANDBRAKE | Input::UP).unwrap();
            }
            5 => {
                body.y = 200.0;
                dynamics.pzy = 45.0;
                dynamics.cntouch = 10;
            }
            _ => unreachable!(),
        }
        dynamics.drive(input, &mut body, spec, &trackers, &mut random);
        assert_eq!(
            [body.x, body.y, body.z, dynamics.pxy, dynamics.pzy],
            std::array::from_fn(|index| number(index + 1) as f32),
            "scenario {scenario}"
        );
        assert_eq!(
            [
                dynamics.loop_state,
                dynamics.cntouch,
                i32::from(dynamics.mtouch),
                i32::from(dynamics.wtouch)
            ],
            std::array::from_fn(|index| number(index + 6)),
            "scenario {scenario}"
        );
        let actual = [dynamics.scx, dynamics.scy, dynamics.scz]
            .into_iter()
            .flatten()
            .chain([random.random()])
            .map(f32::to_bits)
            .collect::<Vec<_>>();
        let expected = fields[10..]
            .iter()
            .map(|value| u32::from_str_radix(value, 16).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            actual, expected,
            "velocities and next RNG sample, scenario {scenario}"
        );
    }
}
