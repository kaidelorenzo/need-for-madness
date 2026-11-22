//! Versioned discovery, input proposals, and bounded canonical GGRS datagrams.
use crate::config::MatchConfig;
use serde::{
    Deserialize, Deserializer,
    de::{Error as _, SeqAccess, Visitor},
};
use std::{fmt, net::SocketAddr};
pub const VERSION: u8 = 148;
pub const MAX_MANIFEST_PARTS: u16 = 32768;
pub const MAX_MANIFEST_BYTES: usize = PAYLOAD_BYTES * MAX_MANIFEST_PARTS as usize;
pub const MAX_PACKET: usize = 1200;
pub const MAX_PEERS_PER_QUERY: usize = 32;
pub const PAYLOAD_BYTES: usize = 1024;
pub const MAX_PARTS: u8 = 16;
pub const MAX_MESSAGE: usize = PAYLOAD_BYTES * MAX_PARTS as usize;
const MAGIC: &[u8; 4] = b"NFMR";
const HEADER: usize = 5;
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub enum Packet {
    Waiting {
        nonce: u64,
        joined: u16,
        players: nfm_sim::roster::PlayerCount,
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
    Ggrs {
        session: u64,
        player: u8,
        nonce: u64,
        message: u32,
        part: u8,
        parts: u8,
        #[serde(deserialize_with = "payload")]
        payload: Vec<u8>,
    },
    Inputs {
        session: u64,
        player: u8,
        nonce: u64,
        #[serde(deserialize_with = "input_samples")]
        samples: Vec<InputSample>,
    },
    Receipt {
        session: u64,
        nonce: u64,
        frame: u32,
        receipt: InputReceipt,
    },
    Clock {
        session: u64,
        nonce: u64,
        live_frame: Option<u32>,
        frame: u32,
        digest: u64,
    },
    CasualHello {
        session: u64,
        player: u8,
        nonce: u64,
        content: [u8; 32],
        ready: bool,
    },
    ManifestRequest {
        session: u64,
        nonce: u64,
        part: u16,
    },
    ManifestPart {
        session: u64,
        nonce: u64,
        part: u16,
        parts: u16,
        #[serde(deserialize_with = "payload")]
        payload: Vec<u8>,
    },
    Join {
        nonce: u64,
        selection: nfm_sim::player::PlayerSelection,
    },
}
pub const MAX_INPUT_SAMPLES: usize = 32;
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct InputSample {
    pub frame: u32,
    pub input: nfm_sim::input::Input,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub enum InputReceipt {
    Accepted,
    Closed,
    TooEarly,
    Conflict,
}
fn input_samples<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<InputSample>, D::Error> {
    Bounded::<_, MAX_INPUT_SAMPLES>::deserialize(d).map(|value| value.0)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error("malformed network packet")]
    Malformed,
    #[error("unsupported network protocol version")]
    UnsupportedVersion,
    #[error("packet exceeds the datagram budget")]
    TooLarge,
}
impl Packet {
    /// # Errors
    /// Rejects invalid slots, fragments, and oversized datagrams.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        self.validate()?;
        let mut buffer = [0; MAX_PACKET];
        buffer[..4].copy_from_slice(MAGIC);
        buffer[4] = VERSION;
        let len = postcard::to_slice(self, &mut buffer[HEADER..])
            .map_err(|_| ProtocolError::TooLarge)?
            .len();
        Ok(buffer[..HEADER + len].to_vec())
    }
    /// # Errors
    /// Rejects invalid envelopes, lengths, fragments, slots, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_PACKET {
            return Err(ProtocolError::TooLarge);
        }
        if bytes.get(..4) != Some(MAGIC) {
            return Err(ProtocolError::Malformed);
        }
        if *bytes.get(4).ok_or(ProtocolError::Malformed)? != VERSION {
            return Err(ProtocolError::UnsupportedVersion);
        }
        let (packet, rest): (Self, _) =
            postcard::take_from_bytes(&bytes[HEADER..]).map_err(|_| ProtocolError::Malformed)?;
        if !rest.is_empty() {
            return Err(ProtocolError::Malformed);
        }
        packet.validate()?;
        Ok(packet)
    }
    fn validate(&self) -> Result<(), ProtocolError> {
        if let Self::Join { selection, .. } = self {
            selection.validate().map_err(|_| ProtocolError::Malformed)?;
        }
        match self {
            Self::ManifestPart {
                part,
                parts,
                payload,
                ..
            } if *parts == 0
                || *parts > MAX_MANIFEST_PARTS
                || *part >= *parts
                || payload.is_empty()
                || payload.len() > PAYLOAD_BYTES
                || (*part + 1 < *parts && payload.len() != PAYLOAD_BYTES) =>
            {
                Err(ProtocolError::Malformed)
            }
            Self::ManifestRequest { part, .. } if *part >= MAX_MANIFEST_PARTS => {
                Err(ProtocolError::Malformed)
            }
            Self::Inputs { samples, .. }
                if samples.is_empty() || samples.len() > MAX_INPUT_SAMPLES =>
            {
                Err(ProtocolError::Malformed)
            }
            Self::Welcome { player, config, .. }
                if usize::from(*player) >= config.players.get() =>
            {
                Err(ProtocolError::Malformed)
            }
            Self::PeerQuery { players, .. } if players.len() > MAX_PEERS_PER_QUERY => {
                Err(ProtocolError::TooLarge)
            }
            Self::Ggrs {
                part,
                parts,
                payload,
                ..
            } if *parts == 0 || *parts > MAX_PARTS || *part >= *parts || payload.is_empty() => {
                Err(ProtocolError::Malformed)
            }
            Self::Ggrs { payload, .. } if payload.len() > PAYLOAD_BYTES => {
                Err(ProtocolError::TooLarge)
            }
            _ => Ok(()),
        }
    }
}
// Serde's Vec visitor accepts a length hint from the wire. Bound both that hint
// and incremental growth instead of trusting an arbitrary declared length.
pub(crate) struct Bounded<T, const N: usize>(pub Vec<T>);

