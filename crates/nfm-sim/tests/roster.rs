use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::{RollbackError, Session},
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
fn three_peers_receive_hints_then_correct_them_with_authority() {
    let count = PlayerCount::new(3).unwrap();
    let mut expected = Simulation::with_players(Track::default(), count);
    let mut session = Session::new(Simulation::with_players(Track::default(), count), 0);
    for frame in 0..80 {
        expected.step([input(1), input(5), input(9)]);
        session.advance(input(1)).unwrap();
        // Out-of-order direct observations must replay their effects without
        // declaring anything authoritative, even when every peer has submitted.
        if frame >= 3 {
            session.observe_remote(2, frame - 3, input(9)).unwrap();
            session.observe_remote(1, frame - 3, input(5)).unwrap();
        }
    }
    session.observe_remote(1, 79, input(5)).unwrap();
    session.observe_remote(2, 79, input(9)).unwrap();
    assert_eq!(session.confirmed_through(), None);
    assert_eq!(session.snapshot(), expected.snapshot());
    // The authority's chosen input wins over both the local prediction and a
    // previously observed peer proposal, for every subsequent replay frame.
    let mut authoritative = Simulation::with_players(Track::default(), count);
    for frame in 0..80 {
        let inputs = vec![input(1), input(if frame < 40 { 5 } else { 1 }), input(9)];
        authoritative.step(&inputs);
        session.confirm(frame, inputs).unwrap();
    }
    assert_eq!(session.snapshot(), authoritative.snapshot());
    assert_eq!(session.confirmed_through(), Some(79));
}
#[test]
fn malformed_rosters_do_not_mutate_the_session() {
    let mut session = Session::new(
        Simulation::with_players(Track::default(), PlayerCount::new(4).unwrap()),
        0,
    );
    let before = session.snapshot();
    assert_eq!(
        session.confirm(0, vec![input(1); 3]),
        Err(RollbackError::InvalidRoster)
    );
    assert_eq!(
        session.observe_remote(4, 0, input(1)),
        Err(RollbackError::InvalidPeer)
    );
    assert_eq!(
        session.observe_remote(0, 0, input(1)),
        Err(RollbackError::InvalidPeer)
    );
    assert_eq!(session.snapshot(), before);
}
