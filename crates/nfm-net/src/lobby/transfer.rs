//! Planned dedicated-room handoff. The source freezes before exporting; ownership
//! only moves after the destination has installed this in-memory room state.
use super::{
    Error, Frame, Kind, Lobby, Member, Result, Role, View, host::Host, rejoin::Reservation,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, net::SocketAddr};
#[derive(Clone, Serialize, Deserialize)]
pub struct Transfer {
    view: View,
    content: Option<super::recovery::Payload>,
    #[serde(deserialize_with = "identities")]
    identities: Vec<Identity>,
    #[serde(deserialize_with = "assets")]
    assets: Vec<(String, String)>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Identity {
    id: u64,
    verifier: [u8; 32],
    member: Option<(usize, Member)>,
}
fn identities<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<Identity>, D::Error> {
    crate::protocol::Bounded::<_, 288>::deserialize(d).map(|v| v.0)
}
fn assets<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<(String, String)>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destination {
    pub room_id: u64,
    pub generation: u64,
    pub room: SocketAddr,
    pub server: SocketAddr,
}
#[derive(Clone, Copy, Default)]
pub(super) enum Handoff {
    #[default]
    Open,
    Frozen,
    Forwarding(Destination),
}
impl Handoff {
    pub fn is_frozen(self) -> bool {
        !matches!(self, Self::Open)
    }
    pub fn destination(self) -> Option<Destination> {
        if let Self::Forwarding(d) = self {
            Some(d)
        } else {
            None
        }
    }
}
impl Lobby {
    /// Freeze edits and export a waiting dedicated room, including private
    /// credential verifiers. Send only over an authenticated private server link.
    /// # Errors
    /// Rejects active races and non-dedicated rooms.
    pub fn freeze_for_transfer(&mut self) -> Result<Transfer> {
        let Role::Host(host) = &mut self.role else {
            return Err(Error::MatchChanged);
        };
        if host.local.is_some() || host.manifest.is_some() {
            return Err(Error::MatchChanged);
        }
        host.handoff = Handoff::Frozen;
        let mut view = host.view.clone();
        view.generation += 1;
        for member in &mut view.members {
            member.ready = false;
        }
        let mut identities: BTreeMap<_, _> = host
            .reservations
            .iter()
            .map(|r| {
                let (id, verifier, member) = r.transfer();
                (
                    id,
                    Identity {
                        id,
                        verifier,
                        member,
                    },
                )
            })
            .collect();
        for guest in &host.guests {
            if let (Some(id), Some(credential)) = (guest.id, &guest.credential) {
                let member = view
                    .members
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.id == id)
                    .map(|(i, m)| (i, m.clone()));
                identities.insert(
                    id,
                    Identity {
                        id,
                        verifier: *blake3::hash(credential.as_bytes()).as_bytes(),
                        member,
                    },
                );
            }
        }
        Ok(Transfer {
            view,
            identities: identities.into_values().collect(),
            content: host
                .content
                .as_ref()
                .map(|(players, bytes)| super::recovery::Payload {
                    players: *players,
                    bytes: bytes.clone(),
                }),
            assets: host
                .assets
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
    }
    /// # Errors
    /// Rejects invalid exported state or a nonempty target.
    pub fn install_transfer(&mut self, state: Transfer) -> Result<()> {
        let Role::Host(host) = &mut self.role else {
            return Err(Error::MatchChanged);
        };
        if host.local.is_some()
            || !host.view.members.is_empty()
            || state.view.kind != Kind::Authoritative
            || state.view.room_key != host.view.room_key
        {
            return Err(Error::MatchChanged);
        }
        if state.view.settings.tick_hz != host.view.settings.tick_hz {
            return Err(Error::Setup(
                "room tick rate does not match the destination server",
            ));
        }
        if let Some(id) = state
            .view
            .members
            .first()
            .map(|m| m.id)
            .or_else(|| state.view.spectators.first().copied())
        {
            state.view.validate(id)?;
        }
        let mut seen = std::collections::BTreeSet::new();
        if state
            .identities
            .iter()
            .any(|i| !seen.insert(i.id) || i.member.as_ref().is_some_and(|(_, m)| m.id != i.id))
            || state.view.members.iter().any(|m| !seen.contains(&m.id))
            || state.view.spectators.iter().any(|id| !seen.contains(id))
        {
            return Err(Error::InvalidManifest);
        }
        let assets: BTreeMap<_, _> = state.assets.into_iter().collect();
        if assets.values().map(String::len).sum::<usize>() > crate::protocol::MAX_MANIFEST_BYTES {
            return Err(Error::InvalidManifest);
        }
        for (key, source) in &assets {
            if super::shared_car_key(source)? != *key {
                return Err(Error::InvalidManifest);
            }
        }
        host.view = state.view;
        host.assets = assets;
        host.handoff = Handoff::Frozen;
        if let Some(content) = state.content {
            host.content = Some((content.players, content.bytes));
        }
        host.reservations = state
            .identities
            .into_iter()
            .map(|i| Reservation::verified(i.id, i.verifier, i.member))
            .collect();
        // Ghost entries reserve positions and owner identity until authenticated
        // clients reconnect. Readiness is recomputed on the destination.
        Ok(())
    }
    pub fn cancel_transfer(&mut self) {
        if let Role::Host(h) = &mut self.role
            && matches!(h.handoff, Handoff::Frozen)
        {
            h.handoff = Handoff::Open;
            for reservation in &mut h.reservations {
                reservation.expires =
                    std::time::Instant::now() + std::time::Duration::from_secs(120);
            }
        }
    }
    /// Fence the old room and redirect its connections after destination commit.
    pub fn redirect_to(&mut self, destination: Destination) {
        if let Role::Host(h) = &mut self.role {
            if let Some(previous) = h.handoff.destination()
                && (previous.room_id != destination.room_id
                    || previous.generation >= destination.generation)
            {
                return;
            }
            h.handoff = Handoff::Forwarding(destination);
            for guest in &mut h.guests {
                guest.redirected = false;
            }
            h.reservations.clear();
        }
    }
    #[must_use]
    pub fn transferring(&self) -> bool {
        match &self.role {
            Role::Host(h) => h.handoff.is_frozen(),
            Role::Guest(g) => g.relocation.is_some(),
        }
    }
    pub fn set_directory(&mut self, address: SocketAddr) {
        if let Role::Guest(g) = &mut self.role {
            g.directory = Some(address);
        }
    }
    #[must_use]
    pub fn directory(&self) -> Option<SocketAddr> {
        match &self.role {
            Role::Guest(g) => g.directory,
            Role::Host(_) => None,
        }
    }
}
impl Host {
    pub(super) fn transfer_frame(&mut self, index: usize, frame: Frame) -> Result<Option<Frame>> {
        if self.handoff.is_frozen()
            && !matches!(frame, Frame::Heartbeat | Frame::Leave | Frame::Hello { .. })
        {
            // Edits in flight are fenced. The new view resets readiness and
            // restores the committed selection after reconnecting.
            return Ok(None);
        }
        if self.handoff.is_frozen()
            && let Frame::Hello { rejoining, .. } = frame
        {
            // A Hello can arrive while the next destination is still unknown.
            // Remember its identity mode so forwarding can notify it later.
            self.guests[index].handoff_rejoining = Some(rejoining);
            if let Some(destination) = self.handoff.destination() {
                self.guests[index].channel.queue(&Frame::ServerRedirect {
                    destination,
                    rejoining,
                })?;
                self.guests[index].redirected = true;
            } else {
                self.guests[index]
                    .channel
                    .queue(&Frame::Notice("Room is moving to another server".into()))?;
            }
            return Ok(None);
        }
        Ok(Some(frame))
    }
}
