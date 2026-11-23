use super::*;
use crate::{
    ai::{config::Driving, perception::TrackIndex},
    definition::RaceDefinition,
    input::Input,
    race::Simulation,
};

#[test]
fn passing_space_includes_the_car_being_passed_and_allows_separating_overlap() {
    let definition = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut cars = sim.ai_observations().to_vec();
    cars[0].position = [0.0; 3];
    cars[0].velocity = [0.0, 0.0, 100.0];
    cars[1].position = [0.0, 0.0, 700.0];
    cars[1].velocity = [0.0; 3];
    let config = Traffic::default();
    let track = definition.track();
    let index = TrackIndex::new(track);
    let race = crate::rules::RaceState::default();
    let goal = DriveGoal {
        kind: GoalKind::Race,
        target: [0, 0, 5000],
        approach: None,
        next: None,
        speed_limit: None,
    };
    for overlapping in [false, true] {
        if overlapping {
            cars[1].position[2] = 200.0;
        }
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track,
            cars: &cars,
            me: &cars[0],
            hz: 120,
            index: &index,
            race: &race,
        };
        let mut plan = Plan::new(&ctx, &Driving::default(), goal);
        plan.speed = 100.0;
        assert!(
            !passing_lane_clear(&ctx, goal, &config, &plan, [100, 700], None),
            "cutting through the primary conflict is not a passing lane"
        );
        let target = if overlapping { [700, 0] } else { [700, 700] };
        assert!(
            passing_lane_clear(&ctx, goal, &config, &plan, target, None),
            "separating from an existing overlap must remain possible"
        );
    }
}

#[test]
fn resource_departures_wait_for_parallel_traffic_before_crossing_its_lane() {
    let def = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
    let mut sim = Simulation::from_definition(&def);
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut cars = sim.ai_observations().to_vec();
    cars[0].position = [0.0; 3];
    cars[0].pose.yaw = 0.0;
    cars[0].route.as_mut().unwrap().tangent = [0.0, 0.0, -1.0];
    cars[1].position = [-200.0, 0.0, 0.0];
    cars[1].pose.yaw = 0.0;
    let index = TrackIndex::new(def.track());
    for kind in [GoalKind::Repair(0), GoalKind::Power(0)] {
        let goal = DriveGoal {
            kind,
            approach: Some([0, 0, 0]),
            target: [-5000, 0, -2000],
            next: None,
            speed_limit: None,
        };
        for beside in [true, false] {
            cars[1].position[2] = if beside { 0.0 } else { -2000.0 };
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                progress: &snapshot.cars[0].progress,
                track: def.track(),
                cars: &cars,
                me: &cars[0],
                hz: 120,
                index: &index,
                race: &snapshot.race,
            };
            let plan = Plan::new(&ctx, &Driving::default(), goal);
            let held = parallel_lane(&ctx, goal, &Traffic::default(), &plan);
            assert_eq!(
                held.is_some(),
                beside,
                "hold only while the adjacent car blocks departure"
            );
            if let Some([x, _]) = held {
                assert_eq!(x, 0);
            }
        }
    }
}

#[test]
fn linear_path_screen_includes_traffic_from_behind() {
    let def = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
    let mut sim = Simulation::from_definition(&def);
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let observed = sim.ai_observations().to_vec();
    let index = TrackIndex::new(def.track());
    for hz in [21, 120] {
        for crossing in [true, false] {
            let mut cars = observed.clone();
            cars[0].position = [0.0; 3];
            cars[0].pose.yaw = 0.0;
            cars[0].velocity = [0.0, 0.0, -100.0];
            cars[0].route.as_mut().unwrap().tangent = [0.0, 0.0, -1.0];
            // Behind the static alongside window, but on the proposed crossing.
            cars[1].position = [-600.0, 0.0, 400.0];
            cars[1].pose.yaw = 0.0;
            cars[1].velocity = [0.0, 0.0, if crossing { -100.0 } else { 100.0 }];
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                progress: &snapshot.cars[0].progress,
                track: def.track(),
                cars: &cars,
                me: &cars[0],
                hz,
                index: &index,
                race: &snapshot.race,
            };
            let goal = DriveGoal {
                kind: GoalKind::Repair(0),
                approach: Some([0, 0, 0]),
                target: [-5000, 0, -2000],
                next: None,
                speed_limit: None,
            };
            let mut plan = Plan::new(&ctx, &Driving::default(), goal);
            plan.speed = 100.0;
            let config = Traffic::default();
            assert_eq!(
                passing_lane_clear(&ctx, goal, &config, &plan, plan.target, None),
                !crossing,
                "the existing motion screen identifies the crossing"
            );
            assert!(passing_lane_clear(
                &ctx,
                goal,
                &config,
                &plan,
                [0, -5000],
                None
            ));
        }
    }
}

#[test]
fn a_strong_crossing_car_is_a_threat_before_it_enters_the_lane() {
    let definition = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut cars = sim.ai_observations().to_vec();
    cars[0].position = [0.0; 3];
    cars[0].velocity = [0.0, 0.0, 150.0];
    cars[0].damage = 60;
    cars[1].position = [900.0, 0.0, 1000.0];
    let track = definition.track();
    let index = TrackIndex::new(track);
    let goal = DriveGoal {
        kind: GoalKind::Race,
        target: [0, 0, 5000],
        approach: None,
        next: None,
        speed_limit: None,
    };
    for (lateral, threatens) in [(-135.0, true), (135.0, false)] {
        cars[1].velocity = [lateral, 0.0, 0.0];
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track,
            cars: &cars,
            me: &cars[0],
            hz: 120,
            index: &index,
            race: &snapshot.race,
        };
        let mut plan = Plan::new(&ctx, &Driving::default(), goal);
        apply(&ctx, goal, &Traffic::default(), &mut plan);
        assert_eq!(plan.traffic.is_some() || plan.speed <= 0.0, threatens);
        if !threatens {
            assert_eq!(plan.target, [0, 5000]);
        }
    }
}

#[test]
fn crowded_ramp_approach_keeps_a_supported_side_lane() {
    let definition = RaceDefinition::practice(crate::roster::PlayerCount::new(2).unwrap());
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut cars = sim.ai_observations().to_vec();
    let track = crate::race::Track {
        trackers: vec![crate::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: -39,
            z: 0,
            radx: 500,
            rady: 1000,
            radz: 500,
            xy: 0,
            zy: -30,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        ..Default::default()
    };
    let index = TrackIndex::new(&track);
    let goal = DriveGoal {
        kind: GoalKind::Race,
        target: [0, 0, -2000],
        approach: Some([0, 0, 2500]),
        next: None,
        speed_limit: None,
    };
    cars[0].pose.yaw = 0.0;
    cars[1].pose.yaw = 0.0;
    cars[0].speed = 120.0;
    cars[1].speed = 120.0;
    for (x, other_z, held) in [
        (300.0, 700.0, true),
        (495.0, 700.0, false),
        (300.0, 1900.0, false),
    ] {
        cars[0].position = [x, cars[0].wheel_offset, 1300.0];
        cars[1].position = [0.0, cars[0].wheel_offset, other_z];
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track: &track,
            cars: &cars,
            me: &cars[0],
            hz: 120,
            index: &index,
            race: &snapshot.race,
        };
        let plan = Plan::new(&ctx, &Driving::default(), goal);
        let lane = parallel_lane(&ctx, goal, &Traffic::default(), &plan);
        assert_eq!(
            lane.map(|point| point[0]),
            held.then_some(300),
            "x={x}, traffic z={other_z}"
        );
    }
}
