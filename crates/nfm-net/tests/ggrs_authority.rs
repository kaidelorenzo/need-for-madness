// GGRS API feasibility experiment; not the production networking protocol.
// See docs/networking-options.md for the architecture and replay-cost tradeoff.
#[cfg(test)]
mod tests {
    use ggrs::{
        Config, GgrsRequest, InputStatus, Message, NonBlockingSocket, P2PSession, PlayerType,
        PredictDefault, SessionBuilder, SessionState,
    };
    use serde::{Deserialize, Serialize};
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    // All network values use canonical=true. Predictions/default use false.
    // Fixed-size fields avoid variable-size serialization in GGRS compression.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
    struct WireInput {
        canonical: bool,
        buttons: u8,
    }
    struct AuthorityConfig;
    impl Config for AuthorityConfig {
        type Input = WireInput;
        type InputPredictor = PredictDefault;
        type State = State;
        type Address = u8;
    }
    type Mail = Arc<Mutex<HashMap<u8, Vec<(u8, Message)>>>>;
    struct Socket {
        address: u8,
        mail: Mail,
    }
    impl NonBlockingSocket<u8> for Socket {
        fn send_to(&mut self, msg: &Message, addr: &u8) {
            self.mail
                .lock()
                .unwrap()
                .entry(*addr)
                .or_default()
                .push((self.address, msg.clone()));
        }
        fn receive_all_messages(&mut self) -> Vec<(u8, Message)> {
            self.mail
                .lock()
                .unwrap()
                .remove(&self.address)
                .unwrap_or_default()
        }
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct State {
        tick: i32,
        value: i64,
    }
    #[derive(Default)]
    struct Game {
        state: State,
        loads: usize,
    }
    impl Game {
        fn step(state: &mut State, buttons: [u8; 2]) {
            // Coupled, order-dependent state: replay must restore the whole state.
            state.value = state.value * 3
                + i64::from(buttons[0]) * 17
                + i64::from(buttons[1]) * 5
                + i64::from(buttons[0]) * i64::from(buttons[1]);
            state.tick += 1;
        }
        fn apply(&mut self, requests: Vec<GgrsRequest<AuthorityConfig>>, history: &[[u8; 2]]) {
            for request in requests {
                match request {
                    GgrsRequest::SaveGameState { cell, frame } => {
                        assert_eq!(self.state.tick, frame);
                        cell.save(
                            frame,
                            Some(self.state),
                            Some(u128::try_from(self.state.value).unwrap()),
                        );
                    }
                    GgrsRequest::LoadGameState { cell, frame } => {
                        self.state = cell.load().unwrap();
                        assert_eq!(self.state.tick, frame);
                        self.loads += 1;
                    }
                    GgrsRequest::AdvanceFrame { inputs } => {
                        let mut buttons = [0; 2];
                        for (player, (input, status)) in inputs.into_iter().enumerate() {
                            buttons[player] = match status {
                                InputStatus::Confirmed => input.buttons,
                                InputStatus::Predicted => {
                                    history[usize::try_from(self.state.tick).unwrap()][player]
                                }
                                InputStatus::Disconnected => panic!("unexpected disconnect"),
                            };
                        }
                        Self::step(&mut self.state, buttons);
                    }
                }
            }
        }
    }

    struct Fixture {
        server: P2PSession<AuthorityConfig>,
        clients: Vec<P2PSession<AuthorityConfig>>,
    }
    impl Fixture {
        fn new(client_count: u8) -> Self {
            let mail: Mail = Arc::default();
            let mut server =
                SessionBuilder::<AuthorityConfig>::new().with_max_prediction_window(16);
            for player in 0..2 {
                server = server.add_player(PlayerType::Local, player).unwrap();
            }
            let mut clients = Vec::new();
            for addr in 1..=client_count {
                server = server
                    .add_player(PlayerType::Spectator(addr), usize::from(addr) + 1)
                    .unwrap();
                let client = SessionBuilder::<AuthorityConfig>::new()
                    .with_max_prediction_window(16)
                    .add_player(PlayerType::Remote(0), 0)
                    .unwrap()
                    .add_player(PlayerType::Remote(0), 1)
                    .unwrap()
                    .start_p2p_session(Socket {
                        address: addr,
                        mail: mail.clone(),
                    })
                    .unwrap();
                clients.push(client);
            }
            let server = server
                .start_p2p_session(Socket { address: 0, mail })
                .unwrap();
            let mut fixture = Self { server, clients };
            for _ in 0..100 {
                fixture.pump();
                if fixture.server.current_state() == SessionState::Running
                    && fixture
                        .clients
                        .iter()
                        .all(|c| c.current_state() == SessionState::Running)
                {
                    return fixture;
                }
            }
            panic!("asymmetric topology failed handshake");
        }
        fn pump(&mut self) {
            self.server.poll_remote_clients();
            for c in &mut self.clients {
                c.poll_remote_clients();
            }
        }
        fn publish(&mut self, inputs: [u8; 2], marker: bool, game: &mut Game) {
            for (player, buttons) in inputs.into_iter().enumerate() {
                self.server
                    .add_local_input(
                        player,
                        WireInput {
                            canonical: marker,
                            buttons,
                        },
                    )
                    .unwrap();
            }
            game.apply(self.server.advance_frame().unwrap(), &[]);
            self.pump();
        }
    }

