//! Bounded, versioned Postcard input packets. Physics state never crosses this boundary.
use crate::config::MatchConfig;
use nfm_sim::{input::Input, roster::PlayerCount};
use serde::{
    Deserialize, Deserializer,
    de::{Error as _, SeqAccess, Visitor},
};
use std::{fmt, net::SocketAddr};

pub const VERSION: u8 = 8;
pub const MAX_FRAMES: usize = 32;
pub const MAX_PACKET: usize = 1200;
const MAGIC: &[u8; 4] = b"NFMR";
const HEADER: usize = MAGIC.len() + 1;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Packet {
    Hello {
        nonce: u64,
    },
    Welcome {
        session: u64,
        nonce: u64,
        player: u8,
        config: MatchConfig,
        started: bool,
        content: [u8; 32],
    },
    Ready {
        session: u64,
        nonce: u64,
        content: [u8; 32],
    },
    Inputs {
        session: u64,
        nonce: u64,
        ack: Option<u32>,
        #[serde(deserialize_with = "input_frames")]
        frames: Vec<(u32, Input)>,
    },
    Authority {
        session: u64,
        #[serde(deserialize_with = "authority_frames")]
        frames: Vec<(u32, Vec<Input>)>,
    },
    PeerQuery {
        session: u64,
        nonce: u64,
        #[serde(deserialize_with = "peer_slots")]
        players: Vec<u8>,
    },
    PeerInfo {
        session: u64,
        player: u8,
        nonce: u64,
        #[serde(with = "socket_address")]
        address: SocketAddr,
    },
    PeerInputs {
        session: u64,
        player: u8,
        nonce: u64,
        #[serde(deserialize_with = "input_frames")]
        frames: Vec<(u32, Input)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error("malformed input packet")]
    Malformed,
    #[error("unsupported input protocol version")]
    UnsupportedVersion,
    #[error("input packet exceeds its frame or datagram budget")]
    TooLarge,
}

/// Capacity using worst-case Postcard integers, including per-frame vector lengths.
/// A complete frame always fits, even for a 256-player roster. Never fragment it.
#[must_use]
pub fn authority_batch_size(players: PlayerCount) -> usize {
    // Header, variant, u64 session, and frame count: 5 + 1 + 10 + 1.
    // Each frame: u32 frame (5), input count (up to 2), one byte per input.
    ((MAX_PACKET - 17) / (7 + players.get())).min(MAX_FRAMES)
}
impl Packet {
    /// # Errors
    /// Rejects invalid rosters/slots, inconsistent frame lengths, and oversized batches.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        self.validate()?;
        // Serializing into a fixed slice enforces the MTU before allocating output.
        let mut buffer = [0; MAX_PACKET];
        buffer[..MAGIC.len()].copy_from_slice(MAGIC);
        buffer[MAGIC.len()] = VERSION;
        let len = postcard::to_slice(self, &mut buffer[HEADER..])
            .map_err(|_| ProtocolError::TooLarge)?
            .len();
        Ok(buffer[..HEADER + len].to_vec())
    }
    /// # Errors
    /// Rejects oversized, malformed, truncated, trailing, or incompatible data.
    /// Collection deserializers enforce bounds before growing their allocations.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_PACKET {
            return Err(ProtocolError::TooLarge);
        }
        if bytes.get(..MAGIC.len()) != Some(MAGIC) {
            return Err(ProtocolError::Malformed);
        }
        let version = bytes.get(MAGIC.len()).ok_or(ProtocolError::Malformed)?;
        if *version != VERSION {
            return Err(ProtocolError::UnsupportedVersion);
        }
        let (packet, trailing): (Self, _) =
            postcard::take_from_bytes(&bytes[HEADER..]).map_err(|_| ProtocolError::Malformed)?;
        if !trailing.is_empty() {
            return Err(ProtocolError::Malformed);
        }
        packet.validate()?;
        Ok(packet)
    }
    fn validate(&self) -> Result<(), ProtocolError> {
        match self {
            Self::Welcome { player, config, .. }
                if usize::from(*player) >= config.players.get() =>
            {
                Err(ProtocolError::Malformed)
            }
            Self::Inputs { frames, .. } | Self::PeerInputs { frames, .. }
                if frames.len() > MAX_FRAMES =>
            {
                Err(ProtocolError::TooLarge)
            }
            Self::PeerQuery { players, .. } if players.len() > MAX_FRAMES => {
                Err(ProtocolError::TooLarge)
            }
            Self::Authority { frames, .. } => {
                let count = frames.first().ok_or(ProtocolError::Malformed)?.1.len();
                let players = PlayerCount::new(count).map_err(|_| ProtocolError::Malformed)?;
                if frames.iter().any(|(_, inputs)| inputs.len() != count) {
                    return Err(ProtocolError::Malformed);
                }
                if frames.len() > authority_batch_size(players) {
                    return Err(ProtocolError::TooLarge);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

// Serde's Vec visitor accepts a length hint from the wire. Bound both that hint
// and incremental growth instead of trusting an arbitrary declared length.
struct Bounded<T, const N: usize>(Vec<T>);
impl<'de, T: Deserialize<'de>, const N: usize> Deserialize<'de> for Bounded<T, N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BoundedVisitor<T, const N: usize>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>, const N: usize> Visitor<'de> for BoundedVisitor<T, N> {
            type Value = Bounded<T, N>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "at most {N} items")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                if seq.size_hint().is_some_and(|len| len > N) {
                    return Err(A::Error::custom("collection exceeds packet limit"));
                }
                let mut values = Vec::new();
                while let Some(value) = seq.next_element()? {
                    if values.len() == N {
                        return Err(A::Error::custom("collection exceeds packet limit"));
                    }
                    values.push(value);
                }
                Ok(Bounded(values))
            }
        }
        deserializer.deserialize_seq(BoundedVisitor::<T, N>(std::marker::PhantomData))
    }
}
fn input_frames<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u32, Input)>, D::Error> {
    Bounded::<_, MAX_FRAMES>::deserialize(d).map(|value| value.0)
}
fn peer_slots<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    Bounded::<_, MAX_FRAMES>::deserialize(d).map(|value| value.0)
}
fn authority_frames<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<(u32, Vec<Input>)>, D::Error> {
    let frames = Bounded::<(u32, Bounded<Input, { nfm_sim::roster::MAX_PLAYERS }>), MAX_FRAMES>::deserialize(d)?;
    Ok(frames
        .0
        .into_iter()
        .map(|(frame, inputs)| (frame, inputs.0))
        .collect())
}

