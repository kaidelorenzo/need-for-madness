//! Deterministic GGRS replay checks; transport scenarios live in nfm-net.
use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::SyncTest,
    roster::PlayerCount,
};
fn mix(mut value: u32) -> u32 {
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value.wrapping_mul(0x846c_a68b) ^ (value >> 16)
}
fn controls(seed: u32, frame: u32, player: usize) -> Input {
    let player = u32::try_from(player).unwrap();
    // Hold controls for several ticks so both sustained motion and transitions occur.
    let bits = u8::try_from(mix(seed ^ (frame / 13) ^ (player * 7919)) & 31).unwrap();
    Input::from_bits(bits).unwrap()
}
#[test]
fn seeded_inputs_restore_and_replay_across_ggrs_history_reuse() {
    for count in [1, 2, 4] {
        for seed in [1, 77] {
            let roster = PlayerCount::new(count).unwrap();
            let mut expected = Simulation::with_players(Track::default(), roster);
            let mut replay =
                SyncTest::new(Simulation::with_players(Track::default(), roster)).unwrap();
            for frame in 0..360 {
                let inputs = (0..count)
                    .map(|id| controls(seed, frame, id))
                    .collect::<Vec<_>>();
                expected.step(&inputs);
                replay.step(inputs).unwrap();
                assert_eq!(
                    replay.snapshot(),
                    expected.snapshot(),
                    "seed={seed}, roster={count}, frame={frame}"
                );
            }
            assert!(replay.state.rollbacks > 0);
        }
    }
}
