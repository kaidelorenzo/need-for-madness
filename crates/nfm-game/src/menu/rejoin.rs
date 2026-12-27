//! Reconnect credentials last only for this application session.
use super::network::{Choice, NetworkMenu, Session};
use bevy::prelude::*;
use nfm_net::lobby::Ticket;
use std::net::SocketAddr;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub ticket: Ticket,
    pub wifi: Option<SocketAddr>,
    pub server: Option<SocketAddr>,
    pub choice: Choice,
}
#[derive(Resource, Default)]
pub(crate) struct LastLobby {
    pub(super) target: Option<Target>,
}
impl LastLobby {
    pub(super) fn clear(&mut self) {
        self.target = None;
    }
    fn set(&mut self, target: Target) {
        if self.target.as_ref() == Some(&target) {
            return;
        }
        self.target = Some(target);
    }
}
pub(super) fn remember(
    mut last: ResMut<LastLobby>,
    network: Option<Res<NetworkMenu>>,
    session: Option<Res<Session>>,
) {
    let context = network
        .as_ref()
        .and_then(|n| {
            n.lobby.as_ref().map(|l| {
                (
                    l,
                    n.choice,
                    (n.choice == Choice::Server)
                        .then(|| n.join_address().ok().and_then(|a| a.socket().ok()))
                        .flatten(),
                )
            })
        })
        .or_else(|| session.as_ref().and_then(|s| s.rejoin_context()));
    let Some((lobby, choice, server)) = context else {
        return;
    };
    if let Some(ticket) = lobby.rejoin_ticket() {
        last.set(Target {
            wifi: match lobby.network() {
                nfm_net::link::Network::Wifi(link) => {
                    let Ok(address) = link.address() else {
                        return;
                    };
                    Some(address)
                }
                _ => None,
            },
            ticket,
            server,
            choice,
        });
    }
}
