use super::*;
use crate::{
    ai::perception::TrackIndex,
    car::CarDefinition,
    definition::RaceDefinition,
    forecast::MotionSource,
    race::{Simulation, Track},
};

#[test]
fn material_feedback_keeps_the_last_authored_overlap_and_open_boundaries() {
    let make = |radius, y, skid| crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y,
        z: 0,
        radx: radius,
        rady: 200,
        radz: radius,
        xy: 0,
        zy: 0,
        skid,
        damage: 1,
        notwall: true,
    };
    let mut wall = make(1000, 250, 4);
    wall.zy = 90;
    let track = Track {
        trackers: vec![
            make(2000, 250, 1),
            make(500, -1500, 2),
            make(100, 250, 0),
            wall,
        ],
        ..Track::default()
    };
    let index = TrackIndex::new(&track);
    let environment = Environment {
        sweep: index
            .view(&track)
            .ground_sweep([0.0, 44.0, 0.0], 2500.0, 150.0),
        materials: track.trackers.clone(),
        traffic: traffic::Forecast::empty(120),
    };
    for x in [
        -2001.0, -2000.0, -501.0, -500.0, -100.0, -99.0, 0.0, 99.0, 100.0, 500.0, 2000.0,
    ] {
        for z in [-2001.0, -500.0, -100.0, 0.0, 100.0, 500.0, 2000.0] {
            for height in [44.0, 2000.0] {
                // Independent source-order reference: the last containing
                // tracker overwrites previous matches, regardless of height.
                let source_class = track.trackers.iter().fold(1, |skid, t| {
                    if crate::legacy_physics::material_covers(t, [x, -z]) {
                        t.skid
                    } else {
                        skid
                    }
                });
                assert_eq!(
                    crate::legacy_physics::surface_skid(&track.trackers, [x, -z]),
                    source_class
                );
                let expected = crate::ai::perception::grip_scale(source_class);
                assert_eq!(
                    environment.grip_at([x, height, z]).to_bits(),
                    expected.to_bits()
                );
            }
        }
    }
}

#[test]
fn observed_surface_grip_matches_real_lateral_correction() {
    for skid in [None, Some(0), Some(1), Some(2)] {
        let track = Track {
            trackers: skid
                .map(|skid| crate::legacy_physics::Tracker {
                    source_object: None,
                    x: 0,
                    y: 250,
                    z: 0,
                    radx: 100_000,
                    rady: 0,
                    radz: 100_000,
                    xy: 0,
                    zy: 0,
                    skid,
                    damage: 1,
                    notwall: true,
                })
                .into_iter()
                .collect(),
            ..Track::default()
        };
        // Isolate immediate material response before rough kicks change support.
        compare_lateral_material_motion(track, 0.0, 1);
    }
}

#[test]
fn local_prediction_updates_grip_when_crossing_a_material_boundary() {
    let track = Track {
        trackers: vec![crate::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: 250,
            z: 0,
            radx: 100,
            rady: 0,
            radz: 100_000,
            xy: 0,
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: true,
        }],
        ..Track::default()
    };
    assert!(
        compare_lateral_material_motion(track, -125.0, 60) > 0,
        "the motion crosses from soil onto the asphalt patch during prediction"
    );
}

fn compare_lateral_material_motion(track: Track, x: f32, steps: u32) -> usize {
    let def = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let mut sim = Simulation::from_definition(&def);
    sim.step([Input::NEUTRAL]);
    let mut start = sim.snapshot();
    let c = &mut start.cars[0];
    c.body.x = x;
    c.body.y = 206.0;
    c.body.xz = 0.0;
    c.body.wxz = 0.0;
    c.physics.speed = 200.0;
    c.physics.power = 98.0;
    c.physics.scx.fill(100.0);
    c.physics.scy.fill(0.0);
    c.physics.scz.fill(200.0);
    c.physics.txz = 0.0;
    c.physics.mtouch = true;
    c.physics.wtouch = true;
    sim.restore(&start);
    let source = MotionSource {
        body: &start.cars[0].body,
        dynamics: &start.cars[0].physics,
        integration: &start.cars[0].integration,
        random: &start.random,
        timing: sim.motion_timing(),
    };
    let me =
        sim.ai_observations()[0].with_motion(&source.capture(def.track(), def.cars()[0].spec()));
    let index = TrackIndex::new(def.track());
    let ctx = Context {
        planning_lead: 0,
        prediction: Some(source),
        me: &me,
        cars: std::slice::from_ref(&me),
        track: def.track(),
        progress: &start.cars[0].progress,
        race: &start.race,
        index: &index,
        hz: 120,
    };
    let environment = Environment::new(&ctx, 450).unwrap();
    let mut motion = Motion::new(&ctx).unwrap();
    let mut previous = None;
    let mut transitions = 0;
    for _ in 0..steps {
        let surface = environment.grip_at(motion.position);
        if previous.is_some_and(|old| old != surface.to_bits()) {
            transitions += 1;
        }
        previous = Some(surface.to_bits());
        motion.step(&ctx, input(Input::UP), surface);
        sim.step([input(Input::UP)]);
        let actual = sim.snapshot().cars[0].physics.scx.iter().sum::<f32>() / 4.0;
        assert!(
            (motion.velocity[0] - actual).abs() < 0.001,
            "predicted {}, actual {actual}",
            motion.velocity[0]
        );
    }
    transitions
}

