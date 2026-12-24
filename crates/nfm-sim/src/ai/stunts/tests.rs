use super::*;
use crate::{
    ai::perception::TrackIndex,
    race::{Progress, Simulation, Track},
};

#[test]
fn installing_a_stunt_preserves_its_lift_and_control_window() {
    let mut sim = Simulation::default();
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut me = sim.ai_observations()[0].clone();
    me.position = [0.0, 1000.0, 0.0];
    me.attitude = [0.0; 2];
    me.air_control = [0.0; 4];
    me.contact.wheel_support = false;
    me.contact.settling_support = false;
    me.aerial_control = crate::air_control::AerialControl::Trick;
    let track = Track {
        trackers: vec![],
        ..Track::default()
    };
    let index = TrackIndex::new(&track);
    let progress = Progress::default();
    let ctx = Context {
        planning_lead: 0,
        prediction: None,
        me: &me,
        cars: std::slice::from_ref(&me),
        track: &track,
        index: &index,
        progress: &progress,
        race: &snapshot.race,
        hz: 120,
    };
    let config = Stunts::default();
    for lift in [false, true] {
        let source = StuntMemory::default();
        let mut planned = source.clone();
        planned.begin(&ctx, &config, Maneuver::RollLeft, 700);
        planned.lift = lift;
        let mut applied = source.clone();
        applied.install_plan(&ctx, &config, &source, &planned);
        assert_eq!(applied.remaining, planned.remaining);
        assert_eq!(applied.target_angle, planned.target_angle);
        let expected = planned.control_inner(&ctx, &config, None).unwrap();
        let actual = applied.control_inner(&ctx, &config, None).unwrap();
        assert_eq!(
            actual, expected,
            "the installed plan must issue the planned controls"
        );
        assert!(actual.pressed(Input::HANDBRAKE));
        assert_ne!(actual.bits() & (Input::LEFT | Input::RIGHT), 0);
        assert_eq!(actual.pressed(Input::UP), lift);
        assert_eq!(actual.pressed(Input::DOWN), lift);
    }
}

#[test]
fn airborne_navigation_does_not_boost_past_a_required_checkpoint() {
    use crate::{
        ai::GoalKind,
        race::{Axis, Checkpoint, PlayerId},
    };
    let mut sim = Simulation::default();
    sim.step([Input::NEUTRAL; 2]);
    let state = sim.snapshot();
    let mut me = sim.ai_observations()[0].clone();
    me.position = [0.0, 700.0, 0.0];
    me.velocity = [0.0, 0.0, -100.0];
    me.attitude = [0.0; 2];
    me.air_control = [0.0; 4];
    me.pose.yaw = 0.0;
    me.handling.airc = 80;
    let track = Track {
        checkpoints: vec![Checkpoint {
            x: 0,
            y: 250,
            z: 500,
            axis: Axis::Z,
        }],
        trackers: vec![],
        ..Track::default()
    };
    let index = TrackIndex::new(&track);
    let progress = Progress::default();
    let ctx = Context {
        planning_lead: 0,
        prediction: None,
        me: &me,
        cars: &[],
        track: &track,
        index: &index,
        progress: &progress,
        race: &state.race,
        hz: 120,
    };
    let landing = ctx.geometry().landing(&me);
    assert!(landing.is_some());
    let config = Stunts::default();
    let choose = |kind| {
        navigation::assist(
            &ctx,
            &config,
            Some(DriveGoal {
                approach: None,
                target: [0, 44, -5000],
                next: None,
                speed_limit: None,
                kind,
            }),
            landing,
            input(Input::HANDBRAKE),
        )
    };
    let unrestricted = choose(GoalKind::Combat(PlayerId(0)));
    assert!(unrestricted.pressed(Input::UP) && unrestricted.pressed(Input::DOWN));
    let constrained = choose(GoalKind::Power(0));
    assert!(
        !(constrained.pressed(Input::UP) && constrained.pressed(Input::DOWN)),
        "the faster flight must not overfly the opening"
    );
    assert!(
        constrained.pressed(Input::UP),
        "retain the useful forward-only correction"
    );
}

#[test]
fn airborne_assist_does_not_boost_straight_past_a_bend() {
    let mut sim = Simulation::default();
    sim.step([Input::NEUTRAL; 2]);
    let state = sim.snapshot();
    let mut me = sim.ai_observations()[0].clone();
    me.position = [0.0, 700.0, 0.0];
    me.velocity = [0.0, 0.0, -100.0];
    me.attitude = [0.0; 2];
    me.air_control = [0.0; 4];
    me.pose.yaw = 0.0;
    me.handling.airc = 80;
    let choose = |bend| {
        let track = crate::ai::corner_tests::right_angle(bend);
        let index = TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &me,
            cars: &[],
            track: &track,
            index: &index,
            progress: &Progress::default(),
            hz: 120,
            race: &state.race,
        };
        let goal = crate::ai::navigation::goal(&ctx, &crate::ai::config::Racing::default());
        navigation::assist(
            &ctx,
            &Stunts::default(),
            Some(goal),
            ctx.geometry().landing(&me),
            input(Input::HANDBRAKE),
        )
    };
    let boost = Input::UP | Input::DOWN;
    assert_eq!(choose(10000).bits() & boost, boost);
    assert_ne!(choose(1600).bits() & boost, boost);
}
