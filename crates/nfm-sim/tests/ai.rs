use nfm_sim::{
    definition::{Driver, RaceDefinition},
    input::Input,
    race::{Simulation, Track},
    rollback::SyncTest,
    roster::PlayerCount,
};
fn definition(hz: u32) -> RaceDefinition {
    RaceDefinition::practice(PlayerCount::new(2).unwrap())
        .with_bots(1)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}
#[test]
fn autonomous_bot_finishes_three_laps() {
    let mut simulation = Simulation::from_definition(&definition(30));
    for _ in 0..6000 {
        simulation.step([Input::NEUTRAL]);
        let state = simulation.snapshot();
        if state.cars[1].progress.finished_at.is_some() {
            assert_eq!(state.cars[1].progress.completed_laps, 3);
            assert!(state.cars[0].progress.finished_at.is_none());
            return;
        }
    }
    let state = simulation.snapshot();
    panic!(
        "bot did not finish: position {:?}, progress {:?}, ai {:?}",
        (state.cars[1].body.x, state.cars[1].body.z),
        state.cars[1].progress,
        state.cars[1].ai
    );
}
#[test]
fn bots_recompute_identically_during_ggrs_rollback_at_all_rates() {
    for hz in [30, 59, 60, 120, 144, 240] {
        let definition = definition(hz);
        assert_eq!(definition.drivers(), &[Driver::Human, Driver::Ai]);
        let mut expected = Simulation::from_definition(&definition);
        let mut replay = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        for frame in 0..hz * 8 {
            let input = Input::from_bits(if frame % hz < hz / 2 { 5 } else { 1 }).unwrap();
            expected.step([input]);
            replay.step([input]).unwrap();
            assert_eq!(
                expected.snapshot(),
                replay.snapshot(),
                "Hz={hz} frame={frame}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}
#[test]
fn controller_kind_changes_content_agreement() {
    let humans = RaceDefinition::practice(PlayerCount::new(2).unwrap());
    let bots = humans.clone().with_bots(1).unwrap();
    assert_ne!(humans.fingerprint(), bots.fingerprint());
    assert!(humans.with_bots(2).is_err());
    assert_eq!(bots.humans().get(), 1);
    assert_eq!(bots.players().get(), 2);
}
#[test]
fn bot_memory_is_part_of_the_state_checksum() {
    let simulation = Simulation::from_definition(&definition(30));
    let state = simulation.snapshot();
    let mut changed = state.clone();
    changed.cars[1].ai = None;
    assert_ne!(state.digest(), changed.digest());
    assert_eq!(simulation.human_count(), 1);
    assert_eq!(simulation.player_count(), 2);
}
#[test]
fn empty_route_uses_checkpoint_guidance() {
    let mut track = Track::default();
    track.route.clear();
    let definition = RaceDefinition::new(track, definition(30).cars().to_vec(), 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_tick_hz(30)
        .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    for _ in 0..120 {
        simulation.step([Input::NEUTRAL]);
    }
    assert!(simulation.snapshot().cars[1].body.z > 5000.0);
}
