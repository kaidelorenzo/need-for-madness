//! Configured casual setup messages; TCP framing is shared with interactive lobbies.
pub(super) use crate::peer::Endpoint;
use crate::protocol::{Bounded, MAX_MANIFEST_BYTES};
use nfm_sim::roster::PlayerCount;
use serde::{Deserialize, Deserializer, Serialize};
#[derive(Serialize, Deserialize)]
pub(super) enum Message {
    Join {
        endpoint: Endpoint,
        selection: nfm_sim::player::PlayerSelection,
    },
    Settings {
        session: u64,
        player: u8,
        players: PlayerCount,
        content: [u8; 32],
        #[serde(deserialize_with = "manifest")]
        manifest: Vec<u8>,
    },
    Loaded {
        session: u64,
        nonce: u64,
        content: [u8; 32],
    },
    Roster {
        session: u64,
        #[serde(deserialize_with = "endpoints")]
        peers: Vec<Endpoint>,
    },
    Ack {
        session: u64,
        nonce: u64,
    },
}
fn manifest<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
    Bounded::<_, MAX_MANIFEST_BYTES>::deserialize(d).map(|value| value.0)
}
fn endpoints<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Vec<Endpoint>, D::Error> {
    Bounded::<_, 256>::deserialize(d).map(|value| value.0)
}
pub(super) type Channel = crate::control::Channel<Message, b'S'>;
