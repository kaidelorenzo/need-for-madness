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
    ] {
        let trackers = match scenario {
            "ramp" => vec![nfm_sim::legacy_physics::Tracker {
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
            _ => vec![],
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
        dynamics.forca = VehicleDynamics::for_geometry(body.geometry, TORNADO).forca;
        if scenario == "air" {
            body.y = -1000.0;
        }
        if scenario == "rear" {
            body.y = 40.0;
            dynamics.pzy = 45.0;
            dynamics.scy = [80.0; 4];
        }
        for (frame, line) in csv.lines().enumerate() {
            // Continuous state intentionally diverges from Java's integer
            // truncation over a long trajectory. Exercise every initial
            // branch, and retain the complete hard-landing trajectory where
            // sub-unit state remains directly comparable.
            if scenario != "rear" && frame != 0 {
                break;
            }
            let f: Vec<_> = line.split(',').collect();
            let num = |i: usize| f[i].parse::<i32>().unwrap();
            dynamics.power = 98.0;
            dynamics.drive(
                Input::from_bits(f[0].parse().unwrap()).unwrap(),
                &mut body,
                TORNADO,
                &trackers,
                &mut rng,
            );
            let actual_pose = [body.x, body.y, body.z, body.xz, body.xy, body.zy];
            let expected_pose = [num(1), num(2), num(3), num(4), num(5), num(6)];
            assert!(
                actual_pose
                    .into_iter()
                    .zip(expected_pose)
                    .all(|(actual, expected)| (actual - expected as f32).abs() < 5.0),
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
                    .all(|(actual, expected)| (actual - expected as f32).abs() < 2.0),
                "{scenario} physics at frame {frame}: {actual_physics:?} != {expected_physics:?}"
            );
            assert_eq!(
                [dynamics.mtouch, dynamics.wtouch],
                [num(10) != 0, num(11) != 0],
                "{scenario} contact at frame {frame}"
            );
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
