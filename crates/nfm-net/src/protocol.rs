//! Bounded, versioned input packets. Physics state never crosses this boundary.
use crate::config::{MatchConfig, Routing};
use nfm_sim::{input::Input, roster::PlayerCount};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};

pub const VERSION: u8 = 6;
pub const MAX_FRAMES: usize = 32;
pub const MAX_PACKET: usize = 1200;
const MAGIC: &[u8; 4] = b"NFMR";

#[derive(Clone, Debug, PartialEq, Eq)]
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
        frames: Vec<(u32, Input)>,
    },
    Authority {
        session: u64,
        frames: Vec<(u32, Vec<Input>)>,
    },
    PeerQuery {
        session: u64,
        nonce: u64,
        players: Vec<u8>,
    },
    PeerInfo {
        session: u64,
        player: u8,
        nonce: u64,
        address: SocketAddr,
    },
    PeerInputs {
        session: u64,
        player: u8,
        nonce: u64,
        frames: Vec<(u32, Input)>,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    Malformed,
    UnsupportedVersion,
    TooLarge,
}
impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ProtocolError {}

/// The input count changes packet capacity; never fragment a frame across UDP datagrams.
#[must_use]
pub fn authority_batch_size(players: PlayerCount) -> usize {
    ((MAX_PACKET - 17) / (4 + players.get())).min(MAX_FRAMES)
}