/// Postcard encodes a byte slice like a `Vec<u8>`, but can copy it in bulk.
/// Check the borrowed input length before allocating an owned buffer.
pub(crate) fn bounded_bytes<'de, D: Deserializer<'de>, const N: usize>(
    deserializer: D,
) -> Result<Vec<u8>, D::Error> {
    struct BytesVisitor<const N: usize>;
    impl<const N: usize> Visitor<'_> for BytesVisitor<N> {
        type Value = Vec<u8>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "at most {N} bytes")
        }
        fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<Self::Value, E> {
            if bytes.len() > N {
                return Err(E::custom("collection exceeds packet limit"));
            }
            Ok(bytes.to_vec())
        }
    }
    deserializer.deserialize_bytes(BytesVisitor::<N>)
}

pub(crate) fn serialize_bytes<S: serde::Serializer>(
    bytes: &[u8],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_bytes(bytes)
}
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

fn peer_slots<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    Bounded::<_, MAX_PEERS_PER_QUERY>::deserialize(d).map(|value| value.0)
}
fn payload<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    Bounded::<_, PAYLOAD_BYTES>::deserialize(d).map(|value| value.0)
}
// Preserve IPv6 scope and flow information omitted by Serde's standard representation.
pub(crate) mod socket_address {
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
    #[test]
    fn bulk_bytes_keep_the_existing_wire_format_and_enforce_the_limit() {
        #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        struct Bulk(
            #[serde(
                serialize_with = "super::serialize_bytes",
                deserialize_with = "small_bytes"
            )]
            Vec<u8>,
        );
        fn small_bytes<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
            super::bounded_bytes::<_, 1024>(d)
        }
        for bytes in [
            vec![],
            vec![0, 1, 128, 255],
            vec![42; 127],
            vec![42; 128],
            vec![42; 1024],
        ] {
            let old = postcard::to_allocvec(&bytes).unwrap();
            let fast = postcard::to_allocvec(&Bulk(bytes.clone())).unwrap();
            assert_eq!(old, fast);
            assert_eq!(postcard::from_bytes::<Bulk>(&old).unwrap(), Bulk(bytes));
        }
        let oversized = postcard::to_allocvec(&vec![42_u8; 1025]).unwrap();
        assert!(postcard::from_bytes::<Bulk>(&oversized).is_err());
        let forged_length = postcard::to_allocvec(&usize::MAX).unwrap();
        assert!(postcard::from_bytes::<Bulk>(&forged_length).is_err());
    }
    use super::*;
    use nfm_sim::player::PlayerSelection;
    #[test]
    #[allow(clippy::too_many_lines)]
    fn discovery_and_fragment_packets_roundtrip_and_reject_truncation() {
        let packets = [
            Packet::CasualHello {
                session: 42,
                player: 255,
                nonce: u64::MAX,
                content: [17; 32],
                ready: true,
            },
            Packet::Join {
                nonce: u64::MAX,
                selection: PlayerSelection::default(),
            },
            Packet::Waiting {
                nonce: 2,
                joined: 1,
                players: nfm_sim::roster::PlayerCount::new(2).unwrap(),
            },
            Packet::Welcome {
                session: 1,
                nonce: 2,
                player: 1,
                config: MatchConfig::default(),
                started: true,
                content: [3; 32],
            },
            Packet::Ready {
                session: 1,
                nonce: 2,
                content: [3; 32],
            },
            Packet::Inputs {
                session: 1,
                player: 0,
                nonce: 2,
                samples: vec![
                    InputSample {
                        frame: 10,
                        input: nfm_sim::input::Input::NEUTRAL
                    };
                    MAX_INPUT_SAMPLES
                ],
            },
            Packet::Receipt {
                session: 1,
                nonce: 2,
                frame: 10,
                receipt: InputReceipt::Closed,
            },
            Packet::Clock {
                session: 1,
                nonce: 2,
                frame: 10,
                digest: 99,
                live_frame: Some(15),
            },
            Packet::Clock {
                session: 1,
                nonce: 2,
                frame: 0,
                digest: 99,
                live_frame: None,
            },
            Packet::PeerQuery {
                session: 1,
                nonce: 2,
                players: vec![0, 1],
            },
            Packet::PeerInfo {
                session: 1,
                player: 1,
                nonce: 2,
                address: "127.0.0.1:3456".parse().unwrap(),
            },
            Packet::PeerInfo {
                session: 1,
                player: 1,
                nonce: 2,
                address: SocketAddr::V6(std::net::SocketAddrV6::new(
                    std::net::Ipv6Addr::LOCALHOST,
                    3456,
                    77,
                    4,
                )),
            },
            Packet::Ggrs {
                session: u64::MAX,
                player: 255,
                nonce: u64::MAX,
                message: u32::MAX,
                part: 15,
                parts: 16,
                payload: vec![255; PAYLOAD_BYTES],
            },
        ];
        for packet in packets {
            let mut bytes = packet.encode().unwrap();
            assert!(bytes.len() <= MAX_PACKET);
            assert_eq!(Packet::decode(&bytes).unwrap(), packet);
            for length in 0..bytes.len() {
                assert!(Packet::decode(&bytes[..length]).is_err());
            }
            bytes.push(0);
            assert!(Packet::decode(&bytes).is_err());
        }
    }
    #[test]
    fn discovery_envelope_is_versioned() {
        assert_eq!(
            Packet::Join {
                nonce: 9,
                selection: PlayerSelection::default()
            }
            .encode()
            .unwrap(),
            b"NFMR\x94\x0c\x09\x00\x00\x00"
        );
    }
    #[test]
    fn rejects_invalid_versions_bounds_and_rosters() {
        let mut bytes = Packet::Join {
            nonce: 1,
            selection: PlayerSelection::default(),
        }
        .encode()
        .unwrap();
        for version in [VERSION - 1, VERSION + 1] {
            bytes[4] = version;
            assert_eq!(
                Packet::decode(&bytes),
                Err(ProtocolError::UnsupportedVersion)
            );
        }
        assert_eq!(
            Packet::decode(&[0; MAX_PACKET + 1]),
            Err(ProtocolError::TooLarge)
        );
        for packet in [
            Packet::Inputs {
                session: 1,
                player: 0,
                nonce: 2,
                samples: vec![],
            },
            Packet::Inputs {
                session: 1,
                player: 0,
                nonce: 2,
                samples: vec![
                    InputSample {
                        frame: 0,
                        input: nfm_sim::input::Input::NEUTRAL
                    };
                    MAX_INPUT_SAMPLES + 1
                ],
            },
            Packet::PeerQuery {
                session: 1,
                nonce: 2,
                players: vec![0; MAX_PEERS_PER_QUERY + 1],
            },
            Packet::Welcome {
                session: 1,
                nonce: 2,
                player: 2,
                config: MatchConfig::default(),
                started: false,
                content: [0; 32],
            },
            Packet::Ggrs {
                session: 1,
                player: 1,
                nonce: 2,
                message: 0,
                part: 0,
                parts: 0,
                payload: vec![0],
            },
            Packet::Ggrs {
                session: 1,
                player: 1,
                nonce: 2,
                message: 0,
                part: 1,
                parts: 1,
                payload: vec![0],
            },
            Packet::Ggrs {
                session: 1,
                player: 1,
                nonce: 2,
                message: 0,
                part: 0,
                parts: 1,
                payload: vec![0; PAYLOAD_BYTES + 1],
            },
        ] {
            assert!(packet.encode().is_err());
            let mut raw = b"NFMR".to_vec();
            raw.push(VERSION);
            raw.extend(postcard::to_allocvec(&packet).unwrap());
            assert!(Packet::decode(&raw).is_err());
        }
    }
    #[test]
    fn forged_collection_lengths_are_rejected_before_allocation() {
        struct ForgedLength;
        impl serde::Serialize for ForgedLength {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                serializer.serialize_seq(Some(usize::MAX))?.end()
            }
        }
        let mut bytes = b"NFMR".to_vec();
        bytes.push(VERSION);
        bytes.extend(postcard::to_allocvec(&(3_u8, 1_u64, 2_u64, ForgedLength)).unwrap());
        assert_eq!(Packet::decode(&bytes), Err(ProtocolError::Malformed));
        let mut inputs = b"NFMR".to_vec();
        inputs.push(VERSION);
        inputs.extend(postcard::to_allocvec(&(6_u8, 1_u64, 0_u8, 2_u64, ForgedLength)).unwrap());
        assert_eq!(Packet::decode(&inputs), Err(ProtocolError::Malformed));
    }
}
