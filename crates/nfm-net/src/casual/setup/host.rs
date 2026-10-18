use super::{
    MeshConfig,
    wire::{Channel, Endpoint, Message},
};
use crate::{Error, Result, config::reachable};
use nfm_sim::roster::PlayerCount;
use std::{
    io,
    net::{SocketAddr, TcpListener},
    time::{Duration, Instant},
};
struct Guest {
    channel: Channel,
    source: SocketAddr,
    endpoint: Option<Endpoint>,
    selection: Option<nfm_sim::player::PlayerSelection>,
    loaded: bool,
    acknowledged: bool,
    connected: Instant,
}
struct Published {
    content: [u8; 32],
    manifest: Vec<u8>,
}
pub(super) struct Host {
    listener: TcpListener,
    bind: SocketAddr,
    endpoint: Endpoint,
    players: PlayerCount,
    settings: Option<Published>,
    selection: Option<nfm_sim::player::PlayerSelection>,
    guests: Vec<Guest>,
    roster: Option<Vec<Endpoint>>,
}
impl Host {
    pub fn new(
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        players: PlayerCount,
        content: [u8; 32],
        manifest: Vec<u8>,
        nonce: u64,
    ) -> Result<Self> {
        Self::listen(
            bind,
            advertise,
            players,
            nonce,
            Some(Published { content, manifest }),
            None,
        )
    }
    fn listen(
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        players: PlayerCount,
        nonce: u64,
        settings: Option<Published>,
        selection: Option<nfm_sim::player::PlayerSelection>,
    ) -> Result<Self> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            bind,
            endpoint: Endpoint {
                address: advertise.unwrap_or(bind),
                nonce,
            },
            players,
            settings,
            selection,
            guests: Vec::new(),
            roster: None,
        })
    }
    pub fn selecting(
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        players: PlayerCount,
        nonce: u64,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        Self::listen(bind, advertise, players, nonce, None, Some(selection))
    }

    pub fn selections(&self) -> Option<Vec<nfm_sim::player::PlayerSelection>> {
        if self.settings.is_some() || self.guests.len() + 1 != self.players.get() {
            return None;
        }
        let mut players = vec![self.selection.clone()?];
        players.extend(
            self.guests
                .iter()
                .map(|guest| guest.selection.clone())
                .collect::<Option<Vec<_>>>()?,
        );
        Some(players)
    }
    pub fn manifest(&self) -> Option<&[u8]> {
        self.settings
            .as_ref()
            .map(|settings| settings.manifest.as_slice())
    }
    pub fn content(&self) -> Option<[u8; 32]> {
        self.settings.as_ref().map(|settings| settings.content)
    }
    pub fn publish(&mut self, content: [u8; 32], manifest: Vec<u8>) -> Result<()> {
        if self.selections().is_none()
            || manifest.is_empty()
            || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES
        {
            return Err(Error::InvalidManifest);
        }
        for (index, guest) in self.guests.iter_mut().enumerate() {
            guest.channel.queue(&Message::Settings {
                session: self.endpoint.nonce,
                player: u8::try_from(index + 1).map_err(|_| Error::InvalidPeerSlot)?,
                players: self.players,
                content,
                manifest: manifest.clone(),
            })?;
        }
        self.settings = Some(Published { content, manifest });
        Ok(())
    }
    pub fn players(&self) -> PlayerCount {
        self.players
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        self.accept(now)?;
        for index in 0..self.guests.len() {
            for message in self.guests[index].channel.receive()? {
                self.receive(index, &message)?;
            }
            let guest = &mut self.guests[index];
            if !guest.acknowledged
                && (guest.channel.closed
                    || now.saturating_duration_since(guest.connected) > Duration::from_secs(120))
            {
                return Err(Error::Setup("a joining peer disconnected or timed out"));
            }
            guest.channel.flush()?;
        }
        if self.roster.is_none()
            && self.guests.len() + 1 == self.players.get()
            && self.guests.iter().all(|guest| guest.loaded)
        {
            self.publish_roster()?;
        }
        Ok(())
    }
    fn accept(&mut self, now: Instant) -> Result<()> {
        for _ in 0..32 {
            match self.listener.accept() {
                Ok((stream, source)) => {
                    if self.guests.len() + 1 >= self.players.get() {
                        continue;
                    }
                    if self.endpoint.address.ip().is_unspecified() {
                        self.endpoint.address.set_ip(stream.local_addr()?.ip());
                    }
                    self.guests.push(Guest {
                        channel: Channel::new(stream)?,
                        source,
                        endpoint: None,
                        selection: None,
                        loaded: false,
                        acknowledged: false,
                        connected: now,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
    fn receive(&mut self, index: usize, message: &Message) -> Result<()> {
        let guest = &mut self.guests[index];
        match *message {
            Message::Join {
                mut endpoint,
                ref selection,
            } if guest.endpoint.is_none() => {
                selection.validate().map_err(|_| Error::InvalidManifest)?;
                if endpoint.address.ip().is_unspecified() {
                    endpoint.address.set_ip(guest.source.ip());
                }
                if !reachable(endpoint.address) || endpoint.address.is_ipv4() != self.bind.is_ipv4()
                {
                    return Err(Error::Setup("invalid peer UDP endpoint"));
                }
                guest.endpoint = Some(endpoint);
                guest.selection = Some(selection.clone());
                if let Some(settings) = &self.settings {
                    guest.channel.queue(&Message::Settings {
                        session: self.endpoint.nonce,
                        player: u8::try_from(index + 1).map_err(|_| Error::InvalidPeerSlot)?,
                        players: self.players,
                        content: settings.content,
                        manifest: settings.manifest.clone(),
                    })?;
                }
            }
            Message::Loaded {
                session,
                nonce,
                content,
            } if guest.endpoint.is_some_and(|peer| peer.nonce == nonce)
                && session == self.endpoint.nonce =>
            {
                if self
                    .settings
                    .as_ref()
                    .is_none_or(|settings| content != settings.content)
                {
                    return Err(Error::ContentMismatch);
                }
                guest.loaded = true;
            }
            Message::Ack { session, nonce }
                if self.roster.is_some()
                    && session == self.endpoint.nonce
                    && guest.endpoint.is_some_and(|peer| peer.nonce == nonce) =>
            {
                guest.acknowledged = true;
            }
            _ => return Err(Error::Setup("unexpected host setup message")),
        }
        Ok(())
    }
    fn publish_roster(&mut self) -> Result<()> {
        let mut peers = vec![self.endpoint];
        peers.extend(self.guests.iter().filter_map(|guest| guest.endpoint));
        super::validate_roster(&peers, self.players)?;
        for guest in &mut self.guests {
            guest.channel.queue(&Message::Roster {
                session: self.endpoint.nonce,
                peers: peers.clone(),
            })?;
        }
        self.roster = Some(peers);
        Ok(())
    }
    pub fn config(&self) -> Option<MeshConfig> {
        if !self.guests.iter().all(|guest| guest.acknowledged) {
            return None;
        }
        Some(super::mesh(
            self.bind,
            0,
            self.endpoint.nonce,
            self.roster.as_ref()?,
        ))
    }
}
