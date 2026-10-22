#![allow(clippy::float_cmp)]

use crate::{
    definition::RaceDefinition,
    input::Input,
    legacy_physics::{
        self, Body, Geometry, Integration, PhysicsRandom, Step, TORNADO, VehicleDynamics,
    },
};

fn simulation(hz: u32) -> super::Simulation {
    super::Simulation::from_definition(
        &RaceDefinition::new(
            super::Track {
                trackers: vec![],
                ..super::Track::default()
            },
            vec![crate::car::CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap(),
    )
}

fn body() -> Body {
    Body {
        x: -300.25,
        y: 206.0,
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
        polygons: vec![].into(),
        max_radius: 220,
    }
}

fn airborne_maneuver(hz: u32, bits: u8) -> ([f32; 3], [f32; 2]) {
    let mut sim = simulation(hz);
    let car = sim.entities[0];
    sim.world
        .get_mut::<crate::components::VehicleBody>(car)
        .unwrap()
        .y = -12_000.0;
    sim.world
        .get_mut::<crate::components::VehiclePhysics>(car)
        .unwrap()
        .scy = [-20.0; 4];
    for tick in 0..hz {
        // `handb` starts the airborne stunt latch. Like the original control,
        // it is a one-shot press: the maneuver continues after release.
        let input = if tick == 0 {
            bits | Input::HANDBRAKE
        } else {
            bits
        };
        sim.step([Input::from_bits(input).unwrap()]);
    }
    let car = &sim.snapshot().cars[0];
    (
        [car.body.x, car.body.y, car.body.z],
        [car.physics.pxy, car.physics.pzy],
    )
}

#[test]
fn continuous_pose_has_no_hidden_fractional_remainder() {
    let mut body = body();
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step { scale: 0.25 }, &mut integration);

    legacy_physics::advance_motion(
        &mut dynamics,
        &mut body,
        Input::from_bits(Input::UP | Input::HANDBRAKE).unwrap(),
        TORNADO,
        &[],
        &[],
        &mut random,
        &mut step,
    );

    assert_ne!(body.x.fract(), 0.0);
    assert!(body.x.is_finite() && body.y.is_finite() && body.z.is_finite());
    assert_eq!(integration.previous_heading, 0.0);
}

#[test]
fn continuous_trigonometry_interpolates_between_source_degrees() {
    assert!(crate::legacy_physics::sin(0.5) > 0.0);
    assert!(crate::legacy_physics::sin(0.5) < crate::legacy_physics::sin(1.0));
}

#[test]
fn handbrake_turning_emits_skid_events_at_arbitrary_rates() {
    for hz in [20, 30, 120] {
        let mut sim = simulation(hz);
        for frame in 0..hz * 8 {
            let handbrake = if frame >= hz * 3 { Input::HANDBRAKE } else { 0 };
            sim.step([Input::from_bits(Input::UP | Input::LEFT | handbrake).unwrap()]);
        }
        let car = &sim.snapshot().cars[0];
        assert!(
            car.physics.skid_events > 0,
            "{hz} Hz handbrake turn produced no skid event (speed {}, skid {}, dcnt {})",
            car.physics.speed,
            car.physics.skid,
            car.physics.dcnt,
        );
    }
}

#[test]
fn ordinary_flat_ground_driving_does_not_generate_hops() {
    for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
        let mut sim = simulation(hz);
        for _ in 0..hz * 10 {
            sim.step([Input::from_bits(Input::UP).unwrap()]);
            let state = sim.snapshot();
            let car = &state.cars[0];
            assert!(
                (car.body.y - 206.0).abs() < 1.0,
                "{hz} Hz flat-ground chassis height changed: {}",
                car.body.y
            );
            assert!(car.physics.wtouch, "{hz} Hz lost flat-ground support");
        }
    }
}

