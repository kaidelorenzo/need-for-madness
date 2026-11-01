//! Physical stabilization and source-shaped body smoothing are separate operations.
use super::*;
use crate::input::Input;

fn seed(axis: usize, physical: f32, visual: f32) -> (Body, VehicleDynamics) {
    let mut body = Body {
        x: 0.0,
        y: 300.0,
        z: 0.0,
        xz: 0.0,
        xy: 0.0,
        zy: 0.0,
        wxz: 0.0,
        geometry: crate::car::CarDefinition::tornado().geometry(),
        polygons: Vec::new().into(),
        max_radius: 220,
    };
    let mut physics = VehicleDynamics {
        scy: [20.0; 4],
        mtouch: false,
        wtouch: false,
        ..VehicleDynamics::default()
    };
    if axis == 0 {
        physics.pxy = physical;
        body.xy = visual;
    } else {
        physics.pzy = physical;
        body.zy = visual;
    }
    (body, physics)
}

fn step(body: &mut Body, physics: &mut VehicleDynamics, timing: Step, state: &mut Integration) {
    advance_motion(
        physics,
        body,
        Input::NEUTRAL,
        TORNADO,
        &[],
        &mut PhysicsRandom::default(),
        &mut MotionStep::new(timing, state),
    );
}

#[test]
fn source_ground_snap_including_its_visual_reset_matches_java() {
    for line in include_str!("../../tests/fixtures/ground_snap.csv")
        .lines()
        .skip(1)
    {
        let cells: Vec<_> = line.split(',').collect();
        assert_eq!(cells.len(), 10);
        assert_eq!(cells[5], "1");
        let axis: usize = cells[0].parse().unwrap();
        let number = |i: usize| cells[i].parse::<f32>().unwrap();
        let (mut body, mut physics) = seed(axis, number(1), number(2));
        step(
            &mut body,
            &mut physics,
            Step::SOURCE,
            &mut Integration::default(),
        );
        assert_eq!([physics.pxy, physics.pzy][axis], number(3));
        assert_eq!([body.xy, body.zy][axis], number(4));
        assert!(physics.mtouch && physics.wtouch);
        for (i, value) in physics.scy.into_iter().enumerate() {
            assert_eq!(value, number(i + 6));
        }
    }
}

#[test]
fn body_following_keeps_the_java_per_update_correction_at_every_rate() {
    for line in include_str!("../../tests/fixtures/body_follow.csv")
        .lines()
        .skip(1)
    {
        let cells: Vec<_> = line.split(',').collect();
        let axis: usize = cells[0].parse().unwrap();
        let target: f32 = cells[1].parse().unwrap();
        let visual: f32 = cells[2].parse().unwrap();
        let java: f32 = cells[3].parse().unwrap();
        let (mut body, mut physics) = seed(axis, target, visual);
        body.y = -10_000.0;
        physics.scy.fill(0.0);
        step(
            &mut body,
            &mut physics,
            Step::SOURCE,
            &mut Integration::default(),
        );
        assert_eq!([body.xy, body.zy][axis], java);
        for hz in [20, 21, 60, 120, 240] {
            let (mut body, mut physics) = seed(axis, target, visual);
            body.y = -10_000.0;
            physics.scy.fill(0.0);
            step(
                &mut body,
                &mut physics,
                Step::at(hz)
                    .with_experimental_scaling(true)
                    .with_java_bug_fixes(true),
                &mut Integration::default(),
            );
            // Fractional angles retain the source correction before its
            // integer rounding. The odd-error cases differ by half a degree.
            assert!(
                ([body.xy, body.zy][axis] - java).abs() <= 0.5,
                "{hz} Hz axis={axis} target={target} visual={visual}: source smoothing was turned into an elapsed-time delay"
            );
        }
    }
}

#[test]
fn bug_fixed_ground_snap_uses_the_step_follower_without_changing_the_physical_target() {
    for line in include_str!("../../tests/fixtures/ground_snap.csv")
        .lines()
        .skip(1)
    {
        let cells: Vec<_> = line.split(',').collect();
        let axis: usize = cells[0].parse().unwrap();
        let physical: f32 = cells[1].parse().unwrap();
        let visual: f32 = cells[2].parse().unwrap();
        let target: f32 = cells[3].parse().unwrap();
        for timing in
            std::iter::once(Step::SOURCE).chain([20, 21, 59, 60, 120, 144, 240].map(Step::at))
        {
            for fixes in [false, true] {
                let timing = timing
                    .with_experimental_scaling(true)
                    .with_java_bug_fixes(fixes);
                let (mut body, mut physics) = seed(axis, physical, visual);
                step(&mut body, &mut physics, timing, &mut Integration::default());
                assert_eq!([physics.pxy, physics.pzy][axis], target);
                assert!(physics.mtouch && physics.wtouch);
                let expected = if fixes {
                    chassis::follow_orientation(visual, target)
                } else {
                    target
                };
                assert_eq!(
                    [body.xy, body.zy][axis],
                    expected,
                    "axis={axis} physical={physical} visual={visual} h={} fixes={fixes}: contact bypassed its visual follower",
                    timing.authored_dt
                );
            }
        }
    }
}

#[test]
#[expect(
    clippy::cast_precision_loss,
    reason = "The fixture's authored ground offset is exactly representable"
)]
fn experimental_body_following_continues_at_rest_with_full_support() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        let timing = Step::at(hz)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true);
        let (mut body, mut physics) = seed(1, 0.0, 89.0);
        body.y = 250.0 - body.geometry.grat as f32;
        physics.scy = [0.0; 4];
        physics.mtouch = true;
        physics.wtouch = true;
        let mut state = Integration::default();
        let expected_first = chassis::follow_orientation(89.0, 0.0);
        step(&mut body, &mut physics, timing, &mut state);
        assert_eq!(body.zy, expected_first);
        let mut previous = body.zy.abs();
        for _ in 1..hz {
            step(&mut body, &mut physics, timing, &mut state);
            assert!(physics.mtouch && physics.wtouch);
            assert_eq!(physics.pzy, 0.0);
            assert!(body.zy.abs() <= previous);
            previous = body.zy.abs();
        }
        assert_eq!(
            body.zy, 0.0,
            "{hz} Hz: stationary model never reached its physical target"
        );
    }
}
