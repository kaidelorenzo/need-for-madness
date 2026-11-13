//! Reliable lobby ownership during a race and ownership transfer back to the menu.
use super::{Choice, NetworkMenu, Page, Selection};
use bevy::prelude::*;
use nfm_net::lobby::{Kind, Lobby};
use std::net::SocketAddr;

/// The reliable lobby channel outlives individual gameplay sessions.
#[derive(Resource)]
pub(crate) struct Session {
    // Taken only for transfer/crash simulation. Drop leaves only while owned.
    lobby: Option<Lobby>,
    server: Option<SocketAddr>,
    choice: Choice,
    content_root: Option<std::path::PathBuf>,
    host_options: Option<nfm_content::RaceOptions>,
    library: crate::menu::library::Library,
    selection: Selection,
    request: bool,
    error: Option<String>,
    last_spectator_update: Option<std::time::Instant>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(lobby) = &mut self.lobby {
            let _ = lobby.leave();
        }
    }
}
impl Session {
    #[cfg(test)]
    pub(in crate::menu) fn crash_control(&mut self) {
        // Simulate process loss, bypassing graceful departure in Drop.
        drop(self.lobby.take());
    }
    pub(in crate::menu) fn rejoin_context(&self) -> Option<(&Lobby, Choice, Option<SocketAddr>)> {
        self.lobby
            .as_ref()
            .map(|lobby| (lobby, self.choice, self.server))
    }
    pub(crate) fn recovering(&self) -> bool {
        self.lobby.as_ref().is_some_and(Lobby::recovering)
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn is_host(&self) -> bool {
        self.lobby.as_ref().is_some_and(Lobby::is_host)
    }
    pub fn request_return(&mut self) {
        if self.is_host() {
            self.request = true;
        }
    }
}
impl NetworkMenu {
    pub fn retain_session(
        &mut self,
        commands: &mut Commands,
        library: &crate::menu::library::Library,
        selection: Selection,
    ) {
        if let Some(lobby) = self.lobby.take() {
            let server = (self.choice == Choice::Server)
                .then(|| {
                    lobby
                        .directory()
                        .or_else(|| self.join_address().ok().and_then(|a| a.socket().ok()))
                })
                .flatten();
            commands.insert_resource(Session {
                lobby: Some(lobby),
                server,
                choice: self.choice,
                content_root: self.content_root.clone(),
                host_options: self.host_options.clone(),
                library: library.clone(),
                selection,
                request: false,
                error: None,
                last_spectator_update: None,
            });
        }
    }
}
/// Poll control traffic even when GGRS owns the gameplay UDP socket.
pub(in crate::menu) fn poll_session(
    mut session: Option<ResMut<Session>>,
    mut phase: ResMut<NextState<crate::race::RacePhase>>,
    mut race: Option<ResMut<crate::race::Race>>,
) {
    let Some(session) = session.as_deref_mut() else {
        return;
    };
    if session.error.is_some() {
        return;
    }
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let lobby = session.lobby.as_mut().ok_or("missing session lobby")?;
        if session.request && !lobby.recovering() {
            lobby.return_to_lobby()?;
            session.request = false;
        }
        lobby.poll()?;
        if let Some(address) = lobby.directory() {
            session.server = Some(address);
        }
        if !lobby.recovering()
            && let Some(view) = lobby.view().filter(|v| v.kind == Kind::Casual)
            && let Some(race) = race.as_deref_mut()
            && let crate::race::Mode::Network(connection) = &mut race.mode
        {
            for id in &view.departed {
                if let Some(slot) = view.members.iter().position(|m| m.id == *id) {
                    connection.disconnect_player(u8::try_from(slot).expect("bounded roster"))?;
                }
            }
        }
        let now = std::time::Instant::now();
        if lobby.view().is_some_and(|v| {
            v.kind == Kind::Casual && lobby.spectator_source() == Some(lobby.local_id())
        }) && session
            .last_spectator_update
            .is_none_or(|last| now.duration_since(last) >= std::time::Duration::from_millis(50))
            && lobby.view().is_some_and(|v| !v.spectators.is_empty())
            && let Some(snapshot) = race.as_ref().and_then(|r| r.official_snapshot())
        {
            lobby.publish_spectator_state(
                snapshot.frame,
                nfm_net::spectator::State::capture(snapshot).encode()?,
            );
            session.last_spectator_update = Some(now);
        }
        if let Some(race) = race.as_deref_mut().filter(|r| r.is_spectator())
            && let Some(bytes) = lobby.take_spectator_state()
        {
            race.receive_spectator(&bytes)?;
        }
        if lobby.returning() {
            phase.set_if_different(crate::race::RacePhase::Menu);
        }
        Ok(())
    })();
    if let Err(error) = result {
        warn!(%error, "lobby control channel stopped");
        if let Some(race) = race.as_deref_mut().filter(|r| r.is_spectator()) {
            race.error = Some(error.to_string());
        }
        session.error = Some(error.to_string());
    }
}
/// Race and authority cleanup release UDP ports before the lobby reacquires them.
pub(in crate::menu) fn resume_session(
    mut commands: Commands,
    mut session: Option<ResMut<Session>>,
    mut network: ResMut<NetworkMenu>,
    mut page: ResMut<Page>,
    mut library: ResMut<crate::menu::library::Library>,
    mut selection: ResMut<Selection>,
    mut browser: ResMut<crate::menu::browse::Browser>,
) {
    let Some(session) = session.as_deref_mut() else {
        return;
    };
    commands.remove_resource::<Session>();
    let Some(mut lobby) = session.lobby.take() else {
        return;
    };
    if !lobby.returning() {
        if let Err(error) = lobby.leave() {
            warn!(%error, "could not deliver room departure");
        }
        return;
    }
    match lobby.resume() {
        Ok(()) => {
            *library = session.library.clone();
            *selection = session.selection;
            browser.align(*selection);
            *network = NetworkMenu {
                choice: session.choice,
                directory: session
                    .server
                    .and_then(|address| nfm_net::rooms::Client::connect(address).ok()),
                address: session.server.map_or_else(String::new, |s| s.to_string()),
                content_root: session.content_root.clone(),
                host_options: session.host_options.clone(),
                lobby: Some(lobby),
                ..Default::default()
            };
        }
        Err(error) => {
            network.error = Some(error.to_string());
        }
    }
    *page = Page::Lobby;
}