// Serde's standard binary SocketAddrV6 representation omits flowinfo/scope_id.
// Preserve those fields for scoped IPv6 addresses using a derived wire value.
mod socket_address {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::net::{SocketAddr, SocketAddrV6};
    #[derive(Serialize, Deserialize)]
    enum Address {
        V4([u8; 4], u16),
        V6([u8; 16], u16, u32, u32),
    }
    pub fn serialize<S: Serializer>(
        address: &SocketAddr,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let address = match address {
            SocketAddr::V4(value) => Address::V4(value.ip().octets(), value.port()),
            SocketAddr::V6(value) => Address::V6(
                value.ip().octets(),
                value.port(),
                value.flowinfo(),
                value.scope_id(),
            ),
        };
        address.serialize(serializer)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SocketAddr, D::Error> {
        Ok(match Address::deserialize(deserializer)? {
            Address::V4(ip, port) => SocketAddr::from((ip, port)),
            Address::V6(ip, port, flowinfo, scope_id) => {
                SocketAddr::V6(SocketAddrV6::new(ip.into(), port, flowinfo, scope_id))
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_reject_every_truncation() {
        let packets = [
            Packet::Ready {
                session: 1,
                nonce: 2,
                content: [3; 32],
            },
            Packet::Hello { nonce: 9 },
            Packet::Welcome {
                session: 3,
                nonce: 9,
                player: 1,
                config: MatchConfig::default(),
                started: true,
                content: [4; 32],
            },
            Packet::Inputs {
                session: 3,
                nonce: 9,
                ack: Some(7),
                frames: vec![(8, Input::from_bits(31).unwrap())],
            },
            Packet::Authority {
                session: 3,
                frames: vec![(8, vec![Input::NEUTRAL; 2])],
            },
            Packet::PeerQuery {
                session: 3,
                nonce: 9,
                players: vec![0, 1],
            },
            Packet::PeerInfo {
                session: 3,
                nonce: 9,
                player: 1,
                address: "127.0.0.1:12345".parse().unwrap(),
            },
            Packet::PeerInfo {
                session: 3,
                nonce: 9,
                player: 1,
                address: SocketAddr::V6(std::net::SocketAddrV6::new(
                    std::net::Ipv6Addr::LOCALHOST,
                    12345,
                    77,
                    4,
                )),
            },
            Packet::PeerInputs {
                session: 3,
                player: 1,
                nonce: 9,
                frames: vec![(8, Input::NEUTRAL)],
            },
        ];
        for packet in packets {
            let bytes = packet.encode().unwrap();
            assert_eq!(Packet::decode(&bytes).unwrap(), packet);
            for len in 0..bytes.len() {
                assert!(Packet::decode(&bytes[..len]).is_err());
            }
            let mut trailing = bytes;
            trailing.push(0);
            assert!(Packet::decode(&trailing).is_err());
        }
    }
    #[test]
    fn reject_unknown_version_controls_and_oversize() {
        let mut bytes = Packet::Authority {
            session: 3,
            frames: vec![(0, vec![Input::NEUTRAL; 2])],
        }
        .encode()
        .unwrap();
        bytes[4] = VERSION + 1;
        assert_eq!(
            Packet::decode(&bytes),
            Err(ProtocolError::UnsupportedVersion)
        );
        bytes[4] = VERSION;
        *bytes.last_mut().unwrap() = 32;
        assert_eq!(Packet::decode(&bytes), Err(ProtocolError::Malformed));
        assert_eq!(
            Packet::decode(&[0; MAX_PACKET + 1]),
            Err(ProtocolError::TooLarge)
        );
    }
    #[test]
    fn postcard_envelope_has_a_stable_fixture() {
        assert_eq!(
            Packet::Hello { nonce: 9 }.encode().unwrap(),
            b"NFMR\x08\x00\x09"
        );
    }
    #[test]
    fn rejects_invalid_rosters_and_bounded_collections() {
        fn unchecked(packet: &Packet) -> Vec<u8> {
            let mut bytes = MAGIC.to_vec();
            bytes.push(VERSION);
            bytes.extend(postcard::to_allocvec(packet).unwrap());
            bytes
        }
        for packet in [
            Packet::Inputs {
                session: 1,
                nonce: 2,
                ack: None,
                frames: vec![(0, Input::NEUTRAL); MAX_FRAMES + 1],
            },
            Packet::Authority {
                session: 1,
                frames: vec![(0, vec![Input::NEUTRAL; 257])],
            },
            Packet::Authority {
                session: 1,
                frames: vec![(0, vec![Input::NEUTRAL]), (1, vec![Input::NEUTRAL; 2])],
            },
            Packet::Welcome {
                session: 1,
                nonce: 2,
                player: 2,
                config: MatchConfig::default(),
                started: false,
                content: [0; 32],
            },
        ] {
            assert!(packet.encode().is_err());
            assert!(Packet::decode(&unchecked(&packet)).is_err());
        }
        // Domain types validate during deserialization, rather than accepting
        // invalid private fields through an automatically derived decoder.
        assert!(
            postcard::from_bytes::<PlayerCount>(&postcard::to_allocvec(&0_u16).unwrap()).is_err()
        );
        assert!(postcard::from_bytes::<Input>(&[32]).is_err());
    }
    #[test]
    fn rejects_a_forged_collection_length_without_allocating_it() {
        struct ForgedLength;
        impl serde::Serialize for ForgedLength {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                serializer.serialize_seq(Some(usize::MAX))?.end()
            }
        }
        // A raw tuple has the same Postcard field layout as Inputs, but its
        // sequence header claims an impossible number of frames with no data.
        let payload =
            postcard::to_allocvec(&(3_u8, 1_u64, 2_u64, None::<u32>, ForgedLength)).unwrap();
        let mut bytes = MAGIC.to_vec();
        bytes.push(VERSION);
        bytes.extend(payload);
        assert_eq!(Packet::decode(&bytes), Err(ProtocolError::Malformed));
    }
    #[test]
    fn every_supported_roster_fits_the_datagram_budget() {
        for count in 1..=nfm_sim::roster::MAX_PLAYERS {
            let players = PlayerCount::new(count).unwrap();
            let frame = vec![Input::NEUTRAL; count];
            let frames = (0..authority_batch_size(players))
                .map(|i| (u32::MAX - u32::try_from(i).unwrap(), frame.clone()))
                .collect();
            let packet = Packet::Authority {
                session: u64::MAX,
                frames,
            };
            let bytes = packet.encode().unwrap();
            assert!(bytes.len() <= MAX_PACKET);
            assert_eq!(Packet::decode(&bytes).unwrap(), packet);
        }
    }
}
