//! One vote per term over the last committed driver configuration.
use super::{Certificate, Replica, Request};
use std::collections::BTreeSet;
#[derive(Default)]
pub(super) struct Ballot {
    pub term: u64,
    pub vote: Option<u64>,
    pub grants: BTreeSet<u64>,
}
impl Ballot {
    pub fn grant(&mut self, request: &Request, replica: &Replica) -> bool {
        if request.base != replica.id()
            || request.term <= replica.epoch
            || !replica.voter(request.candidate.nonce)
            || !replica
                .view
                .members
                .iter()
                .any(|m| m.id == request.candidate.nonce && m.address == request.candidate.address)
            || request.candidate.nonce == replica.primary.nonce
            || !replica.auth(request.candidate.nonce, &request.credential)
            || request.term < self.term
        {
            return false;
        }
        if request.term > self.term {
            self.term = request.term;
            self.vote = None;
            self.grants.clear();
        }
        if self.vote.is_some_and(|id| id != request.candidate.nonce) {
            return false;
        }
        self.vote = Some(request.candidate.nonce);
        true
    }
    pub fn certificate(
        &self,
        replica: &Replica,
        leader: crate::peer::Endpoint,
    ) -> Option<Certificate> {
        (self.vote == Some(leader.nonce) && self.grants.len() > replica.voters() / 2).then(|| {
            Certificate {
                base: replica.id(),
                term: self.term,
                leader,
                voters: self.grants.iter().copied().collect(),
            }
        })
    }
}
impl Certificate {
    pub(super) fn valid(&self, replica: &Replica) -> bool {
        let voters: BTreeSet<_> = self.voters.iter().copied().collect();
        self.base == replica.id()
            && self.term > replica.epoch
            && replica.voter(self.leader.nonce)
            && self.leader.nonce != replica.primary.nonce
            && voters.len() == self.voters.len()
            && voters.len() > replica.voters() / 2
            && voters.iter().all(|id| replica.voter(*id))
            && replica
                .view
                .members
                .iter()
                .any(|m| m.id == self.leader.nonce && m.address == self.leader.address)
    }
}
