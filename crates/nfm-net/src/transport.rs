//! GGRS socket bridge and bounded MTU fragmentation; GGRS supplies reliability.
use crate::protocol::{MAX_MESSAGE, MAX_PARTS, PAYLOAD_BYTES};
use ggrs::{Message, NonBlockingSocket};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
const QUEUE_LIMIT: usize = 4096;
const IN_FLIGHT_PER_PEER: usize = 4;
pub(crate) fn fragments(
    session: u64,
    player: u8,
    nonce: u64,
    sequence: u32,
    message: &Message,
) -> crate::Result<Vec<crate::protocol::Packet>> {
    let bytes = postcard::to_allocvec(message).map_err(|_| crate::Error::MessageTooLarge)?;
    if bytes.len() > MAX_MESSAGE {
        return Err(crate::Error::MessageTooLarge);
    }
    let parts = u8::try_from(bytes.len().div_ceil(PAYLOAD_BYTES))
        .map_err(|_| crate::Error::MessageTooLarge)?;
    bytes
        .chunks(PAYLOAD_BYTES)
        .enumerate()
        .map(|(part, payload)| {
            Ok(crate::protocol::Packet::AuthorityGgrs {
                session,
                player,
                nonce,
                message: sequence,
                part: u8::try_from(part).map_err(|_| crate::Error::MessageTooLarge)?,
                parts,
                payload: payload.to_vec(),
            })
        })
        .collect()
}
#[derive(Default)]
struct Queues {
    incoming: Vec<(u8, Message)>,
    outgoing: VecDeque<(u8, Message)>,
}
#[derive(Clone, Default)]
pub(crate) struct Socket(Arc<Mutex<Queues>>);
impl Socket {
    pub fn receive(&self, source: u8, message: Message) {
        let mut queues = self.0.lock().expect("GGRS socket mutex");
        if queues.incoming.len() < QUEUE_LIMIT {
            queues.incoming.push((source, message));
        }
    }
    pub fn outgoing(&self) -> VecDeque<(u8, Message)> {
        std::mem::take(&mut self.0.lock().expect("GGRS socket mutex").outgoing)
    }
}
impl NonBlockingSocket<u8> for Socket {
    fn send_to(&mut self, message: &Message, target: &u8) {
        let mut queues = self.0.lock().expect("GGRS socket mutex");
        if queues.outgoing.len() < QUEUE_LIMIT {
            queues.outgoing.push_back((*target, message.clone()));
        }
    }
    fn receive_all_messages(&mut self) -> Vec<(u8, Message)> {
        std::mem::take(&mut self.0.lock().expect("GGRS socket mutex").incoming)
    }
}
struct PartialMessage {
    sequence: u32,
    parts: Vec<Option<Vec<u8>>>,
}
pub(crate) struct Assembler(Vec<VecDeque<PartialMessage>>);
impl Assembler {
    pub fn new(players: usize) -> Self {
        Self((0..players).map(|_| VecDeque::new()).collect())
    }
    pub fn message(
        &mut self,
        source: u8,
        sequence: u32,
        part: u8,
        parts: u8,
        bytes: Vec<u8>,
    ) -> Option<Message> {
        let bytes = self.receive(source, sequence, part, parts, bytes)?;
        let (message, rest) = postcard::take_from_bytes(&bytes).ok()?;
        rest.is_empty().then_some(message)
    }
    /// Drops incomplete old messages under pressure. A lost fragment is recovered
    /// by GGRS retransmission of its logical message, not another reliability layer.
    pub fn receive(
        &mut self,
        source: u8,
        sequence: u32,
        part: u8,
        parts: u8,
        bytes: Vec<u8>,
    ) -> Option<Vec<u8>> {
        if parts == 0
            || parts > MAX_PARTS
            || part >= parts
            || bytes.is_empty()
            || bytes.len() > PAYLOAD_BYTES
        {
            return None;
        }
        let peer = self.0.get_mut(usize::from(source))?;
        let index = if let Some(index) = peer.iter().position(|entry| entry.sequence == sequence) {
            index
        } else {
            if peer.len() == IN_FLIGHT_PER_PEER {
                peer.pop_front();
            }
            peer.push_back(PartialMessage {
                sequence,
                parts: vec![None; usize::from(parts)],
            });
            peer.len() - 1
        };
        let message = &mut peer[index];
        if message.parts.len() != usize::from(parts) {
            return None;
        }
        message.parts[usize::from(part)].get_or_insert(bytes);
        if message.parts.iter().any(Option::is_none) {
            return None;
        }
        let message = peer.remove(index)?;
        let bytes = message
            .parts
            .into_iter()
            .flatten()
            .flatten()
            .collect::<Vec<_>>();
        (bytes.len() <= MAX_MESSAGE).then_some(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_size_messages_reassemble_with_reordering_and_duplicates() {
        let bytes = (0..MAX_MESSAGE)
            .map(|index| u8::try_from(index % 251).unwrap())
            .collect::<Vec<_>>();
        let mut assembler = Assembler::new(256);
        for source in [0, 255] {
            for part in (1..MAX_PARTS).rev() {
                let offset = usize::from(part) * PAYLOAD_BYTES;
                let data = bytes[offset..offset + PAYLOAD_BYTES].to_vec();
                assert!(
                    assembler
                        .receive(source, 42, part, MAX_PARTS, data.clone())
                        .is_none()
                );
                assert!(
                    assembler
                        .receive(source, 42, part, MAX_PARTS, data)
                        .is_none()
                );
            }
            assert_eq!(
                assembler
                    .receive(source, 42, 0, MAX_PARTS, bytes[..PAYLOAD_BYTES].to_vec())
                    .unwrap(),
                bytes
            );
        }
    }
    #[test]
    fn reassembly_is_bounded_and_missing_fragments_can_be_retransmitted() {
        let mut assembler = Assembler::new(2);
        assert!(assembler.receive(2, 0, 0, 1, vec![0]).is_none());
        assert!(assembler.receive(0, 0, 0, MAX_PARTS + 1, vec![0]).is_none());
        for sequence in 0..100 {
            assert!(assembler.receive(0, sequence, 0, 2, vec![1]).is_none());
        }
        assert_eq!(assembler.0[0].len(), IN_FLIGHT_PER_PEER);
        assert!(assembler.receive(0, 100, 1, 2, vec![2]).is_none());
        assert_eq!(assembler.receive(0, 100, 0, 2, vec![1]).unwrap(), [1, 2]);
    }
}

#[cfg(test)]
mod ggrs_tests {
    use super::*;
    use crate::protocol::Packet;
    use ggrs::{Config, GgrsRequest, PlayerType, PredictRepeatLast, SessionBuilder, SessionState};
    use nfm_sim::input::Input;
    struct TransportConfig;
    impl Config for TransportConfig {
        type Input = Input;
        type InputPredictor = PredictRepeatLast;
        type State = ();
        type Address = u8;
    }
    fn sessions(sockets: &[Socket]) -> Vec<ggrs::P2PSession<TransportConfig>> {
        let mut sessions = Vec::new();
        for (endpoint, socket) in sockets.iter().enumerate() {
            let mut builder = SessionBuilder::<TransportConfig>::new()
                .with_num_players(256)
                .unwrap();
            for player in 0..256 {
                let owner = usize::from(player != 0);
                let kind = if owner == endpoint {
                    PlayerType::Local
                } else {
                    PlayerType::Remote(u8::try_from(owner).unwrap())
                };
                builder = builder.add_player(kind, player).unwrap();
            }
            sessions.push(builder.start_p2p_session(socket.clone()).unwrap());
        }
        sessions
    }
    #[test]
    fn actual_ggrs_roster_metadata_survives_fragmentation() {
        // Two endpoints share 256 player slots to exercise large GGRS messages
        // without opening 256 clients. Physics has its own full-roster replay test.
        let sockets = [Socket::default(), Socket::default()];
        let mut sessions = sessions(&sockets);
        let mut assemblers = [Assembler::new(2), Assembler::new(2)];
        let mut sequence = 0;
        let mut fragmented = 0;
        for round in 0..240 {
            for session in &mut sessions {
                session.poll_remote_clients();
                if session.current_state() != SessionState::Running {
                    continue;
                }
                for player in session.local_player_handles() {
                    let frame = usize::try_from(session.current_frame()).unwrap();
                    session
                        .add_local_input(
                            player,
                            Input::from_bits(u8::try_from((frame * 7 + player * 17) % 32).unwrap())
                                .unwrap(),
                        )
                        .unwrap();
                }
                for request in session.advance_frame().unwrap() {
                    match request {
                        GgrsRequest::SaveGameState { cell, frame } => {
                            cell.save(frame, Some(()), None);
                        }
                        GgrsRequest::LoadGameState { cell, .. } => {
                            assert_eq!(cell.load(), Some(()));
                        }
                        GgrsRequest::AdvanceFrame { .. } => {}
                    }
                }
            }
            if round % 4 != 0 {
                continue;
            }
            for (source, socket) in sockets.iter().enumerate() {
                for (target, message) in socket.outgoing() {
                    let bytes = postcard::to_allocvec(&message).unwrap();
                    assert!(bytes.len() <= MAX_MESSAGE);
                    if bytes.len() > PAYLOAD_BYTES {
                        fragmented += 1;
                    }
                    let chunks = bytes.chunks(PAYLOAD_BYTES).collect::<Vec<_>>();
                    sequence += 1;
                    for (part, chunk) in chunks.iter().enumerate().rev() {
                        let packet = Packet::AuthorityGgrs {
                            session: 1,
                            player: target,
                            nonce: 2,
                            message: sequence,
                            part: u8::try_from(part).unwrap(),
                            parts: u8::try_from(chunks.len()).unwrap(),
                            payload: chunk.to_vec(),
                        };
                        let Packet::AuthorityGgrs {
                            message: id,
                            part,
                            parts,
                            payload,
                            ..
                        } = Packet::decode(&packet.encode().unwrap()).unwrap()
                        else {
                            unreachable!()
                        };
                        if let Some(bytes) = assemblers[usize::from(target)].receive(
                            u8::try_from(source).unwrap(),
                            id,
                            part,
                            parts,
                            payload,
                        ) {
                            let (decoded, rest) =
                                postcard::take_from_bytes::<Message>(&bytes).unwrap();
                            assert_eq!(decoded, message);
                            assert_eq!(rest, []);
                            sockets[usize::from(target)]
                                .receive(u8::try_from(source).unwrap(), decoded);
                        }
                    }
                }
            }
        }
        assert!(
            fragmented > 0,
            "test must send real multi-fragment GGRS messages"
        );
        assert!(sessions.iter().all(|session| session.current_frame() > 100));
    }
}
