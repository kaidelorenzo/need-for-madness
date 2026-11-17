//! One-step physics replays isolate an impact from subsequent AI replanning.
use super::*;
use nfm_sim::race::Snapshot;

fn replay(
    def: &RaceDefinition,
    before: &Snapshot,
    inputs: &[Input],
    omit: Option<usize>,
) -> CarSnapshot {
    let mut track = def.track().clone();
    if let Some(index) = omit {
        track.trackers.remove(index);
    }
    let def = RaceDefinition::new(track, def.cars().to_vec(), def.seed())
        .unwrap()
        .with_tick_hz(def.tick_hz())
        .unwrap()
        .with_experimental_scaling(def.experimental_scaling())
        .with_java_bug_fixes(def.java_bug_fixes())
        .with_scheduled_roughness(def.scheduled_roughness())
        .with_contact_history(def.contact_history());
    // Retain complete physical state and RNG. Replace bots with explicitly
    // recorded inputs so changed geometry cannot change the control decision.
    let initial = Simulation::from_definition(&def).snapshot();
    let mut state = before.clone();
    state.planning = initial.planning;
    for car in &mut state.cars {
        car.ai = None;
    }
    let mut sim = crate::traffic::restored(&def, state);
    sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
        inputs: inputs
            .iter()
            .map(|&input| (input, ggrs::InputStatus::Confirmed))
            .collect(),
    }])
    .unwrap();
    sim.snapshot().cars[1].clone()
}

#[test]
#[ignore = "one-tracker counterfactuals for actual Garden impacts; no AI or physics changes"]
fn report_garden_wall_causes() {
    for hz in [21, 120] {
        for model in ["2000tornados", "leadoxide"] {
            let def = super::maintenance::definition(17, model, hz);
            let mut sim = Simulation::from_definition(&def);
            let mut before = sim.snapshot();
            for tick in 0..hz * 45 {
                sim.step([Input::NEUTRAL]);
                let after = sim.snapshot();
                let damage = after.cars[1].physics.hitmag - before.cars[1].physics.hitmag;
                if damage > 0 {
                    let inputs = sim.last_inputs();
                    let replayed = replay(&def, &before, inputs, None);
                    assert_eq!(
                        replayed.physics, after.cars[1].physics,
                        "identical-input replay hz={hz} model={model} tick={tick}"
                    );
                    assert_eq!(replayed.body, after.cars[1].body);
                    let body = &before.cars[1].body;
                    // Broad inspection window only; every candidate's role is
                    // established by a same-input production-physics replay.
                    let radius = f64::from(body.max_radius) + 1000.0;
                    for (index, tracker) in
                        def.track().trackers.iter().enumerate().filter(|(_, t)| {
                            (t.xy.abs() == 90 || t.zy.abs() == 90)
                                && (f64::from(t.x) - f64::from(body.x)).abs()
                                    < f64::from(t.radx) + radius
                                && (f64::from(t.z) - f64::from(body.z)).abs()
                                    < f64::from(t.radz) + radius
                        })
                    {
                        let without = replay(&def, &before, inputs, Some(index));
                        let remaining = without.physics.hitmag - before.cars[1].physics.hitmag;
                        if remaining != damage {
                            let owners: Vec<_> = def
                                .track()
                                .objects
                                .iter()
                                .enumerate()
                                .filter(|(_, object)| {
                                    object.model.trackers().iter().any(|source| {
                                        nfm_sim::stage::transformed_tracker(
                                            source,
                                            object.position,
                                            object.yaw,
                                        ) == *tracker
                                    })
                                })
                                .map(|(id, object)| (id, object.position, object.yaw))
                                .collect();
                            println!(
                                "WALL_OWNER hz={hz} model={model} tick={tick} tracker={index} objects={owners:?}"
                            );
                            println!(
                                "WALL_CAUSE hz={hz} model={model} tick={tick} input={:?} damage={damage} omit={index} remaining={remaining} tracker={tracker:?} before_pos={:?} before_velocity={:?} objective={:?}",
                                inputs[1],
                                before.cars[1].world_pose().position,
                                nfm_sim::world::velocity(before.cars[1].physics.motion_velocity()),
                                before.cars[1].ai.as_ref().unwrap().objective()
                            );
                        }
                    }
                }
                before = after;
            }
        }
    }
}
