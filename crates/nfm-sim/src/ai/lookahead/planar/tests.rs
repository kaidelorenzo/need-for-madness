use super::*;
use crate::{
    ai::perception::TrackIndex,
    car::CarDefinition,
    definition::RaceDefinition,
    forecast::MotionSource,
    race::{Simulation, Track},
};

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
        let h = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
        for steering in [Input::LEFT, 0, Input::RIGHT, 0] {
            for _ in 0..hz / 2 {
                let input = input(Input::UP | steering);
                estimate.step(&ctx, input, h, 1.);
                sim.step([input]);
                assert!((estimate.steering - sim.snapshot().cars[0].body.wxz).abs() < 0.0001);
            }
        }
    }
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
            estimate.step(
                &ctx,
                Input::from_bits(Input::UP).unwrap(),
                crate::race::LEGACY_UPDATES_PER_SECOND / 120.,
                1.,
            );
        }
        let direction = if half_turn { 1. } else { -1. };
        assert!(
            estimate.velocity[1] * direction > 100.,
            "pitch inversion must not reverse the canonical heading twice"
        );
    }
}