#[test]
fn source_contact_skin_retains_gently_separating_wheels() {
    let mut body = body();
    body.x = 0.0;
    body.y = 203.0;
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    dynamics.scy = [-8.0; 4];
    // Mad.drive adds gravity first: wheels finish at y=246, moving upward at
    // -1. Java's unconditional y>245 contact test still snaps them to y=250.
    dynamics.drive(
        Input::NEUTRAL,
        &mut body,
        TORNADO,
        &[],
        &mut PhysicsRandom::default(),
    );
    assert!(dynamics.wtouch && dynamics.mtouch);
    assert_eq!(body.y, 206.0);
    assert_eq!(dynamics.scy, [-1.0; 4]);
}

#[test]
fn unsupported_wheels_retain_java_velocity_alignment() {
    let mut body = body();
    body.y = -12_000.0;
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    dynamics.scy = [-80.0, 80.0, -80.0, 80.0];
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step::at(120), &mut integration);

    legacy_physics::advance_motion(
        &mut dynamics,
        &mut body,
        Input::NEUTRAL,
        TORNADO,
        &[],
        &[],
        &mut random,
        &mut step,
    );

    // Java's uncompressed-wheel minimum response is one degree per authored
    // update. It applies without contact when vertical velocities differ.
    assert!((dynamics.pxy - Step::at(120).scale).abs() < 0.00001);
    assert_eq!(dynamics.pzy, 0.0);
}

#[test]
fn partial_support_arms_speed_reconciliation_at_every_rate() {
    for hz in [20, 30, 59, 60, 120, 144, 240] {
        let mut body = body();
        body.y = -12_000.0;
        let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
        // Previous contact pass reported some support, but not full support.
        dynamics.wtouch = true;
        dynamics.mtouch = false;
        dynamics.skid = 0;
        let mut integration = Integration::default();
        let mut random = PhysicsRandom::default();
        let mut step = legacy_physics::MotionStep::new(Step::at(hz), &mut integration);
        legacy_physics::advance_motion(
            &mut dynamics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &[],
            &mut random,
            &mut step,
        );
        assert_eq!(
            dynamics.skid, 2,
            "{hz} Hz partial support must arm reconciliation"
        );
    }
}

#[test]
fn partial_contact_transfers_horizontal_traction_without_vertical_grip() {
    for timing in [
        Step::SOURCE,
        Step::at(20),
        Step::at(21),
        Step::at(59),
        Step::at(120),
        Step::at(240),
    ] {
        let run = |supported| {
            let mut body = body();
            body.y = -12_000.0;
            let mut physics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
            physics.speed = 200.0;
            physics.scx = [50.0; 4];
            physics.scz = [100.0; 4];
            physics.scy = [-40.0; 4];
            physics.wtouch = supported;
            physics.mtouch = false;
            let mut integration = Integration::default();
            let mut rng = PhysicsRandom::default();
            legacy_physics::advance_motion(
                &mut physics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                &[],
                &[],
                &mut rng,
                &mut legacy_physics::MotionStep::new(timing, &mut integration),
            );
            (physics, body, integration, rng)
        };
        let (mut partial, mut body, mut integration, mut rng) = run(true);
        let (airborne, _, _, mut airborne_rng) = run(false);
        if timing.scale == 1.0 {
            assert_eq!(partial.scx, airborne.scx, "reference keeps Java's gate");
            assert_eq!(partial.scz, airborne.scz);
        } else {
            assert!(
                partial.scx[0] < airborne.scx[0],
                "contact must correct sliding"
            );
            assert!(
                partial.scz[0] > airborne.scz[0],
                "contact must transfer drive"
            );
        }
        assert_eq!(
            partial.scy, airborne.scy,
            "partial contact must not damp takeoff"
        );
        assert_eq!(
            partial.speed, airborne.speed,
            "partial traction must not add scalar drag"
        );
        assert_eq!(
            rng.random().to_bits(),
            airborne_rng.random().to_bits(),
            "partial traction must not add effect/roughness random draws"
        );
        assert!(!partial.mtouch && !partial.wtouch);
        assert_eq!(partial.skid, 2, "partial contact still arms reconciliation");
        let horizontal = (partial.scx, partial.scz);
        legacy_physics::advance_motion(
            &mut partial,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &[],
            &mut rng,
            &mut legacy_physics::MotionStep::new(timing, &mut integration),
        );
        assert_eq!(
            (partial.scx, partial.scz),
            horizontal,
            "flight must not retain traction"
        );
    }
}

