use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::{RollbackError, SyncTest},
    roster::{MAX_PLAYERS, PlayerCount},
};
fn input(bits: u8) -> Input {
    Input::from_bits(bits).unwrap()
}
#[test]
fn runtime_rosters_size_every_state_and_schedule_all_players() {
    assert!(PlayerCount::new(0).is_err());
    assert!(PlayerCount::new(MAX_PLAYERS + 1).is_err());
    for count in [1, 3, 8, 16, MAX_PLAYERS] {
        let mut sim = Simulation::with_players(Track::default(), PlayerCount::new(count).unwrap());
        sim.step(vec![Input::NEUTRAL; count]);
        let state = sim.snapshot();
        assert_eq!(state.cars.len(), count);
        for (id, car) in state.cars.iter().enumerate() {
            assert_eq!(usize::from(car.id.0), id);
            assert_eq!(car.physics.dominate.len(), count);
            assert_eq!(car.physics.caught.len(), count);
        }
    }
}
#[test]
fn three_cars_restore_and_replay_with_ggrs() {
    let count = PlayerCount::new(3).unwrap();
    let mut expected = Simulation::with_players(Track::default(), count);
    let mut session = SyncTest::new(Simulation::with_players(Track::default(), count)).unwrap();
    for frame in 0..80 {
        let inputs = [input(1), input(if frame < 40 { 5 } else { 1 }), input(9)];
        expected.step(inputs);
        session.step(inputs).unwrap();
        assert_eq!(session.snapshot(), expected.snapshot());
    }
    assert!(session.state.rollbacks > 0);
}
#[test]
fn malformed_rosters_do_not_mutate_the_session() {
    let mut session = SyncTest::new(Simulation::with_players(
        Track::default(),
        PlayerCount::new(4).unwrap(),
    ))
    .unwrap();
    let before = session.snapshot();
    assert!(matches!(
        session.step(vec![input(1); 3]),
        Err(RollbackError::InvalidRoster)
    ));
    assert_eq!(session.snapshot(), before);
}
