//! Recovery input is permission to counter wheel momentum, not a guaranteed turn.
#![allow(clippy::float_cmp, reason = "Exact original Java fixture fields")]
use super::*;
use crate::input::Input;

#[test]
fn recovery_with_uneven_wheel_momentum_matches_java_tick_by_tick() {
    let rows = include_str!("../../tests/fixtures/recovery_momentum.csv")
        .lines()
        .skip(1)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 4 * 42);
    for case in rows.as_chunks::<42>().0 {
        let first = case[0].split(',').collect::<Vec<_>>();
        let magnitude = first[0].parse::<f32>().unwrap();
        let direction = first[1].parse::<u8>().unwrap();
        let geometry = crate::car::CarDefinition::tornado().geometry();
        let mut body = Body {
            x: 0.0,
            y: -8000.0,
            z: 0.0,
            xz: 0.0,
            xy: 45.0,
            zy: 0.0,
            wxz: 0.0,
            geometry,
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut dynamics = VehicleDynamics::for_geometry(geometry, TORNADO);
        dynamics.pxy = 45.0;
        dynamics.loop_state = -1;
        dynamics.scy = [-magnitude, magnitude, -magnitude, magnitude];
        let mut random = PhysicsRandom::default();
        let mut integration = Integration::default();
        for row in case {
            let columns = row.split(',').collect::<Vec<_>>();
            let value = |column: usize| columns[column].parse::<f32>().unwrap();
            advance_motion(
                &mut dynamics,
                &mut body,
                Input::from_bits(direction).unwrap(),
                TORNADO,
                &[],
                &mut random,
                &mut MotionStep::new(Step::SOURCE, &mut integration),
            );
            assert_eq!(body.y, value(3), "{row}");
            assert_eq!(dynamics.pxy, value(4), "{row}");
            assert_eq!(body.xy, value(5), "{row}");
            assert_eq!(dynamics.lcomp, value(6), "{row}");
            assert_eq!(dynamics.rcomp, value(7), "{row}");
            assert_eq!(dynamics.pl, columns[8] == "1");
            assert_eq!(dynamics.pr, columns[9] == "1");
            assert!(body.y < 100.0 && !dynamics.wtouch && !dynamics.mtouch);
        }
    }
}
