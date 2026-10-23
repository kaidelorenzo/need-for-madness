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
    region::{Event, Node, Transfer},
    rooms::Room,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize)]
struct Payload {
    lobby: LobbyState,
    config: MatchConfig,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Queued,
    Retargeting,
    Offering,
    Committing,
    Aborting,
}
pub(super) struct Outgoing {
    to: Option<u64>,
    room: u64,
    original: Room,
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
pub(super) struct Drain {
    destination: Option<u64>,
}
#[derive(Default)]
pub(super) struct Handoffs {
    pub outgoing: BTreeMap<u64, Outgoing>,
    pub incoming: BTreeMap<u64, Incoming>,
    cancelled: BTreeSet<(u64, u64)>,
}
impl Service {
    /// Stop admission immediately. Already prepared transfers finish before
    /// moving onward; rooms that have not committed may choose another peer.
    /// # Errors
    /// Rejects an unavailable destination or missing regional configuration.
    pub fn drain_to(&mut self, destination: u64) -> Result<()> {
        let node = self
            .region
            .as_ref()
            .ok_or("regional configuration is required for draining")?;
        if !node
            .peers()
            .iter()
            .any(|p| p.id == destination && !p.draining && node.connected(p.id))
        {
            return Err("drain destination is unavailable".into());
        }
        self.begin_drain()?;
        self.drain = Some(Drain {
            destination: Some(destination),
        });
        self.refresh_destination();
        Ok(())
    }
    /// Request shutdown even when no successor is currently available. Keep
    /// serving existing rooms until a healthy regional destination appears.
    /// # Errors
    /// Reports missing regional configuration.
    pub fn drain(&mut self) -> Result<()> {
        self.begin_drain()?;
        self.refresh_destination();
        Ok(())
    }
    fn begin_drain(&mut self) -> Result<()> {
        let node = self
            .region
            .as_mut()
            .ok_or("regional configuration is required for draining")?;
        node.set_draining(true);
        self.drain.get_or_insert(Drain { destination: None });
        for room in self.rooms.values() {
            room.drain();
        }
        Ok(())
    }
    fn refresh_destination(&mut self) {
        let Some(drain) = &mut self.drain else { return };
        let candidates = destinations(self.region.as_ref().unwrap());
        let peer = candidates
            .iter()
            .find(|p| Some(p.id) == drain.destination)
            .or_else(|| candidates.first());
        drain.destination = peer.map(|p| p.id);
        self.directory.set_redirect(peer.map(|p| p.public));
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
        let node = self.region.as_ref().unwrap();
        self.handoffs
            .cancelled
            .retain(|(from, _)| node.connected(*from));
        self.refresh_destination();
        self.collect_transfers(now)?;
        let directory = self.region.as_ref().unwrap().directory();
        self.retry_transfers(now, &directory)?;
        self.refresh_forwarding(&directory);
        Ok(())
    }
    fn collect_transfers(&mut self, now: Instant) -> Result<()> {
        if self.drain.is_some() {
            for (id, room) in &mut self.rooms {
                if let Some(lobby) = room.take_transfer() {
                    let payload = postcard::to_allocvec(&Payload {
                        lobby,
                        config: room.config,
                    })?;
                    self.handoffs.outgoing.insert(
                        nfm_net::identity::new_nonce()?,
                        Outgoing {
                            to: None,
                            room: *id,
                            original: room.summary().clone(),
                            payload,
                            prepared: None,
                            phase: Phase::Queued,
                            retry: now,
                        },
                    );
                }
            }
        }
        Ok(())
    }
    fn retry_transfers(&mut self, now: Instant, directory: &[Room]) -> Result<()> {
        let node = self.region.as_mut().unwrap();
        let candidates = destinations(node);
        // A cancelled preparation never owns the room. Another committed
        // destination is enough proof to release it even if Abort was lost.
        self.handoffs.incoming.retain(|_, staged| {
            !directory.iter().any(|r| {
                r.id == staged.room.id
                    && r.key == staged.room.key
                    && r.generation >= staged.room.generation
                    && r.server != staged.room.server
            })
        });
        self.handoffs.outgoing.retain(|_, out| {
            !(out.phase == Phase::Aborting
                && (out.to.is_none()
                    || directory.iter().any(|r| {
                        r.id == out.original.id
                            && r.key == out.original.key
                            && r.generation > out.original.generation
                    })))
        });
        // Do not create another attempt at the same destination while its
        // cancellation is outstanding. Repeated link flaps must not accumulate
        // an unbounded number of staged copies or terminal operation IDs.
        let cancelling: BTreeSet<_> = self
            .handoffs
            .outgoing
            .values()
            .filter(|out| out.phase == Phase::Aborting)
            .filter_map(|out| out.to.map(|to| (out.room, to)))
            .collect();
        let mut committed = Vec::new();
        let mut retargeted = Vec::new();
        for (id, move_) in &mut self.handoffs.outgoing {
            // A committed publication also settles a delayed acknowledgment.
            if move_.phase == Phase::Committing
                && let Some(prepared) = &move_.prepared
                && let Some(room) = directory.iter().find(|r| {
                    r.id == prepared.id
                        && r.key == prepared.key
                        && r.generation >= prepared.generation
                })
            {
                committed.push((*id, move_.to.unwrap(), room.clone()));
            }
            if now < move_.retry {
                continue;
            }
            move_.retry = now + Duration::from_secs(1);
            if matches!(move_.phase, Phase::Queued | Phase::Offering)
                && !self.rooms.contains_key(&move_.room)
            {
                move_.phase = Phase::Aborting;
            }
            if move_.phase == Phase::Offering && !candidates.iter().any(|p| Some(p.id) == move_.to)
            {
                move_.phase = Phase::Retargeting;
            }
            if move_.phase == Phase::Retargeting {
                // No Commit was sent. Revoking this attempt does not transfer
                // ownership, so another preparation can proceed immediately.
                // Keep retrying Abort separately until acknowledged or superseded
                // by a published committed owner.
                retargeted.push(Outgoing {
                    to: None,
                    room: move_.room,
                    original: move_.original.clone(),
                    payload: std::mem::take(&mut move_.payload),
                    prepared: None,
                    phase: Phase::Queued,
                    retry: now,
                });
                move_.phase = Phase::Aborting;
            }
            if move_.phase == Phase::Queued {
                let preferred = self.drain.as_ref().and_then(|d| d.destination);
                move_.to = candidates
                    .iter()
                    .filter(|p| !cancelling.contains(&(move_.room, p.id)))
                    .min_by_key(|p| Some(p.id) != preferred)
                    .map(|p| p.id);
                if move_.to.is_none() {
                    continue;
                }
                move_.phase = Phase::Offering;
            }
            let Some(to) = move_.to else { continue };
            let Some(message) = move_.message(*id) else {
                continue;
            };
            let _ = node.send(to, message);
        }
        for out in retargeted {
            self.handoffs
                .outgoing
                .insert(nfm_net::identity::new_nonce()?, out);
        }
        for (id, from, room) in committed {
            self.transfer_event(from, Transfer::Committed { id, room }, now)?;
        }
        Ok(())
    }
    fn refresh_forwarding(&mut self, directory: &[Room]) {
        // Keep the original source useful to slow reconnecting clients after
        // B has already forwarded A's room to C (or beyond).
        for source in self.rooms.values_mut() {
            if let Some(previous) = source.forwarding
                && let Some(room) = directory.iter().find(|r| {
                    r.id == previous.room_id
                        && r.key == source.summary().key
                        && r.generation > previous.generation
                })
                && let Err(error) = source.command(Command::Redirect(destination(room)))
            {
                tracing::debug!(%error,"source room closed before updating forwarding route");
            }
        }
    }
    fn transfer_event(&mut self, from: u64, message: Transfer, now: Instant) -> Result<()> {
        match message {
            Transfer::Offer { id, room, state } => self.offer(from, id, &room, &state),

            Transfer::Prepared { id, room } => {
                if let Some(out) = self.handoffs.outgoing.get_mut(&id)
                    && out.to == Some(from)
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
            Transfer::Commit { id, room } => self.commit_import(from, id, &room)?,
            Transfer::Committed { id, room } => {
                if self.handoffs.outgoing.get(&id).is_some_and(|out| {
                    out.to == Some(from)
                        && out.phase == Phase::Committing
                        && out.prepared.as_ref().is_some_and(|p| {
                            p.id == room.id && p.key == room.key && p.generation <= room.generation
                        })
                }) {
                    let out = self.handoffs.outgoing.remove(&id).unwrap();
                    if let Some(source) = self.rooms.get_mut(&out.room)
                        && let Err(error) = source.command(Command::Redirect(destination(&room)))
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
                    .is_some_and(|out| out.to == Some(from) && out.phase == Phase::Offering)
                {
                    tracing::warn!(%reason,"room migration preparation rejected; retrying admission");
                    if self
                        .region
                        .as_ref()
                        .unwrap()
                        .peers()
                        .iter()
                        .any(|p| p.id == from && p.draining)
                    {
                        let out = self.handoffs.outgoing.get_mut(&id).unwrap();
                        out.phase = Phase::Retargeting;
                        out.retry = now;
                    }
                }
            }
            Transfer::Abort { id } => self.abort_import(from, id),
            Transfer::Aborted { id } => {
                if self
                    .handoffs
                    .outgoing
                    .get(&id)
                    .is_some_and(|m| m.to == Some(from) && m.phase == Phase::Aborting)
                {
                    self.handoffs.outgoing.remove(&id);
                }
            }
        }
        Ok(())
    }
    fn abort_import(&mut self, from: u64, id: u64) {
        // Bound terminal IDs per live mesh, without evicting records
        // that would permit delayed Offers to resurrect staging.
        if self.handoffs.cancelled.len() >= nfm_net::rooms::MAX_REGIONAL_ROOMS
            && !self.handoffs.cancelled.contains(&(from, id))
        {
            return;
        }
        self.handoffs.cancelled.insert((from, id));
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
    fn commit_import(&mut self, from: u64, id: u64, expected: &Room) -> Result<()> {
        if self
            .handoffs
            .incoming
            .get(&id)
            .is_some_and(|m| m.from == from && m.room == *expected)
        {
            let mut incoming = self.handoffs.incoming.remove(&id).unwrap();
            incoming.handle.command(Command::Activate)?;
            incoming.handle.imported = Some((from, id));
            if self.drain.is_some() {
                incoming.handle.drain();
            }
            self.rooms.insert(incoming.room.id, incoming.handle);
        }
        // Publish the higher generation before acknowledging commit.
        // The source can then withdraw its old listing without a gap.
        self.publish_directory()?;
        if let Some(room) = self
            .region
            .as_ref()
            .unwrap()
            .directory()
            .into_iter()
            .find(|r| {
                r.id == expected.id && r.key == expected.key && r.generation >= expected.generation
            })
        {
            let _ = self
                .region
                .as_mut()
                .unwrap()
                .send(from, Transfer::Committed { id, room });
        }
        Ok(())
    }
    fn offer(&mut self, from: u64, id: u64, room: &Room, state: &[u8]) {
        if self.handoffs.cancelled.contains(&(from, id)) {
            let _ = self
                .region
                .as_mut()
                .unwrap()
                .send(from, Transfer::Aborted { id });
            return;
        }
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
        if let Some(imported) = self.rooms.values().find(|r| r.imported == Some((from, id))) {
            let response = Transfer::Committed {
                id,
                room: imported.summary().clone(),
            };
            let _ = self.region.as_mut().unwrap().send(from, response);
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
            || self
                .region
                .as_ref()
                .unwrap()
                .directory()
                .iter()
                .any(|r| r.id == room.id && r.key == room.key && r.generation > room.generation)
            || self.rooms.contains_key(&room.id)
            || self
                .handoffs
                .incoming
                .values()
                .any(|m| m.room.id == room.id)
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

fn destination(room: &Room) -> Destination {
    Destination {
        room_id: room.id,
        generation: room.generation,
        room: room.address,
        server: room.server,
    }
}

impl Outgoing {
    fn message(&self, id: u64) -> Option<Transfer> {
        Some(match self.phase {
            Phase::Aborting | Phase::Retargeting => Transfer::Abort { id },
            Phase::Committing => Transfer::Commit {
                id,
                room: self.prepared.clone().unwrap(),
            },
            Phase::Offering => Transfer::Offer {
                id,
                room: self.original.clone(),
                state: self.payload.clone(),
            },
            Phase::Queued => return None,
        })
    }
}
fn destinations(node: &Node) -> Vec<nfm_net::region::Instance> {
    let rooms = node.directory();
    let mut peers: Vec<_> = node
        .peers()
        .into_iter()
        .filter(|p| !p.draining && node.connected(p.id))
        .map(|p| {
            let count = rooms.iter().filter(|r| r.server == p.public).count();
            (p, count)
        })
        .filter(|(_, count)| *count < nfm_net::rooms::MAX_ROOMS)
        .collect();
    peers.sort_by_key(|(p, count)| (*count, p.id));
    peers.into_iter().map(|(p, _)| p).collect()
}

#[cfg(test)]
mod tests;
