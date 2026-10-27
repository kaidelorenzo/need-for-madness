//! First-impact grouping from the independently executed Java angle/phase sweep.
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
use super::{chassis::rot, *};
use crate::input::Input;

fn angular_change(a: f32, b: f32) -> f32 {
    ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs()
}

#[test]
fn first_impact_grouping_and_retained_orientation_match_java() {
    let geometry = Geometry {
        keyx: [-65, 65, -65, 65],
        keyz: [55, 55, -147, -147],
        grat: 44,
    };
    let mut cases = 0;
    for line in include_str!("../../tests/fixtures/landing_contact_sweep.csv")
        .lines()
        .skip(1)
    {
        let values: Vec<_> = line.split(',').collect();
        let number = |index: usize| values[index].parse::<f32>().unwrap();
        assert_eq!(values.len(), 9);
        let (roll, pitch, speed, samples) = (
            number(0),
            number(1),
            number(2),
            values[4].parse::<u32>().unwrap(),
        );
        let inverted = (roll > 90.0 && roll < 270.0) != (pitch > 90.0 && pitch < 270.0);
        let grat = if inverted {
            TORNADO.flipy
        } else {
            geometry.grat
        };
        let mut x = geometry.keyx.map(|v| v as f32);
        let mut y = [grat as f32; 4];
        let mut z = geometry.keyz.map(|v| v as f32);
        rot(&mut x, &mut y, 0.0, 0.0, roll);
        rot(&mut y, &mut z, 0.0, 0.0, pitch);
        let low = y.into_iter().fold(f32::INFINITY, f32::min);
        let high = y.into_iter().fold(f32::NEG_INFINITY, f32::max);
        assert!((high - low - number(3)).abs() < 0.001);
        let mut whole = 0;
        let mut max_rotation = 0.0_f32;
        let mut whole_rotation = 0.0_f32;
        for phase in 0..samples {
            let gap = 1 + ((speed - 2.0) * (phase as f32 + 0.5) / samples as f32) as i32;
            let mut body = Body {
                x: 0.0,
                y: (245.0 - high).floor() - gap as f32,
                z: 0.0,
                xz: 0.0,
                xy: roll,
                zy: pitch,
                wxz: 0.0,
                geometry,
                polygons: vec![].into(),
                max_radius: 220,
            };
            let mut dynamics = VehicleDynamics {
                pxy: roll,
                pzy: pitch,
                scy: [speed - 7.0; 4],
                ..Default::default()
            };
            dynamics.drive(
                Input::NEUTRAL,
                &mut body,
                TORNADO,
                &[],
                &mut PhysicsRandom::default(),
            );
            let rotation =
                angular_change(dynamics.pxy, roll).max(angular_change(dynamics.pzy, pitch));
            max_rotation = max_rotation.max(rotation);
            if dynamics.scy.into_iter().all(|v| v < 0.0) {
                whole += 1;
                whole_rotation = whole_rotation.max(rotation);
                assert!(
                    dynamics
                        .scy
                        .into_iter()
                        .all(|v| v.to_bits() == dynamics.scy[0].to_bits())
                );
                assert_eq!(angular_change(body.xy, roll), 0.0, "{line} phase={phase}");
                assert_eq!(angular_change(body.zy, pitch), 0.0, "{line} phase={phase}");
            }
            cases += 1;
        }
        assert_eq!(whole, values[5].parse::<u32>().unwrap(), "{line}");
        assert_eq!(samples - whole, values[6].parse::<u32>().unwrap(), "{line}");
        assert_eq!(max_rotation, number(7), "{line}");
        assert_eq!(whole_rotation, number(8), "{line}");
    }
    assert_eq!(cases, 9_728);
}
