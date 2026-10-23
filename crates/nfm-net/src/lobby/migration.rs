//! Graceful P2P listener handoff. Existing identities authenticate to the successor;
//! this does not migrate an in-progress rollback session or recover a crashed host.
use super::{Channel, Error, Frame, Lobby, Result, Role, View, host::Host, rejoin::Reservation};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize)]
pub(crate) struct Handoff {
    view: View,
    #[serde(deserialize_with = "credentials")]
    credentials: Vec<(u64, String)>,
    #[serde(deserialize_with = "assets")]
    assets: Vec<(String, String)>,
}
fn credentials<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<(u64, String)>, D::Error> {
    crate::protocol::Bounded::<_, 288>::deserialize(d).map(|v| v.0)
}
fn assets<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Vec<(String, String)>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
impl Host {
    pub(super) fn depart(&mut self) -> Result<()> {
        if self.manifest.is_some() {
            return Err(Error::Setup(
                "return to the lobby before migrating its listener",
            ));
        }
        let Some(local) = self.local else {
            return Ok(());
        };
        let Some(next) = self
            .view
            .members
            .iter()
            .find(|m| m.id != local && self.guests.iter().any(|g| g.id == Some(m.id)))
            .cloned()
        else {
            return Ok(());
        };
        let mut view = self.view.clone();
        view.members.retain(|m| m.id != local);
        view.spectators.retain(|id| *id != local);
        if view.owner == local {
            view.owner = next.id;
        }
        view.generation += 1;
        for m in &mut view.members {
            m.ready = false;
        }
        let handoff = Handoff {
            view,
            credentials: self
                .guests
                .iter()
                .filter_map(|g| Some((g.id?, g.credential.clone()?)))
                .collect(),
            assets: self.assets.clone().into_iter().collect(),
        };
        let mut channels = Vec::new();
        for g in std::mem::take(&mut self.guests) {
            let Some(id) = g.id else {
                continue;
            };
            let mut messages = VecDeque::new();
            if id == next.id {
                if next.id != self.view.owner
                    && let Some((players, manifest)) = self.content.clone()
                {
                    messages.push_back(Frame::HostContent { players, manifest });
                }
                // Exactly one driver receives the private reconnect credentials.
                messages.push_back(Frame::Promote(Box::new(Handoff {
                    view: handoff.view.clone(),
                    credentials: handoff.credentials.clone(),
                    assets: handoff.assets.clone(),
                })));
            } else {
                messages.push_back(Frame::Relocate {
                    address: next.address,
                });
            }
            channels.push((g.channel, messages));
        }
        // Leaving the menu must not drop partially written content/control frames.
        // This bounded delivery task owns only old TCP channels, never game state.
        send_departure(channels)?;
        Ok(())
    }
}
pub(super) fn send_departure(channels: Vec<(Channel, VecDeque<Frame>)>) -> Result<()> {
    std::thread::Builder::new()
        .name("nfm-lobby-handoff".into())
        .spawn(move || deliver(channels))?;
    Ok(())
}

fn deliver(mut channels: Vec<(Channel, VecDeque<Frame>)>) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !channels.is_empty() && Instant::now() < deadline {
        channels.retain_mut(|(channel, messages)| {
            if channel.flush().is_err() {
                return false;
            }
            if channel.flushed()
                && let Some(frame) = messages.pop_front()
                && channel.queue(&frame).is_err()
            {
                return false;
            }
            !channel.flushed() || !messages.is_empty()
        });
        std::thread::sleep(Duration::from_millis(1));
    }
}
impl Lobby {
    pub(super) fn apply_migration(&mut self) -> Result<()> {
        let Role::Guest(g) = &mut self.role else {
            return Ok(());
        };
        if let Some(handoff) = g.promotion.take() {
            handoff.view.validate(self.local)?;
            let local = handoff
                .view
                .members
                .iter()
                .find(|m| m.id == self.local)
                .ok_or(Error::MatchChanged)?;
            let address = local.address;
            let mut host = Host::new(
                self.local_addr()?,
                super::Kind::Casual,
                handoff.view.settings.clone(),
                self.local,
                local.selection.clone(),
            )?;
            let Role::Guest(g) = &mut self.role else {
                unreachable!()
            };
            host.transferred_content = g.host_content.take();
            host.content.clone_from(&host.transferred_content);
            host.view = handoff.view;
            for (key, source) in handoff.assets {
                if super::shared_car_key(&source)? != key {
                    return Err(Error::InvalidManifest);
                }
                host.share_car(key, source)?;
            }
            for (id, credential) in handoff.credentials {
                if id == self.local {
                    continue;
                }
                if credential.len() != 32 || !credential.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(Error::InvalidManifest);
                }
                let member = host
                    .view
                    .members
                    .iter()
                    .enumerate()
                    .find(|(_, m)| m.id == id)
                    .map(|(i, m)| (i, m.clone()));
                host.reservations
                    .push(Reservation::migrated(id, credential, member));
            }
            self.host = address;
            self.role = Role::Host(Box::new(host));
        } else if let Some(address) = g.relocation.take() {
            if !crate::config::reachable(address) {
                return Err(Error::MatchChanged);
            }
            g.redirect(address)?;
            self.host = address;
        }
        Ok(())
    }
}
