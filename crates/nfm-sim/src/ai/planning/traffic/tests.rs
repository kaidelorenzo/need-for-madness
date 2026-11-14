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
