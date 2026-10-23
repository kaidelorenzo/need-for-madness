use super::{
    MeshConfig,
    wire::{Channel, Endpoint, Message},
};
use crate::{Error, Result};
use nfm_sim::{definition::RaceDefinition, roster::PlayerCount};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
struct Settings {
    session: u64,
    player: u8,
    players: PlayerCount,
    content: [u8; 32],
    manifest: Vec<u8>,
}
pub(super) struct Guest {
    connecting: Option<nfm_io::Task<Result<Channel>>>,
    channel: Option<Channel>,
    endpoint: Endpoint,
    bind: SocketAddr,
    settings: Option<Settings>,
    loaded: bool,
    roster: Option<Vec<Endpoint>>,
    began: Instant,
    selection: nfm_sim::player::PlayerSelection,
}
impl Guest {
    pub fn new(
        host: SocketAddr,
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        nonce: u64,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        // Connection attempts and socket I/O are executor-owned; the game only drains ready messages.
        let connecting = Channel::connect(host)?;
        Ok(Self {
            connecting: Some(connecting),
            channel: None,
            endpoint: Endpoint {
                address: advertise.unwrap_or(bind),
                nonce,
            },
            bind,
            settings: None,
            loaded: false,
            roster: None,
            began: Instant::now(),
            selection,
        })
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if now.saturating_duration_since(self.began) > Duration::from_secs(120) {
            return Err(Error::Setup("joining timed out"));
        }
        if self.connecting.as_ref().is_some_and(nfm_io::Task::is_ready) {
            let worker = self
                .connecting
                .take()
                .ok_or(Error::Setup("connection task missing"))?;
            let mut channel = worker
                .finish()
                .map_err(|_| Error::Setup("connection task cancelled"))??;
            channel.queue(&Message::Join {
                endpoint: self.endpoint,
                selection: self.selection.clone(),
            })?;
            self.channel = Some(channel);
        }
        if let Some(channel) = &mut self.channel {
            let messages = channel.receive()?;
            for message in messages {
                self.receive(message)?;
            }
            let channel = self
                .channel
                .as_mut()
                .ok_or(Error::Setup("setup connection missing"))?;
            // The host closes setup TCP once every roster ACK arrives. With
            // asynchronous writes that EOF can be observed before this guest's
            // next take_peer call; an agreed roster makes it a valid handoff.
            if channel.closed && self.roster.is_none() {
                return Err(Error::Setup("host disconnected during setup"));
            }
            channel.flush()?;
        }
        Ok(())
    }
    fn receive(&mut self, message: Message) -> Result<()> {
        match message {
            Message::Settings {
                session,
                player,
                players,
                content,
                manifest,
            } if self.settings.is_none() => {
                if player == 0 || usize::from(player) >= players.get() || manifest.is_empty() {
                    return Err(Error::InvalidManifest);
                }
                self.settings = Some(Settings {
                    session,
                    player,
                    players,
                    content,
                    manifest,
                });
            }
            Message::Roster { session, peers } if self.loaded && self.roster.is_none() => {
                let settings = self.settings.as_ref().ok_or(Error::MatchChanged)?;
                super::validate_roster(&peers, settings.players)?;
                let local = peers[usize::from(settings.player)];
                if session != settings.session
                    || peers[0].nonce != session
                    || local.nonce != self.endpoint.nonce
                    || local.address.port() != self.endpoint.address.port()
                    || (!self.endpoint.address.ip().is_unspecified()
                        && local.address != self.endpoint.address)
                {
                    return Err(Error::MatchChanged);
                }
                self.roster = Some(peers);
                self.channel
                    .as_mut()
                    .ok_or(Error::MatchChanged)?
                    .queue(&Message::Ack {
                        session,
                        nonce: self.endpoint.nonce,
                    })?;
            }
            _ => return Err(Error::Setup("unexpected guest setup message")),
        }
        Ok(())
    }
    pub fn connected(&self) -> bool {
        self.channel.is_some()
    }
    pub fn player(&self) -> Option<u8> {
        self.settings.as_ref().map(|s| s.player)
    }
    pub fn players(&self) -> Option<PlayerCount> {
        self.settings.as_ref().map(|s| s.players)
    }
    pub fn manifest(&self) -> Option<&[u8]> {
        self.settings.as_ref().map(|s| s.manifest.as_slice())
    }
    pub fn provide(&mut self, definition: &RaceDefinition) -> Result<()> {
        let settings = self.settings.as_ref().ok_or(Error::MatchChanged)?;
        if settings.content != definition.fingerprint() || settings.players != definition.humans() {
            return Err(Error::ContentMismatch);
        }
        if !self.loaded {
            self.channel
                .as_mut()
                .ok_or(Error::MatchChanged)?
                .queue(&Message::Loaded {
                    session: settings.session,
                    nonce: self.endpoint.nonce,
                    content: settings.content,
                })?;
            self.loaded = true;
        }
        Ok(())
    }
    pub fn config(&self) -> Option<MeshConfig> {
        if !self.channel.as_ref()?.flushed() {
            return None;
        }
        let settings = self.settings.as_ref()?;
        Some(super::mesh(
            self.bind,
            settings.player,
            settings.session,
            self.roster.as_ref()?,
        ))
    }
}
