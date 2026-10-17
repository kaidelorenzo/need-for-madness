//! Boundary coverage for the production GGRS request adapter.
use crate::{
    definition::RaceDefinition, input::Input, race::Simulation, rollback::SyncTest,
    roster::PlayerCount,
};
#[test]
fn ggrs_can_restore_and_replay_the_simulation() {
    for (players, hz) in [(1, 30), (3, 60), (256, 240)] {
        let definition = RaceDefinition::practice(PlayerCount::new(players).unwrap())
            .with_tick_hz(hz)
            .unwrap();
        let mut actual = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        let mut expected = Simulation::from_definition(&definition);
        for frame in 0..24 {
            let inputs = (0..players)
                .map(|id| Input::from_bits(if (frame + id) % 7 < 3 { 5 } else { 1 }).unwrap())
                .collect::<Vec<_>>();
            expected.step(&inputs);
            actual.step(inputs).unwrap();
            assert_eq!(actual.snapshot(), expected.snapshot(), "frame {frame}");
        }
        assert!(actual.state.rollbacks > 0);
    }
}