#[test]
fn wheel_actuator_estimate_matches_real_steering_and_release_at_each_rate() {
    for hz in [21, 120, 240] {
        let def = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL]);
        let mut start = sim.snapshot();
        let c = &mut start.cars[0];
        c.physics.speed = 200.;
        c.physics.power = 98.;
        c.physics.scz.fill(200.);
        c.physics.mtouch = true;
        c.physics.wtouch = true;
        sim.restore(&start);
        let source = MotionSource {
            body: &start.cars[0].body,
            dynamics: &start.cars[0].physics,
            integration: &start.cars[0].integration,
            random: &start.random,
            timing: sim.motion_timing(),
        };
        let forecast = source.capture(def.track(), def.cars()[0].spec());
        let me = sim.ai_observations()[0].with_motion(&forecast);
        let index = TrackIndex::new(def.track());
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(source),
            me: &me,
            cars: std::slice::from_ref(&me),
            progress: &start.cars[0].progress,
            track: def.track(),
            index: &index,
            hz,
            race: &start.race,
        };
        let mut estimate = Motion::new(&ctx).unwrap();
        assert_heading_matches_direct_rotation(&estimate);
        for steering in [Input::LEFT, 0, Input::RIGHT, 0] {
            for _ in 0..hz / 2 {
                let input = input(Input::UP | steering);
                estimate.step(&ctx, input, 1.);
                assert_heading_matches_direct_rotation(&estimate);
                sim.step([input]);
                assert!((estimate.steering - sim.snapshot().cars[0].body.wxz).abs() < 0.0001);
            }
        }
    }
}

fn assert_heading_matches_direct_rotation(motion: &Motion) {
    let radians = motion.yaw.to_radians();
    assert_eq!(
        motion.yaw_sin_cos.map(f32::to_bits),
        [libm::sinf(radians), libm::cosf(radians)].map(f32::to_bits),
        "the footprint rotation must follow the initial heading, steering and release"
    );
}

#[test]
fn equivalent_half_turn_pose_estimates_motion_in_the_observed_heading_frame() {
    for half_turn in [false, true] {
        let def = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap();
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL]);
        let mut start = sim.snapshot();
        let c = &mut start.cars[0];
        c.body.xz = 0.;
        c.physics.speed = 100.;
        c.physics.power = 98.;
        c.physics.mtouch = true;
        c.physics.wtouch = true;
        if half_turn {
            c.body.xy = 180.;
            c.body.zy = 180.;
            c.physics.pxy = 180.;
            c.physics.pzy = 180.;
        }
        c.physics.scz.fill(if half_turn { -100. } else { 100. });
        sim.restore(&start);
        let source = MotionSource {
            body: &start.cars[0].body,
            dynamics: &start.cars[0].physics,
            integration: &start.cars[0].integration,
            random: &start.random,
            timing: sim.motion_timing(),
        };
        let forecast = source.capture(def.track(), def.cars()[0].spec());
        let me = sim.ai_observations()[0].with_motion(&forecast);
        let index = TrackIndex::new(def.track());
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(source),
            me: &me,
            cars: std::slice::from_ref(&me),
            progress: &start.cars[0].progress,
            track: def.track(),
            index: &index,
            hz: 120,
            race: &start.race,
        };
        let mut estimate = Motion::new(&ctx).unwrap();
        for _ in 0..30 {
            estimate.step(&ctx, Input::from_bits(Input::UP).unwrap(), 1.);
        }
        let direction = if half_turn { 1. } else { -1. };
        assert!(
            estimate.velocity[1] * direction > 100.,
            "pitch inversion must not reverse the canonical heading twice"
        );
    }
}
