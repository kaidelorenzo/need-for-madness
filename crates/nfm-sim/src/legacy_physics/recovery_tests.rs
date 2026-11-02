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
        replay(case, -8000.0, usize::MAX);
    }
}

#[test]
fn releasing_balanced_recovery_reverses_rotation_in_original_java_and_rust() {
    let rows = include_str!("../../tests/fixtures/recovery_release.csv")
        .lines()
        .skip(1)
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 2 * 60);
    for case in rows.as_chunks::<60>().0 {
        let states = replay(case, -30_000.0, 42);
        let direction: u8 = case[0].split(',').nth(1).unwrap().parse().unwrap();
        assert!(
            states[34..42].iter().all(|s| s[0] == states[34][0]),
            "stationary while held"
        );
        assert!(
            states[41][1].max(states[41][2]) >= 20.0,
            "held input remains fully active"
        );
        let opposite = if direction == Input::LEFT { 1.0 } else { -1.0 };
        assert!(
            states[41..]
                .array_windows::<2>()
                .any(|[previous, current]| {
                    (current[0] - previous[0]) * opposite > 0.0 && current[1].max(current[2]) > 0.0
                }),
            "release reverses rotation before any source release-counter undershoot"
        );
    }
}

/// Return roll and actuator channels after each actual source update.
fn replay(case: &[&str], initial_y: f32, release_at: usize) -> Vec<[f32; 3]> {
    let first = case[0].split(',').collect::<Vec<_>>();
    let magnitude = first[0].parse::<f32>().unwrap();
    let direction = first[1].parse::<u8>().unwrap();
    let geometry = crate::car::CarDefinition::tornado().geometry();
    let mut body = Body {
        x: 0.0,
        y: initial_y,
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
    let mut states = Vec::with_capacity(case.len());
    for (tick, row) in case.iter().enumerate() {
        let columns = row.split(',').collect::<Vec<_>>();
        let value = |column: usize| columns[column].parse::<f32>().unwrap();
        let bits = if tick < release_at { direction } else { 0 };
        if let Some(input) = columns.get(10) {
            assert_eq!(input.parse::<u8>().unwrap(), bits, "fixture input: {row}");
        }
        advance_motion(
            &mut dynamics,
            &mut body,
            Input::from_bits(bits).unwrap(),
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
        assert_eq!(dynamics.loop_state, -1);
        assert!(body.y < 100.0 && !dynamics.wtouch && !dynamics.mtouch);
        states.push([dynamics.pxy, dynamics.lcomp, dynamics.rcomp]);
    }
    states
}