#[test]
fn fixed_speed_ramp_driving_takes_off_across_tick_rates() {
    let mut launches = Vec::new();
    for hz in [20, 21, 30, 59, 120, 144, 240] {
        let definition = RaceDefinition::new(
            super::Track {
                trackers: vec![legacy_physics::Tracker {
                    x: 0,
                    y: -200,
                    z: 8_000,
                    radx: 1_000,
                    rady: 600,
                    radz: 1_500,
                    xy: 0,
                    zy: -15,
                    skid: 0,
                    damage: 0,
                    notwall: false,
                }],
                ..super::Track::default()
            },
            vec![crate::car::CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = super::Simulation::from_definition(&definition);
        let car = sim.entities[0];
        {
            let mut body = sim
                .world
                .get_mut::<crate::components::VehicleBody>(car)
                .unwrap();
            body.x = 0.0;
            body.y = 206.0;
            body.z = 6_000.0;
        }
        {
            let mut physics = sim
                .world
                .get_mut::<crate::components::VehiclePhysics>(car)
                .unwrap();
            physics.speed = 200.0;
            physics.scz = [200.0; 4];
            physics.mtouch = true;
            physics.wtouch = true;
        }
        for _ in 0..hz * 3 {
            sim.step([Input::NEUTRAL]);
            let car = &sim.snapshot().cars[0];
            if car.body.z > 9_500.0 && !car.physics.wtouch {
                assert_ne!(car.physics.loop_state, 2);
                launches.push([
                    car.body.y,
                    car.body.z,
                    car.physics.pzy,
                    car.physics.scy.iter().sum::<f32>() / 4.0,
                    car.physics.scz.iter().sum::<f32>() / 4.0,
                ]);
                break;
            }
        }
    }
    assert_eq!(launches.len(), 7, "every simulation must leave the ramp");
    for launch in launches {
        assert!(launch.into_iter().all(f32::is_finite));
        // The z threshold may be crossed after the apex at a slower forward
        // speed. Require ascent above the ramp center, not upward velocity at
        // this later observation of an already unsupported car.
        assert!(launch[0] < -200.0, "car must climb the ramp: {launch:?}");
        assert!(
            launch[4] > 0.0,
            "car must retain forward motion: {launch:?}"
        );
    }
}

#[test]
fn ordinary_pitched_flight_scales_source_reconstruction_drift() {
    let mut positions = Vec::new();
    for hz in [20, 120] {
        let mut sim = simulation(hz);
        let car = sim.entities[0];
        {
            let mut body = sim
                .world
                .get_mut::<crate::components::VehicleBody>(car)
                .unwrap();
            body.y = -12_000.0;
        }
        {
            let mut physics = sim
                .world
                .get_mut::<crate::components::VehiclePhysics>(car)
                .unwrap();
            physics.pzy = -20.0;
            physics.scy = [-100.0; 4];
            physics.scz = [180.0; 4];
        }
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
        }
        let car = &sim.snapshot().cars[0];
        assert_eq!(car.physics.loop_state, 0);
        positions.push([car.body.x, car.body.y, car.body.z]);
    }
    let [source_rate, high_rate] = positions.as_slice() else {
        unreachable!()
    };
    let error = high_rate
        .iter()
        .zip(source_rate)
        .map(|(high, source)| (high - source).abs())
        .fold(0.0_f32, f32::max);
    assert!(error < 10.0, "one-second flight diverged by {error}");
}

#[test]
fn source_rate_rear_landing_preserves_java_gravity_order() {
    let mut body = body();
    body.y = 40.0;
    let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    dynamics.pzy = 45.0;
    dynamics.scy = [80.0; 4];
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let mut step = legacy_physics::MotionStep::new(Step::SOURCE, &mut integration);

    legacy_physics::advance_motion(
        &mut dynamics,
        &mut body,
        Input::from_bits(Input::UP).unwrap(),
        TORNADO,
        &[],
        &[],
        &mut random,
        &mut step,
    );

    // First row of the Java rear_landing fixture. Continuous pose values are
    // allowed to retain their sub-unit remainder, unlike Java's integer body.
    for (actual, expected) in [body.x, body.y, body.z, body.xz, body.xy, body.zy]
        .into_iter()
        .zip([-300.0, 146.0, 23.0, 0.0, 0.0, 16.0])
    {
        assert!((actual - expected).abs() < 1.0, "{actual} != {expected}");
    }
    assert!((dynamics.pzy - 29.0).abs() < 1.0);
    assert!(dynamics.wtouch);
}

#[test]
fn severe_rear_first_landings_settle_at_arbitrary_rates() {
    for hz in [20, 30, 59, 120, 144, 240] {
        let mut sim = simulation(hz);
        let car = sim.entities[0];
        sim.world
            .get_mut::<crate::components::VehicleBody>(car)
            .unwrap()
            .y = -1000.0;
        let mut physics = sim
            .world
            .get_mut::<crate::components::VehiclePhysics>(car)
            .unwrap();
        physics.pzy = 45.0;
        physics.scy = [80.0; 4];

        let mut first_contact = None;
        let mut first_settled = None;
        for frame in 0..hz * 4 {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            if car.physics.wtouch {
                first_contact.get_or_insert(frame);
            }
            if car.physics.mtouch {
                first_settled.get_or_insert(frame);
            }
        }

        let landed = &sim.snapshot().cars[0];
        let pitch = landed
            .physics
            .pzy
            .rem_euclid(360.0)
            .min((360.0 - landed.physics.pzy.rem_euclid(360.0)).abs());
        let settled_pitch = pitch.min((180.0 - pitch).abs());
        assert!(landed.physics.mtouch, "{hz} Hz car did not settle");
        assert!(
            settled_pitch < 10.0,
            "{hz} Hz car did not settle flat: {pitch} degrees"
        );
        assert!(
            first_settled.unwrap() - first_contact.unwrap() <= hz * 2,
            "{hz} Hz partial landing took too long to settle: {first_contact:?} to {first_settled:?}"
        );
    }
}

#[test]
fn moderate_two_wheel_landing_settles_upright_at_high_rate() {
    let hz = 120;
    let mut sim = simulation(hz);
    let car = sim.entities[0];
    sim.world
        .get_mut::<crate::components::VehicleBody>(car)
        .unwrap()
        .y = -600.0;
    let mut physics = sim
        .world
        .get_mut::<crate::components::VehiclePhysics>(car)
        .unwrap();
    physics.pzy = 20.0;
    physics.scy = [50.0; 4];

    let mut first_contact = None;
    let mut settled = None;
    for frame in 0..hz * 3 {
        sim.step([Input::NEUTRAL]);
        let car = &sim.snapshot().cars[0];
        if car.physics.wtouch {
            first_contact.get_or_insert(frame);
        }
        if car.physics.mtouch {
            settled.get_or_insert(frame);
        }
    }

    let car = &sim.snapshot().cars[0];
    let pitch = car.physics.pzy.rem_euclid(360.0);
    assert!(pitch.min(360.0 - pitch) < 10.0, "settled at {pitch}");
    assert!(car.physics.mtouch);
    assert!(settled.unwrap() - first_contact.unwrap() <= hz);
    assert!(
        car.body.y + car.body.geometry.grat as f32 <= 256.0,
        "settled wheels remained below the ground: {}",
        car.body.y + car.body.geometry.grat as f32
    );
}

#[test]
fn airborne_directional_controls_keep_their_translation_at_high_rates() {
    for bits in [
        Input::LEFT,
        Input::RIGHT,
        Input::UP,
        Input::DOWN,
        Input::UP | Input::DOWN,
    ] {
        let (reference_position, reference_angles) = airborne_maneuver(30, bits);
        let (neutral_position, _) = airborne_maneuver(30, 0);
        let reference_position: [f32; 3] =
            std::array::from_fn(|axis| reference_position[axis] - neutral_position[axis]);
        let hz = 120;
        let (position, attitude) = airborne_maneuver(hz, bits);
        let (neutral_position, _) = airborne_maneuver(hz, 0);
        let control_translation: [f32; 3] =
            std::array::from_fn(|axis| position[axis] - neutral_position[axis]);
        let translation_error = control_translation
            .into_iter()
            .zip(reference_position)
            .map(|(actual, expected)| (actual - expected).abs())
            .fold(0.0_f32, f32::max);
        // Preserve the existing 30-to-120 Hz translation bound. The broader
        // pitch comparison below includes 20 Hz; reconstruction translation
        // retains a separate phase-dependent sampling error.
        assert!(
            translation_error < 20.0,
            "{hz} Hz {bits}: {translation_error}"
        );
        assert!((attitude[0] - reference_angles[0]).abs() < 30.0);
        assert!((attitude[1] - reference_angles[1]).abs() < 30.0);
    }
}

#[test]
fn forward_air_control_rotation_stays_close_across_tick_rates() {
    let (_, reference) = airborne_maneuver(20, Input::UP);
    for hz in [30, 59, 60, 120, 144, 240] {
        let (_, attitude) = airborne_maneuver(hz, Input::UP);
        assert!(
            (attitude[1] - reference[1]).abs() < 0.5,
            "{hz} Hz pitch: {attitude:?}, 20 Hz: {reference:?}"
        );
    }
}

#[test]
fn forward_flip_translation_stays_within_inversion_sampling_error() {
    // The original inversion decision changes the reconstruction offset across
    // the wheel-anchor midpoint. Keep that discrete rule: allow one coarser
    // tick of its origin shift instead of requiring exact path integration.
    let geometry = simulation(20).snapshot().cars[0].body.geometry;
    let anchor_midpoint = geometry.keyz.iter().sum::<i32>() as f32 / 4.0;
    let inversion_shift = 2.0 * anchor_midpoint.abs();
    for (coarse, fine) in [(20, 30), (20, 120), (30, 120), (60, 120), (120, 240)] {
        let (reference, _) = airborne_maneuver(coarse, Input::UP);
        let (actual, _) = airborne_maneuver(fine, Input::UP);
        let error = actual
            .into_iter()
            .zip(reference)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f32>()
            .sqrt();
        let sampling_bound = inversion_shift * Step::at(coarse).scale;
        assert!(
            error < sampling_bound,
            "{coarse}/{fine} Hz flip origin differed by {error} cm; one inversion sample is {sampling_bound} cm"
        );
        // Vertical drift varies smoothly even across an inversion; it should
        // remain close independently of the horizontal origin discontinuity.
        assert!(
            (actual[1] - reference[1]).abs() < 1.0,
            "{coarse}/{fine} Hz flip height: {actual:?} vs {reference:?}"
        );
    }
}

fn ground_impact(step: Step, roll: f32, pitch: f32) -> (f32, f32, bool) {
    let mut body = body();
    body.y = -800.0;
    body.xy = roll;
    body.zy = pitch;
    let mut physics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    physics.pxy = roll;
    physics.pzy = pitch;
    physics.scy = [80.0; 4];
    let mut integration = Integration::default();
    let mut rng = PhysicsRandom::default();
    let mut touched = false;
    let mut up = 0.0_f32;
    let mut first_y = 0.0;
    let mut min_y = f32::INFINITY;
    for _ in 0..1000 {
        legacy_physics::advance_motion(
            &mut physics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &[],
            &mut rng,
            &mut legacy_physics::MotionStep::new(step, &mut integration),
        );
        if physics.wtouch && !touched {
            first_y = body.y;
            touched = true;
        }
        if touched {
            up = up.max(-physics.scy.iter().sum::<f32>() / 4.0);
            min_y = min_y.min(body.y);
        }
    }
    (up, first_y - min_y, physics.mtouch)
}

#[test]
fn single_axis_ground_response_stays_near_java_at_reference_cadence() {
    for (roll, pitch) in [
        (0.0, 0.0),
        (0.0, 20.0),
        (0.0, 60.0),
        (0.0, 120.0),
        (0.0, 180.0),
        (90.0, 0.0),
    ] {
        let reference = ground_impact(Step::SOURCE, roll, pitch);
        for scale in [0.999_999, 1.000_001] {
            let actual = ground_impact(Step { scale }, roll, pitch);
            assert!(
                (actual.0 - reference.0).abs() < 0.1,
                "{roll},{pitch}, {scale}: impulse {actual:?}, Java {reference:?}"
            );
            assert!(
                (actual.1 - reference.1).abs() < 5.0,
                "{roll},{pitch}, {scale}: rebound {actual:?}, Java {reference:?}"
            );
            assert!(actual.2);
        }
    }
}

#[test]
fn combined_ground_response_exposes_remaining_java_difference() {
    // These are known discrepancies, not parity tolerances. Keep them visible
    // until continuous-pose contact timing has been traced against Java.
    // The independent Java drop traces separately check every source update.
    for (roll, pitch, source, configured) in [
        (40.0, 20.0, [65.257_69, 151.0], [56.121_14, 109.967_01]),
        (150.0, 20.0, [56.672_554, 228.0], [56.868_6, 229.250_81]),
    ] {
        let reference = ground_impact(Step::SOURCE, roll, pitch);
        let actual = ground_impact(Step { scale: 0.999_999 }, roll, pitch);
        for (value, recorded) in [reference.0, reference.1]
            .into_iter()
            .zip(source)
            .chain([actual.0, actual.1].into_iter().zip(configured))
        {
            assert!(
                (value - recorded).abs() < 0.01,
                "{roll},{pitch}: {reference:?}, {actual:?}"
            );
        }
        let adjacent = ground_impact(Step { scale: 1.000_001 }, roll, pitch);
        assert!((actual.0 - adjacent.0).abs() < 0.01);
        assert!((actual.1 - adjacent.1).abs() < 0.01);
        assert!(reference.2 && actual.2 && adjacent.2);
    }
}

#[test]
fn steep_ground_landings_do_not_gain_excess_rebound_at_20hz() {
    for pitch in [60.0, 120.0] {
        let reference = ground_impact(Step::SOURCE, 0.0, pitch);
        let actual = ground_impact(Step::at(20), 0.0, pitch);
        assert!(
            actual.1 < reference.1 * 1.6,
            "pitch={pitch}: 20 Hz {actual:?}, Java step {reference:?}"
        );
        assert!(actual.2);
    }
    assert!(
        ground_impact(Step::at(120), 90.0, 0.0).2,
        "a side landing must settle instead of remaining balanced on its edge"
    );
}

#[test]
fn ramp_compression_alignment_stays_continuous_at_the_source_timestep() {
    // A nearly identical elapsed interval must not select a different ramp
    // constraint solver. Exercise both tracker rotation axes with partial support.
    for (xy, zy) in [(0, -15), (15, 0), (0, -30), (30, 0)] {
        let tracker = legacy_physics::Tracker {
            x: 0,
            y: -200,
            z: 8_000,
            radx: 1_000,
            rady: 600,
            radz: 1_500,
            xy,
            zy,
            skid: 0,
            damage: 0,
            notwall: false,
        };
        let mut angles = Vec::new();
        for scale in [1.0, 0.999_999] {
            let mut body = body();
            body.x = 0.0;
            body.y = -244.0;
            body.z = 8_000.0;
            let mut dynamics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
            dynamics.mtouch = true;
            dynamics.wtouch = true;
            let mut integration = Integration::default();
            let mut random = PhysicsRandom::default();
            legacy_physics::advance_motion(
                &mut dynamics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                std::slice::from_ref(&tracker),
                &[],
                &mut random,
                &mut legacy_physics::MotionStep::new(Step { scale }, &mut integration),
            );
            angles.push([dynamics.pxy, dynamics.pzy]);
        }
        assert!(angles[0].iter().any(|angle| angle.abs() > 1.0));
        for axis in 0..2 {
            assert!(
                (angles[0][axis] - angles[1][axis]).abs() < 0.001,
                "tracker {xy}/{zy}: source {:?}, adapted {:?}",
                angles[0],
                angles[1]
            );
        }
    }
}
