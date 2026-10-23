use super::{Certificate, Endpoint, Frame, Payload, Replica};
use crate::lobby::{Kind, host::Host};
use std::collections::{BTreeMap, BTreeSet};
pub(in crate::lobby) struct Primary {
    pub room: u64,
    pub epoch: u64,
    pub dirty: bool,
    pub prepared: Option<Replica>,
    pub committed: Option<Replica>,
    pub verifiers: BTreeMap<u64, [u8; 32]>,
    pub certificate: Option<(Replica, Certificate)>,
    pub acks: BTreeSet<u64>,
}
impl Primary {
    pub fn new(local: u64) -> Self {
        Self {
            room: local,
            epoch: 1,
            dirty: true,
            prepared: None,
            committed: None,
            verifiers: BTreeMap::new(),
            certificate: None,
            acks: BTreeSet::new(),
        }
    }
    pub fn ack(&mut self, peer: u64, id: [u8; 32]) {
        if self.prepared.as_ref().is_some_and(|r| r.id() == id) {
            self.acks.insert(peer);
        }
    }
    fn commit(&mut self) {
        let Some(replica) = &self.prepared else {
            return;
        };
        if !replica
            .view
            .members
            .iter()
            .filter(|m| replica.voter(m.id))
            .all(|m| self.acks.contains(&m.id))
        {
            return;
        }
        if self.committed.as_ref().is_some_and(|old| {
            old.voters() > 0
                && old
                    .view
                    .members
                    .iter()
                    .filter(|m| old.voter(m.id) && self.acks.contains(&m.id))
                    .count()
                    <= old.voters() / 2
        }) {
            return;
        }
        self.committed = Some(replica.clone());
    }
    pub fn frame(
        &self,
        peer: u64,
        prepared: &mut Option<[u8; 32]>,
        committed: &mut Option<[u8; 32]>,
    ) -> Option<Frame> {
        if let Some(replica) = &self.committed
            && *committed != Some(replica.id())
            && (replica.view.members.iter().any(|m| m.id == peer)
                || replica.view.spectators.contains(&peer))
        {
            if *prepared != Some(replica.id()) {
                *prepared = Some(replica.id());
                return Some(Frame::ReplicaPrepare(Box::new(replica.clone())));
            }
            *committed = Some(replica.id());
            return Some(Frame::ReplicaCommit(replica.id()));
        }
        if let Some(replica) = &self.prepared
            && *prepared != Some(replica.id())
            && (replica.view.members.iter().any(|m| m.id == peer)
                || replica.view.spectators.contains(&peer))
        {
            *prepared = Some(replica.id());
            return Some(Frame::ReplicaPrepare(Box::new(replica.clone())));
        }
        None
    }
}
impl Host {
    pub(in crate::lobby) fn has_quorum(&self) -> bool {
        if self.view.kind != Kind::Casual {
            return true;
        }
        self.primary.committed.as_ref().is_none_or(|replica| {
            replica.voters() == 0
                || replica
                    .view
                    .members
                    .iter()
                    .filter(|m| {
                        replica.voter(m.id)
                            && (self.local == Some(m.id)
                                || self.guests.iter().any(|g| g.id == Some(m.id)))
                    })
                    .count()
                    > replica.voters() / 2
        })
    }
    pub(in crate::lobby) fn prepare_replica(&mut self) {
        if self.view.kind != Kind::Casual || !self.primary.dirty {
            return;
        }
        let Some(local) = self.local else {
            return;
        };
        self.primary.dirty = false;
        let mut view = self.view.clone();
        if self.manifest.is_none() {
            for m in &mut view.members {
                m.ready = false;
            }
        }
        let payload = self
            .manifest
            .as_ref()
            .and_then(|bytes| {
                view.players().ok().map(|players| Payload {
                    players,
                    bytes: bytes.clone(),
                })
            })
            .or_else(|| {
                self.content.as_ref().map(|(players, bytes)| Payload {
                    players: *players,
                    bytes: bytes.clone(),
                })
            });
        // Retain only current participants; sequential joins must not grow the
        // replicated credential index beyond the bounded room roster.
        self.primary.verifiers.retain(|id, _| {
            view.members.iter().any(|m| m.id == *id) || view.spectators.contains(id)
        });
        let mut replica = Replica {
            key: [0; 32],
            room: self.primary.room,
            epoch: self.primary.epoch,
            primary: Endpoint {
                nonce: local,
                address: self.bind,
            },
            view,
            verifiers: self
                .primary
                .verifiers
                .iter()
                .map(|(id, hash)| (*id, *hash))
                .collect(),
            frozen: self.manifest.is_some(),
            payload,
        };
        replica.key = replica.digest();
        if self
            .primary
            .prepared
            .as_ref()
            .is_none_or(|r| r.id() != replica.id())
        {
            self.primary.prepared = Some(replica);
            self.primary.acks.clear();
        }
        self.primary.acks.insert(local);
    }
    pub(in crate::lobby) fn commit_replica(&mut self) {
        self.primary.commit();
    }
}
