//! Discovery feeds the existing casual lobby. It never supplies trusted race settings.
use super::{Page, network::NetworkMenu};
use bevy::prelude::*;
use nfm_nearby::lan::{Announcement, Discovery, Game};

#[derive(Resource, Default)]
pub(super) struct Nearby {
    discovery: Option<Discovery>,
    failed: bool,
    pub error: Option<String>,
    pub games: Vec<Game>,
    pub selected: Option<Game>,
}
impl Nearby {
    pub fn retry(&mut self) {
        self.discovery = None;
        self.failed = false;
        self.error = None;
        self.games.clear();
    }
    pub fn game(&self, id: u64) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Nearby>().add_systems(
        Update,
        update
            .after(super::network::poll)
            .after(super::network::poll_session)
            .after(super::actions::apply),
    );
}
pub(super) fn announcement(lobby: &nfm_net::lobby::Lobby, racing: bool) -> Option<Announcement> {
    let view = lobby.view()?;
    if view.kind != nfm_net::lobby::Kind::Casual || !view.listed {
        return None;
    }
    let bind = lobby.listener_addr()?;
    let name = view
        .members
        .iter()
        .find(|m| m.id == view.owner)
        .and_then(|m| m.selection.nickname.as_deref())
        .filter(|n| !n.trim().is_empty());
    Some(Announcement {
        id: lobby.local_id(),
        protocol: nfm_net::protocol::VERSION,
        title: name.map_or_else(|| "Nearby race".into(), |name| format!("{name}'s game")),
        bind,
        players: u8::try_from(view.members.len()).ok()?,
        capacity: u8::try_from(view.settings.capacity.get()).ok()?,
        racing,
    })
}
fn update(
    mut nearby: ResMut<Nearby>,
    page: Option<Res<Page>>,
    network: Option<Res<NetworkMenu>>,
    session: Option<Res<super::LobbySession>>,
) {
    let browsing = page
        .as_deref()
        .is_some_and(|p| matches!(p, Page::Nearby | Page::NearbyDetails));
    let hosted = network
        .as_ref()
        .and_then(|n| n.lobby.as_ref())
        .and_then(|l| announcement(l, network.as_ref().is_some_and(|n| n.launch.is_some())))
        .or_else(|| {
            session
                .as_ref()?
                .rejoin_context()
                .filter(|(_, c, _)| c.kind() == nfm_net::lobby::Kind::Casual)
                .and_then(|(l, _, _)| announcement(l, true))
        });
    if !browsing && hosted.is_none() {
        nearby.discovery = None;
        nearby.games.clear();
        nearby.failed = false;
        nearby.error = None;
        return;
    }
    if nearby.failed {
        return;
    }
    let result = (|| -> Result<(), nfm_nearby::lan::Error> {
        if nearby.discovery.is_none() {
            nearby.discovery = Some(Discovery::new(nfm_net::protocol::VERSION)?);
        }
        let discovery = nearby.discovery.as_mut().unwrap();
        discovery.browse(browsing)?;
        discovery.announce(hosted)?;
        discovery.poll()?;
        nearby.games = discovery.games().cloned().collect();
        if browsing && let Some(selected) = &nearby.selected {
            nearby.selected = nearby.game(selected.id).cloned();
        }
        Ok(())
    })();
    if let Err(error) = result {
        nearby.error = Some(format!("LAN discovery unavailable: {error}"));
        nearby.failed = true;
        nearby.discovery = None;
        nearby.games.clear();
    }
}