    fn check_correction(canonical: [u8; 2], predicted: [u8; 2]) {
        let mut fixture = Fixture::new(2);
        let mut games = [Game::default(), Game::default()];
        let history = vec![predicted; 64];
        for _ in 0..3 {
            for (session, game) in fixture.clients.iter_mut().zip(&mut games) {
                game.apply(session.advance_frame().unwrap(), &history);
            }
        }
        let predicted_value = games[0].state.value;
        let mut authority = Game::default();
        for _ in 0..6 {
            fixture.publish(canonical, true, &mut authority);
        }
        assert!(fixture.clients.iter().all(|c| c.confirmed_frame() >= 3));
        let mut expected = State::default();
        for _ in 0..4 {
            Game::step(&mut expected, canonical);
        }
        for (session, game) in fixture.clients.iter_mut().zip(&mut games) {
            game.apply(session.advance_frame().unwrap(), &history);
            assert!(
                game.loads > 0,
                "must replay externally substituted predictions"
            );
            assert_eq!(game.state, expected);
            assert_ne!(game.state.value, predicted_value);
        }
    }

    #[test]
    fn accepted_local_proposals_reconcile_without_fork() {
        check_correction([7, 2], [7, 2]);
    }
    #[test]
    fn rejected_local_proposals_reconcile_without_fork() {
        check_correction([0, 2], [7, 2]);
    }
    #[test]
    fn completely_missing_inputs_finalize_as_synthetic_neutral() {
        check_correction([0, 0], [7, 2]);
    }
    #[test]
    fn authority_loss_stalls_at_history_bound_and_recovers() {
        let mut fixture = Fixture::new(1);
        let mut client_game = Game::default();
        let history = vec![[7, 2]; 64];
        for _ in 0..20 {
            client_game.apply(fixture.clients[0].advance_frame().unwrap(), &history);
        }
        assert_eq!(client_game.state.tick, 16);
        let mut authority = Game::default();
        for _ in 0..6 {
            fixture.publish([0, 0], true, &mut authority);
        }
        client_game.apply(fixture.clients[0].advance_frame().unwrap(), &history);
        assert_eq!(client_game.state.tick, 17);
        assert!(client_game.loads > 0);
        let mut expected = State::default();
        for _ in 0..5 {
            Game::step(&mut expected, [0, 0]);
        }
        for _ in 5..17 {
            Game::step(&mut expected, [7, 2]);
        }
        assert_eq!(client_game.state, expected);
    }

    #[test]
    fn naive_external_override_silently_misses_rollback() {
        let mut fixture = Fixture::new(1);
        let mut client_game = Game::default();
        let history = vec![[7, 2]; 64];
        for _ in 0..3 {
            client_game.apply(fixture.clients[0].advance_frame().unwrap(), &history);
        }
        let mut authority = Game::default();
        // No marker: server neutral compares equal to GGRS's internal neutral guess,
        // although the game actually simulated [7, 2]. GGRS sees no mismatch.
        for _ in 0..6 {
            fixture.publish([0, 0], false, &mut authority);
        }
        client_game.apply(fixture.clients[0].advance_frame().unwrap(), &history);
        assert_eq!(client_game.loads, 0);
        assert_eq!(client_game.state.tick, 4);
        assert_ne!(
            client_game.state.value, 0,
            "naive adapter retains incorrect predicted history"
        );
    }
}
