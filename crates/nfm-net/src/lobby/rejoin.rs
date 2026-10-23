//! Bounded reconnect reservations, independent of gameplay rollback or authority.
use super::{
    Error, Member, Result,
    host::{Guest, Host},
};
use nfm_sim::player::PlayerSelection;
use serde::{Deserialize, Serialize};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

/// Private reconnect credentials. Keep this local, separate from shared room keys.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ticket {
    pub host: SocketAddr,
    pub local: u64,
    pub credential: String,
    pub key: Option<String>,
    pub spectating: bool,
    pub selection: PlayerSelection,
}
pub(super) struct Reservation {
    id: u64,
    credential: [u8; 32],
    member: Option<(usize, Member)>,
    pub expires: Instant,
}
impl Reservation {
    pub(super) fn transfer(&self) -> (u64, [u8; 32], Option<(usize, Member)>) {
        (self.id, self.credential, self.member.clone())
    }

    pub(super) fn consumes_capacity(&self, members: &[Member]) -> bool {
        self.member.is_some() && !members.iter().any(|m| m.id == self.id)
    }
    pub(super) fn verified(id: u64, credential: [u8; 32], member: Option<(usize, Member)>) -> Self {
        Self {
            id,
            credential,
            member,
            expires: Instant::now() + Duration::from_secs(120),
        }
    }
}
impl Host {
    pub(super) fn reserve(&mut self, guest: &Guest, now: Instant) {
        let (Some(id), Some(credential)) = (guest.id, &guest.credential) else {
            return;
        };
        self.reservations.retain(|r| r.id != id);
        if self.reservations.len() >= nfm_sim::roster::MAX_PLAYERS + 32 {
            self.reservations.remove(0);
        }
        self.reservations.push(Reservation {
            id,
            credential: *blake3::hash(credential.as_bytes()).as_bytes(),
            expires: now + Duration::from_secs(120),
            member: self
                .view
                .members
                .iter()
                .enumerate()
                .find(|(_, m)| m.id == id)
                .map(|(i, m)| (i, m.clone())),
        });
    }
    pub(super) fn accept_identity(
        &mut self,
        index: usize,
        id: u64,
        credential: &str,
        rejoining: bool,
        spectating: bool,
    ) -> Result<()> {
        if credential.len() != 32 || !credential.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Setup("invalid reconnect credential"));
        }
        let reserved = self.reservations.iter().position(|r| r.id == id);
        let active = self.guests.iter().position(|g| g.id == Some(id));
        if !rejoining {
            if !spectating
                && self.view.members.len()
                    + self
                        .reservations
                        .iter()
                        .filter(|r| r.consumes_capacity(&self.view.members))
                        .count()
                    >= self.view.settings.capacity.get()
            {
                return Err(Error::Setup(
                    "room slots are reserved for reconnecting players",
                ));
            }
            if reserved.is_some() || active.is_some() {
                return Err(Error::Setup("identity already belongs to this room"));
            }
            return Ok(());
        }
        let valid = reserved.is_some_and(|i| {
            self.reservations[i].credential == *blake3::hash(credential.as_bytes()).as_bytes()
        }) || active
            .is_some_and(|i| self.guests[i].credential.as_deref() == Some(credential));
        let role_matches = reserved
            .is_some_and(|i| self.reservations[i].member.is_none() == spectating)
            || active.is_some_and(|i| self.guests[i].spectating == spectating);
        if !valid || !role_matches {
            return Err(Error::Setup(
                "rejoin reservation expired or credentials do not match",
            ));
        }
        if let Some(active) = active {
            // Replace a stale TCP channel without changing indices in the polling loop.
            let old = &mut self.guests[active];
            old.id = None;
            old.channel.closed = true;
        }
        let member = reserved
            .and_then(|i| self.reservations.remove(i).member)
            .or_else(|| {
                self.view
                    .members
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.id == id)
                    .map(|(i, m)| (i, m.clone()))
            });
        self.view.spectators.retain(|old| *old != id);
        self.view.members.retain(|m| m.id != id);
        if let Some((position, mut member)) = member {
            member.ready = false;
            // hello performs endpoint validation and inserts the member. Preserve
            // selection here for the reconnecting client independently of its config.
            self.guests[index].restored = Some((position, member.selection));
        }
        Ok(())
    }
}
