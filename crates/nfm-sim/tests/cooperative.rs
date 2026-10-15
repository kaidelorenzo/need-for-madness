//! Reproducible simulation scenarios: no transport, clocks, renderer, or test-only tick path.
use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::{HISTORY_FRAMES, RollbackError, Session},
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
struct Delivery {
    due: u32,
    target: usize,
    sender: usize,
    frame: u32,
    input: Input,
}
fn deliver(peers: &mut [Session], pending: &mut Vec<Delivery>, now: u32) {
    let (mut ready, future): (Vec<_>, Vec<_>) = std::mem::take(pending)
        .into_iter()
        .partition(|packet| packet.due <= now);
    *pending = future;
    // Deliberately reverse due order, not just sender order.
    ready.sort_unstable_by_key(|packet| std::cmp::Reverse(packet.due));
    for packet in ready {
        peers[packet.target]
            .observe_remote(packet.sender, packet.frame, packet.input)
            .unwrap();
    }
}

#[test]
fn seeded_peer_delivery_schedules_converge_across_history_pruning() {
    for count in [1, 2, 4] {
        for seed in [1, 77] {
            let roster = PlayerCount::new(count).unwrap();
            let mut reference = Simulation::with_players(Track::default(), roster);
            let mut peers = (0..count)
                .map(|player| {
                    Session::cooperative(Simulation::with_players(Track::default(), roster), player)
                })
                .collect::<Vec<_>>();
            let mut pending = Vec::new();
            for frame in 0..360 {
                let inputs = (0..count)
                    .map(|player| controls(seed, frame, player))
                    .collect::<Vec<_>>();
                reference.step(&inputs);
                for (peer, &input) in peers.iter_mut().zip(&inputs) {
                    peer.advance(input).unwrap();
                }
                for (sender, &input) in inputs.iter().enumerate() {
                    for target in 0..count {
                        if sender == target {
                            continue;
                        }
                        let route = u32::try_from(sender * count + target).unwrap();
                        let schedule = mix(seed ^ frame ^ (route * 3571));
                        // A dropped first transmission arrives only on retransmission.
                        let delay = if schedule.is_multiple_of(7) {
                            19
                        } else {
                            schedule % 10
                        };
                        for due in [frame + delay, frame + delay + 2] {
                            pending.push(Delivery {
                                due,
                                target,
                                sender,
                                frame,
                                input,
                            });
                        }
                    }
                }
                deliver(&mut peers, &mut pending, frame);
                if (frame + 1) % 120 == 0 {
                    // Drain only packets already sent; do not step any simulation.
                    deliver(&mut peers, &mut pending, u32::MAX);
                    for (player, peer) in peers.iter().enumerate() {
                        assert_eq!(peer.confirmed_through(), Some(frame));
                        assert_eq!(
                            peer.snapshot(),
                            reference.snapshot(),
                            "seed={seed}, count={count}, player={player}, frame={frame}"
                        );
                    }
                }
            }
            if count > 1 {
                assert!(peers.iter().all(|peer| peer.rollbacks > 0));
            }
        }
    }
}

#[test]
fn a_single_missing_input_blocks_confirmation_and_can_repair_an_exhausted_history() {
    let up = Input::from_bits(Input::UP).unwrap();
    let mut reference = Simulation::default();
    let mut peer = Session::cooperative(Simulation::default(), 0);
    for frame in 0..u32::try_from(HISTORY_FRAMES).unwrap() {
        peer.advance(up).unwrap();
        reference.step([up, up]);
        if frame > 0 {
            peer.observe_remote(1, frame, up).unwrap();
        }
    }
    assert_eq!(peer.confirmed_through(), None);
    let before = peer.snapshot();
    assert_eq!(peer.advance(up), Err(RollbackError::HistoryExhausted));
    assert_eq!(peer.snapshot(), before);

    // Fill the only hole. Every later tick was received already.
    peer.observe_remote(1, 0, up).unwrap();
    assert_eq!(peer.confirmed_through(), Some(239));
    assert_eq!(peer.snapshot(), reference.snapshot());
    // A duplicate old packet cannot change the repaired state.
    peer.observe_remote(1, 0, up).unwrap();
    assert_eq!(peer.snapshot(), reference.snapshot());

    // Confirmation pruned the history; both remote-first and local-first delivery work.
    for frame in 240..300 {
        peer.observe_remote(1, frame, up).unwrap();
        peer.advance(up).unwrap();
        reference.step([up, up]);
        assert_eq!(peer.confirmed_through(), Some(frame));
        assert_eq!(peer.snapshot(), reference.snapshot());
    }
}
