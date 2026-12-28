//! Replicated waiting-room state and majority-certified replacement of a P2P listener.
use crate::link::{Listener as TcpListener, Network, Route};
mod ballot;
mod election;
mod install;
mod primary;
#[cfg(test)]
mod tests;
use super::{Channel, Endpoint, Error, Frame, Kind, PlayerCount, Result, View};
use ballot::Ballot;
pub(super) use primary::Primary;
use serde::{Deserialize, Serialize};
use std::time::Instant;
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Replica {
    pub key: [u8; 32],
    pub room: u64,
    pub epoch: u64,
    pub primary: Endpoint,
    pub view: View,
    #[serde(deserialize_with = "verifiers")]
    pub verifiers: Vec<(u64, [u8; 32])>,
    pub frozen: bool,
    pub payload: Option<Payload>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Payload {
    pub players: PlayerCount,
    #[serde(
        deserialize_with = "crate::shared_content::deserialize",
        serialize_with = "crate::protocol::serialize_bytes"
    )]
    pub bytes: crate::SharedContent,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Request {
    pub base: [u8; 32],
    pub term: u64,
    pub candidate: Endpoint,
    pub credential: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Certificate {
    pub base: [u8; 32],
    pub term: u64,
    pub leader: Endpoint,
    #[serde(deserialize_with = "voters")]
    pub voters: Vec<u64>,
}
fn voters<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<u64>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
fn verifiers<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<(u64, [u8; 32])>, D::Error> {
    crate::protocol::Bounded::<_, 288>::deserialize(d).map(|v| v.0)
}
impl Replica {
    pub fn id(&self) -> [u8; 32] {
        self.key
    }
    pub fn digest(&self) -> [u8; 32] {
        // Hash the potentially large asset bundle separately from small roster metadata.
        let payload = self.payload.as_ref().map(|p| (p.players, p.bytes.hash()));
        *blake3::hash(
            &postcard::to_allocvec(&(
                self.room,
                self.epoch,
                self.primary,
                &self.view,
                &self.verifiers,
                self.frozen,
                payload,
            ))
            .expect("serializable replica"),
        )
        .as_bytes()
    }
    pub fn voter(&self, id: u64) -> bool {
        !self.view.departed.contains(&id) && self.view.members.iter().any(|m| m.id == id)
    }
    pub fn voters(&self) -> usize {
        self.view
            .members
            .iter()
            .filter(|m| self.voter(m.id))
            .count()
    }
    pub fn auth(&self, id: u64, credential: &str) -> bool {
        credential.len() == 32
            && self.verifiers.iter().any(|(peer, hash)| {
                *peer == id && hash == blake3::hash(credential.as_bytes()).as_bytes()
            })
    }
}
pub(super) struct Recovery {
    network: Network,
    pub standby: Option<TcpListener>,
    pub prepared: Option<Replica>,
    pub committed: Option<Replica>,
    pub decision: Option<Certificate>,
    pub active: bool,
    ballot: Ballot,
    incoming: Vec<(Channel, Instant, Option<u64>)>,
    outgoing: Vec<election::Outbound>,
    next_election: Option<Instant>,
}
impl Recovery {
    pub(super) fn message(
        &mut self,
        frame: Frame,
        local: u64,
        now: Instant,
        channel: &mut Channel,
    ) -> Result<Option<Frame>> {
        match frame {
            Frame::ReplicaPrepare(replica) => {
                let id = self.prepare(*replica, local)?;
                channel.queue(&Frame::ReplicaAck(id))?;
            }
            Frame::Nominate {
                base,
                term,
                candidate,
                credential,
            } => {
                self.nominate(local, base, term, candidate, credential.as_deref(), now)?;
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
    pub fn new_on(network: Network, address: Route) -> Result<Self> {
        let standby = network.listen(address)?;
        Ok(Self {
            network,
            standby: Some(standby),
            prepared: None,
            committed: None,
            decision: None,
            active: false,
            ballot: Ballot::default(),
            incoming: Vec::new(),
            outgoing: Vec::new(),
            next_election: None,
        })
    }
    pub fn prepare(&mut self, replica: Replica, local: u64) -> Result<[u8; 32]> {
        replica.view.validate(local)?;
        if replica.digest() != replica.key {
            return Err(Error::InvalidManifest);
        }
        if replica.view.kind != Kind::Casual
            || !replica.voter(replica.primary.nonce)
                && replica
                    .view
                    .spectators
                    .iter()
                    .all(|id| *id != replica.primary.nonce)
            || replica.verifiers.len() > 288
        {
            return Err(Error::InvalidManifest);
        }
        let id = replica.id();
        self.prepared = Some(replica);
        Ok(id)
    }
    pub fn commit(&mut self, id: [u8; 32]) -> Result<()> {
        if self.committed.as_ref().is_some_and(|r| r.id() == id) {
            return Ok(());
        }
        let replica = self
            .prepared
            .take()
            .filter(|r| r.id() == id)
            .ok_or(Error::MatchChanged)?;
        self.committed = Some(replica);
        Ok(())
    }
    pub fn lost_primary(&mut self, now: Instant) -> bool {
        // Bluetooth guests cannot reach each other after losing the listener.
        if self.network.uses_relay() || self.committed.is_none() {
            return false;
        }
        self.active = true;
        self.next_election.get_or_insert(now);
        true
    }
}
