//! Planned moves are fenced at the source before preparation. Once Commit is
//! sent, only the destination can own the room; retries never restore the source.
use crate::{
    room::{Command, RoomHandle},
    service::{Result, Service},
};
use nfm_net::{
    config::MatchConfig,
    lobby::{
        Settings,
        transfer::{Destination, Transfer as LobbyState},
    },
    region::{Event, Transfer},
    rooms::Room,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize)]
struct Payload {
    lobby: LobbyState,
    config: MatchConfig,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Offering,
    Committing,
    Aborting,
}
pub(super) struct Outgoing {
    to: u64,
    room: u64,
    payload: Vec<u8>,
    prepared: Option<Room>,
    phase: Phase,
    retry: Instant,
}
pub(super) struct Incoming {
    from: u64,
    room: Room,
    handle: RoomHandle,
}
#[derive(Default)]
pub(super) struct Handoffs {
    pub outgoing: BTreeMap<u64, Outgoing>,
    pub incoming: BTreeMap<u64, Incoming>,
}
impl Service {
    /// Stop creating rooms and move waiting rooms to a connected regional peer.
    /// Active races finish on this instance before returning and moving.
    /// # Errors
    /// Rejects an absent, draining or unreachable destination.
    pub fn drain_to(&mut self, destination: u64) -> Result<()> {
        if let Some(current) = self.drain {
            return if current == destination {
                Ok(())
            } else {
                Err("a drain is already in progress".into())
            };
        }
        if !self.handoffs.incoming.is_empty() {
            return Err("finish incoming room transfers before draining".into());
        }
        let node = self
            .region
            .as_mut()
            .ok_or("regional configuration is required for draining")?;
        let peer = node
            .peers()
            .into_iter()
            .find(|p| p.id == destination && !p.draining)
            .ok_or("drain destination is unavailable")?;
        let occupied = node
            .directory()
            .iter()
            .filter(|r| r.server == peer.public)
            .count();
        if occupied + self.rooms.len() > nfm_net::rooms::MAX_ROOMS {
            return Err("drain destination lacks room capacity".into());
        }
        tracing::info!(destination=%peer.public,rooms=self.rooms.len(),"server draining");
        self.drain = Some(destination);
        node.set_draining(true);
        self.directory.redirect_to(peer.public);
        for room in self.rooms.values() {
            room.drain();
        }
        Ok(())
    }
    /// Choose a connected, nondraining regional instance.
    /// # Errors
    /// Reports a region with no available destination.
    pub fn drain(&mut self) -> Result<()> {
        if self.drain.is_some() {
            return Ok(());
        }
        let id = self
            .region
            .as_ref()
            .and_then(|n| {
                let rooms = n.directory();
                n.peers()
                    .into_iter()
                    .filter(|p| !p.draining)
                    .map(|p| {
                        let count = rooms.iter().filter(|r| r.server == p.public).count();
                        (p, count)
                    })
                    .filter(|(_, count)| count + self.rooms.len() <= nfm_net::rooms::MAX_ROOMS)
                    .min_by_key(|(_, count)| *count)
                    .map(|(peer, _)| peer)
            })
            .ok_or("no regional destination available")?
            .id;
        self.drain_to(id)
    }
    #[must_use]
    pub fn is_drained(&self) -> bool {
        self.rooms.is_empty()
            && self.handoffs.outgoing.is_empty()
            && self.handoffs.incoming.is_empty()
            && self.directory.connections() == 0
    }
    pub(super) fn poll_handoffs(&mut self, now: Instant) -> Result<()> {
        let Some(node) = &mut self.region else {
            return Ok(());
        };
        node.poll(now)?;
        let mut events = Vec::new();
        while let Some(event) = node.take_event() {
            events.push(event);
        }
        for Event::Transfer { from, message } in events {
            self.transfer_event(from, message, now)?;
        }
        if let Some(to) = self.drain {
            for (id, room) in &self.rooms {
                if let Some(lobby) = room.take_transfer() {
                    let payload = postcard::to_allocvec(&Payload {
                        lobby,
                        config: room.config,
                    })?;
                    self.handoffs.outgoing.insert(
                        nfm_net::identity::new_nonce()?,
                        Outgoing {
                            to,
                            room: *id,
                            payload,
                            prepared: None,
                            phase: Phase::Offering,
                            retry: now,
                        },
                    );
                }
            }
        }
        let node = self.region.as_mut().unwrap();
        for (id, move_) in &mut self.handoffs.outgoing {
            if now < move_.retry {
                continue;
            }
            move_.retry = now + Duration::from_secs(1);
            if move_.phase == Phase::Offering && !self.rooms.contains_key(&move_.room) {
                move_.phase = Phase::Aborting;
            }
            let message = if move_.phase == Phase::Aborting {
                Transfer::Abort { id: *id }
            } else if move_.phase == Phase::Committing {
                Transfer::Commit { id: *id }
            } else {
                Transfer::Offer {
                    id: *id,
                    room: self.rooms[&move_.room].summary().clone(),
                    state: move_.payload.clone(),
                }
            };
            let _ = node.send(move_.to, message);
        }
        Ok(())
    }
    fn transfer_event(&mut self, from: u64, message: Transfer, now: Instant) -> Result<()> {
        match message {
            Transfer::Offer { id, room, state } => self.offer(from, id, &room, &state),

            Transfer::Prepared { id, room } => {
                if let Some(out) = self.handoffs.outgoing.get_mut(&id)
                    && out.to == from
                    && out.phase == Phase::Offering
                    && room.id == out.room
                    && self.region.as_ref().is_some_and(|n| {
                        n.peers()
                            .iter()
                            .any(|p| p.id == from && p.public == room.server)
                    })
                    && self
                        .rooms
                        .get(&out.room)
                        .is_some_and(|r| r.summary().key == room.key)
                    && self
                        .rooms
                        .get(&out.room)
                        .is_some_and(|r| room.generation == r.summary().generation + 1)
                {
                    out.prepared = Some(room);
                    out.phase = Phase::Committing;
                    out.retry = now;
                }
            }
            Transfer::Commit { id } => self.commit_import(from, id)?,
            Transfer::Committed { id } => {
                if self
                    .handoffs
                    .outgoing
                    .get(&id)
                    .is_some_and(|out| out.to == from && out.phase == Phase::Committing)
                {
                    let out = self.handoffs.outgoing.remove(&id).unwrap();
                    let room = out
                        .prepared
                        .ok_or("destination commit lacks prepared room")?;
                    if let Some(source) = self.rooms.get_mut(&out.room)
                        && let Err(error) = source.command(Command::Redirect(Destination {
                            room: room.address,
                            server: room.server,
                        }))
                    {
                        tracing::debug!(%error,"source room closed before forwarding clients");
                    }
                    tracing::info!(room=room.id,destination=%room.server,"room ownership migrated");
                }
            }
            Transfer::Rejected { id, reason } => {
                if self
                    .handoffs
                    .outgoing
                    .get(&id)
                    .is_some_and(|out| out.to == from && out.phase == Phase::Offering)
                {
                    tracing::warn!(%reason,"room migration preparation rejected; retrying");
                }
            }
            Transfer::Abort { id } => {
                if self
                    .handoffs
                    .incoming
                    .get(&id)
                    .is_some_and(|m| m.from == from)
                {
                    self.handoffs.incoming.remove(&id);
                }
                if !self.rooms.values().any(|r| r.imported == Some((from, id))) {
                    let _ = self
                        .region
                        .as_mut()
                        .unwrap()
                        .send(from, Transfer::Aborted { id });
                }
            }
            Transfer::Aborted { id } => {
                if self
                    .handoffs
                    .outgoing
                    .get(&id)
                    .is_some_and(|m| m.to == from && m.phase == Phase::Aborting)
                {
                    self.handoffs.outgoing.remove(&id);
                }
            }
        }
        Ok(())
    }
    fn commit_import(&mut self, from: u64, id: u64) -> Result<()> {
        if self
            .handoffs
            .incoming
            .get(&id)
            .is_some_and(|m| m.from == from)
        {
            let mut incoming = self.handoffs.incoming.remove(&id).unwrap();
            incoming.handle.command(Command::Activate)?;
            incoming.handle.imported = Some((from, id));
            self.rooms.insert(incoming.room.id, incoming.handle);
        }
        // Publish the higher generation before acknowledging commit.
        // The source can then withdraw its old listing without a gap.
        self.publish_directory()?;
        if self.rooms.values().any(|r| r.imported == Some((from, id))) {
            let _ = self
                .region
                .as_mut()
                .unwrap()
                .send(from, Transfer::Committed { id });
        }
        Ok(())
    }
    fn offer(&mut self, from: u64, id: u64, room: &Room, state: &[u8]) {
        if let Some(incoming) = self.handoffs.incoming.get(&id) {
            if incoming.from == from {
                let response = Transfer::Prepared {
                    id,
                    room: incoming.room.clone(),
                };
                let _ = self.region.as_mut().unwrap().send(from, response);
            }
            return;
        }
        if self.rooms.values().any(|r| r.imported == Some((from, id))) {
            let _ = self
                .region
                .as_mut()
                .unwrap()
                .send(from, Transfer::Committed { id });
            return;
        }
        let result = self.prepare_import(from, id, room, state);
        let response = match result {
            Ok(room) => Transfer::Prepared { id, room },
            Err(e) => Transfer::Rejected {
                id,
                reason: e.to_string(),
            },
        };
        let _ = self.region.as_mut().unwrap().send(from, response);
    }
    fn prepare_import(&mut self, from: u64, id: u64, room: &Room, state: &[u8]) -> Result<Room> {
        if self.drain.is_some()
            || self.rooms.contains_key(&room.id)
            || self.rooms.len() + self.handoffs.incoming.len() >= nfm_net::rooms::MAX_ROOMS
        {
            return Err("destination cannot admit this room".into());
        }
        if !self.region.as_ref().is_some_and(|n| {
            n.peers()
                .iter()
                .any(|p| p.id == from && p.public == room.server)
        }) {
            return Err("room transfer does not match its regional owner".into());
        }
        let payload: Payload = postcard::from_bytes(state)?;
        let mut lobby = self.bind_room(Settings::default(), 0, room.key.clone(), room.listed)?;
        lobby.install_transfer(payload.lobby)?;
        // Installed rooms remain fenced until the source commits ownership.
        let handle = RoomHandle::spawn(
            room.id,
            room.generation + 1,
            self.public_addr()?,
            lobby,
            payload.config,
        )?;
        let imported = handle.summary().clone();
        self.handoffs.incoming.insert(
            id,
            Incoming {
                from,
                room: imported.clone(),
                handle,
            },
        );
        Ok(imported)
    }
}