impl Packet {
    /// # Errors
    /// Rejects invalid rosters/slots, inconsistent frame lengths, and oversized batches.
    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        let mut out = Vec::with_capacity(MAX_PACKET);
        out.extend_from_slice(MAGIC);
        out.push(VERSION);
        match self {
            Self::Hello { nonce } => {
                out.push(0);
                put64(&mut out, *nonce);
            }
            Self::Welcome {
                session,
                nonce,
                player,
                config,
                started,
                content,
            } => {
                if usize::from(*player) >= config.players.get() {
                    return Err(ProtocolError::Malformed);
                }
                out.push(1);
                put64(&mut out, *session);
                put64(&mut out, *nonce);
                out.push(*player);
                put16(
                    &mut out,
                    u16::try_from(config.players.get()).map_err(|_| ProtocolError::Malformed)?,
                );
                out.push(match config.routing {
                    Routing::Direct => 0,
                    Routing::Relay => 1,
                });
                out.push(u8::from(*started));
                out.extend_from_slice(content);
            }
            Self::Ready {
                session,
                nonce,
                content,
            } => {
                put_ready(&mut out, *session, *nonce, content);
            }
            Self::Inputs {
                session,
                nonce,
                ack,
                frames,
            } => {
                out.push(2);
                put64(&mut out, *session);
                put64(&mut out, *nonce);
                put32(&mut out, ack.unwrap_or(u32::MAX));
                put_inputs(&mut out, frames)?;
            }
            Self::Authority { session, frames } => {
                out.push(3);
                put64(&mut out, *session);
                put_authority(&mut out, frames)?;
            }
            Self::PeerQuery {
                session,
                nonce,
                players,
            } => {
                out.push(4);
                put64(&mut out, *session);
                put64(&mut out, *nonce);
                put_count(&mut out, players.len())?;
                out.extend_from_slice(players);
            }
            Self::PeerInfo {
                session,
                player,
                nonce,
                address,
            } => {
                out.push(5);
                put64(&mut out, *session);
                out.push(*player);
                put64(&mut out, *nonce);
                put_address(&mut out, *address);
            }
            Self::PeerInputs {
                session,
                player,
                nonce,
                frames,
            } => {
                out.push(6);
                put64(&mut out, *session);
                out.push(*player);
                put64(&mut out, *nonce);
                put_inputs(&mut out, frames)?;
            }
        }
        if out.len() > MAX_PACKET {
            return Err(ProtocolError::TooLarge);
        }
        Ok(out)
    }
    /// # Errors
    /// Rejects malformed/truncated data, unknown versions/controls, or trailing bytes.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_PACKET {
            return Err(ProtocolError::TooLarge);
        }
        let mut r = Reader(bytes);
        if r.take(4)? != MAGIC {
            return Err(ProtocolError::Malformed);
        }
        if r.byte()? != VERSION {
            return Err(ProtocolError::UnsupportedVersion);
        }
        let packet = match r.byte()? {
            0 => Self::Hello { nonce: r.u64()? },
            1 => read_welcome(&mut r)?,
            2 => {
                let session = r.u64()?;
                let nonce = r.u64()?;
                let ack = r.u32()?;
                Self::Inputs {
                    session,
                    nonce,
                    ack: if ack == u32::MAX { None } else { Some(ack) },
                    frames: r.inputs()?,
                }
            }
            3 => {
                let session = r.u64()?;
                Self::Authority {
                    session,
                    frames: read_authority(&mut r)?,
                }
            }
            4 => {
                let session = r.u64()?;
                let nonce = r.u64()?;
                let count = r.count()?;
                Self::PeerQuery {
                    session,
                    nonce,
                    players: r.take(count)?.to_vec(),
                }
            }
            5 => {
                let session = r.u64()?;
                let player = r.byte()?;
                let nonce = r.u64()?;
                Self::PeerInfo {
                    session,
                    player,
                    nonce,
                    address: r.address()?,
                }
            }
            6 => {
                let session = r.u64()?;
                let player = r.byte()?;
                let nonce = r.u64()?;
                Self::PeerInputs {
                    session,
                    player,
                    nonce,
                    frames: r.inputs()?,
                }
            }
            7 => Self::Ready {
                session: r.u64()?,
                nonce: r.u64()?,
                content: r
                    .take(32)?
                    .try_into()
                    .map_err(|_| ProtocolError::Malformed)?,
            },
            _ => return Err(ProtocolError::Malformed),
        };
        if !r.0.is_empty() {
            return Err(ProtocolError::Malformed);
        }
        Ok(packet)
    }
}
fn read_welcome(r: &mut Reader<'_>) -> Result<Packet, ProtocolError> {
    let session = r.u64()?;
    let nonce = r.u64()?;
    let player = r.byte()?;
    let players = PlayerCount::new(usize::from(r.u16()?)).map_err(|_| ProtocolError::Malformed)?;
    let routing = match r.byte()? {
        0 => Routing::Direct,
        1 => Routing::Relay,
        _ => return Err(ProtocolError::Malformed),
    };
    let started = r.byte()?;
    if usize::from(player) >= players.get() || started > 1 {
        return Err(ProtocolError::Malformed);
    }
    Ok(Packet::Welcome {
        session,
        nonce,
        player,
        config: MatchConfig { players, routing },
        started: started == 1,
        content: r
            .take(32)?
            .try_into()
            .map_err(|_| ProtocolError::Malformed)?,
    })
}
fn put_ready(out: &mut Vec<u8>, session: u64, nonce: u64, content: &[u8; 32]) {
    out.push(7);
    put64(out, session);
    put64(out, nonce);
    out.extend_from_slice(content);
}
fn put_authority(out: &mut Vec<u8>, frames: &[(u32, Vec<Input>)]) -> Result<(), ProtocolError> {
    let count = frames.first().ok_or(ProtocolError::Malformed)?.1.len();
    let players = PlayerCount::new(count).map_err(|_| ProtocolError::Malformed)?;
    if frames.len() > authority_batch_size(players) {
        return Err(ProtocolError::TooLarge);
    }
    put16(
        out,
        u16::try_from(count).map_err(|_| ProtocolError::Malformed)?,
    );
    put_count(out, frames.len())?;
    for (frame, inputs) in frames {
        if inputs.len() != count {
            return Err(ProtocolError::Malformed);
        }
        put32(out, *frame);
        for input in inputs {
            out.push(input.bits());
        }
    }
    Ok(())
}
fn read_authority(r: &mut Reader<'_>) -> Result<Vec<(u32, Vec<Input>)>, ProtocolError> {
    let players = PlayerCount::new(usize::from(r.u16()?)).map_err(|_| ProtocolError::Malformed)?;
    let count = r.count()?;
    if count == 0 || count > authority_batch_size(players) {
        return Err(ProtocolError::Malformed);
    }
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        let frame = r.u32()?;
        let mut inputs = Vec::with_capacity(players.get());
        for _ in 0..players.get() {
            inputs.push(r.input()?);
        }
        frames.push((frame, inputs));
    }
    Ok(frames)
}
fn put16(out: &mut Vec<u8>, n: u16) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn put32(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn put64(out: &mut Vec<u8>, n: u64) {
    out.extend_from_slice(&n.to_le_bytes());
}
fn put_count(out: &mut Vec<u8>, count: usize) -> Result<(), ProtocolError> {
    if count > MAX_FRAMES {
        return Err(ProtocolError::TooLarge);
    }
    out.push(u8::try_from(count).map_err(|_| ProtocolError::TooLarge)?);
    Ok(())
}
fn put_inputs(out: &mut Vec<u8>, frames: &[(u32, Input)]) -> Result<(), ProtocolError> {
    put_count(out, frames.len())?;
    for (frame, input) in frames {
        put32(out, *frame);
        out.push(input.bits());
    }
    Ok(())
}
fn put_address(out: &mut Vec<u8>, address: SocketAddr) {
    match address {
        SocketAddr::V4(a) => {
            out.push(4);
            out.extend_from_slice(&a.ip().octets());
            put16(out, a.port());
        }
        SocketAddr::V6(a) => {
            out.push(6);
            out.extend_from_slice(&a.ip().octets());
            put16(out, a.port());
            put32(out, a.flowinfo());
            put32(out, a.scope_id());
        }
    }
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ProtocolError> {
        if self.0.len() < n {
            return Err(ProtocolError::Malformed);
        }
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, ProtocolError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, ProtocolError> {
        Ok(u16::from_le_bytes(
            self.take(2)?
                .try_into()
                .map_err(|_| ProtocolError::Malformed)?,
        ))
    }
    fn u32(&mut self) -> Result<u32, ProtocolError> {
        Ok(u32::from_le_bytes(
            self.take(4)?
                .try_into()
                .map_err(|_| ProtocolError::Malformed)?,
        ))
    }
    fn u64(&mut self) -> Result<u64, ProtocolError> {
        Ok(u64::from_le_bytes(
            self.take(8)?
                .try_into()
                .map_err(|_| ProtocolError::Malformed)?,
        ))
    }
    fn input(&mut self) -> Result<Input, ProtocolError> {
        Input::from_bits(self.byte()?).ok_or(ProtocolError::Malformed)
    }
    fn count(&mut self) -> Result<usize, ProtocolError> {
        let n = usize::from(self.byte()?);
        if n > MAX_FRAMES {
            Err(ProtocolError::TooLarge)
        } else {
            Ok(n)
        }
    }
    fn inputs(&mut self) -> Result<Vec<(u32, Input)>, ProtocolError> {
        let count = self.count()?;
        (0..count)
            .map(|_| Ok((self.u32()?, self.input()?)))
            .collect()
    }
    fn address(&mut self) -> Result<SocketAddr, ProtocolError> {
        match self.byte()? {
            4 => {
                let ip = Ipv4Addr::from(
                    <[u8; 4]>::try_from(self.take(4)?).map_err(|_| ProtocolError::Malformed)?,
                );
                Ok((ip, self.u16()?).into())
            }
            6 => {
                let ip = Ipv6Addr::from(
                    <[u8; 16]>::try_from(self.take(16)?).map_err(|_| ProtocolError::Malformed)?,
                );
                Ok(SocketAddr::V6(SocketAddrV6::new(
                    ip,
                    self.u16()?,
                    self.u32()?,
                    self.u32()?,
                )))
            }
            _ => Err(ProtocolError::Malformed),
        }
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
                address: "[::1]:12345".parse().unwrap(),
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
        *bytes.last_mut().unwrap() = 128;
        assert_eq!(Packet::decode(&bytes), Err(ProtocolError::Malformed));
        assert_eq!(
            Packet::decode(&[0; MAX_PACKET + 1]),
            Err(ProtocolError::TooLarge)
        );
    }
    #[test]
    fn every_supported_roster_fits_the_datagram_budget() {
        for count in 1..=nfm_sim::roster::MAX_PLAYERS {
            let players = PlayerCount::new(count).unwrap();
            let frame = vec![Input::NEUTRAL; count];
            let frames = (0..authority_batch_size(players))
                .map(|i| (u32::try_from(i).unwrap(), frame.clone()))
                .collect();
            let packet = Packet::Authority { session: 1, frames };
            let bytes = packet.encode().unwrap();
            assert!(bytes.len() <= MAX_PACKET);
            assert_eq!(Packet::decode(&bytes).unwrap(), packet);
        }
    }
}
