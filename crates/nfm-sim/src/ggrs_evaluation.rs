//! Executable compatibility spike; GGRS is a dev dependency, not a second runtime.
use crate::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Snapshot},
    roster::PlayerCount,
};
use ggrs::{Config, GgrsRequest, PredictRepeatLast, SessionBuilder};
struct RaceConfig;
impl Config for RaceConfig {
    type Input = Input;
    type InputPredictor = PredictRepeatLast;
    type State = Snapshot;
    type Address = usize;
}
#[test]
fn ggrs_can_restore_and_replay_the_simulation() {
    // Cover arbitrary rosters and pacing without a Bevy version coupling.
    for (players, hz) in [(1, 30), (3, 60), (256, 240)] {
        let definition = RaceDefinition::practice(PlayerCount::new(players).unwrap())
            .with_tick_hz(hz)
            .unwrap();
        let mut actual = Simulation::from_definition(&definition);
        let mut expected = Simulation::from_definition(&definition);
        let mut session = SessionBuilder::<RaceConfig>::new()
            .with_num_players(players)
            .unwrap()
            .with_fps(usize::try_from(hz).unwrap())
            .unwrap()
            .with_check_distance(4)
            .start_synctest_session()
            .unwrap();
        let mut loads = 0;
        for frame in 0..24 {
            let inputs = (0..players)
                .map(|player| {
                    Input::from_bits(if (frame + player) % 7 < 3 {
                        Input::UP | Input::LEFT
                    } else {
                        Input::UP
                    })
                    .unwrap()
                })
                .collect::<Vec<_>>();
            expected.step(&inputs);
            for (player, input) in inputs.into_iter().enumerate() {
                session.add_local_input(player, input).unwrap();
            }
            for request in session.advance_frame().unwrap() {
                match request {
                    GgrsRequest::SaveGameState { cell, frame } => {
                        let state = actual.snapshot();
                        assert_eq!(state.frame, u32::try_from(frame).unwrap());
                        let digest = u128::from(state.digest());
                        cell.save(frame, Some(state), Some(digest));
                    }
                    GgrsRequest::LoadGameState { cell, frame } => {
                        let state = cell.load().unwrap();
                        assert_eq!(state.frame, u32::try_from(frame).unwrap());
                        actual.restore(&state);
                        loads += 1;
                    }
                    GgrsRequest::AdvanceFrame { inputs } => actual.step(
                        inputs
                            .into_iter()
                            .map(|(input, _)| input)
                            .collect::<Vec<_>>(),
                    ),
                }
            }
            assert_eq!(actual.snapshot().digest(), expected.snapshot().digest());
        }
        assert!(loads > 0, "the spike must exercise rollback");
    }
}
