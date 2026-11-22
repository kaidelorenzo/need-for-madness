use super::{Channel, Endpoint, Error, Frame, Kind, Result, View};
use crate::link::{Network, Route, Stream};
use futures::FutureExt;
use nfm_sim::player::PlayerSelection;
use std::time::Duration;
use std::{net::SocketAddr, time::Instant};
pub(super) enum Identity {
    Fresh(String),
    Rejoin(String),
}
impl Identity {
    pub fn credential(&self) -> &str {
        match self {
            Self::Fresh(key) | Self::Rejoin(key) => key,
        }
    }
}
pub(super) struct Guest {
    pub(super) network: Network,
    pub(super) directory: Option<SocketAddr>,
    pub(super) relocated: Option<Route>,
    pub(super) route: Option<super::transfer::Destination>,
    pub(super) relocation: Option<super::relocation::Relocation>,
    pub(super) spectating: bool,
    pub identity: Identity,
    pub(super) key: Option<String>,
    pub host_content: Option<(nfm_sim::roster::PlayerCount, crate::SharedContent)>,
    pub notice: Option<String>,
    outgoing_state: Option<Vec<u8>>,
    pub state: Option<Vec<u8>>,
    pub(super) connecting: Option<nfm_runtime::Task<Result<Channel>>>,
    pub(super) channel: Option<Channel>,
    pub(super) endpoint: Endpoint,
    pub(super) selection: PlayerSelection,
    pub view: Option<View>,
    pub(super) pending: Option<(PlayerSelection, bool, u64)>,
    pub(super) visibility_pending: Option<(u64, bool)>,
    pub(super) settings_pending: Option<(u64, super::Settings)>,
    pub(super) commit: Option<(View, crate::SharedContent)>,
    pub(super) heard: Instant,
    pub(super) sent: Instant,
    pub(super) consumed: bool,
    pub returning: bool,
    pub(super) recovery: super::recovery::Recovery,
    assets: std::collections::BTreeMap<String, String>,
    shared: std::collections::BTreeSet<String>,
    pub(super) received_assets: std::collections::BTreeMap<String, String>,
    pub(super) requests: std::collections::VecDeque<Frame>,
}
impl Guest {
    pub fn new(
        network: Network,
        host: Route,
        endpoint: Endpoint,
        selection: PlayerSelection,
        spectating: bool,
        key: Option<String>,
        stream: &mut Option<Stream>,
    ) -> Result<Self> {
        let mut guest = Self {
            directory: None,
            relocated: None,
            relocation: None,
            route: None,
            recovery: super::recovery::Recovery::new_on(network.clone(), endpoint.address)?,
            spectating,
            key,
            identity: Identity::Fresh(format!(
                "{:016x}{:016x}",
                crate::identity::new_nonce()?,
                crate::identity::new_nonce()?
            )),
            host_content: None,
            notice: None,
            outgoing_state: None,
            state: None,
            connecting: if stream.is_some() {
                None
            } else {
                Some(Channel::connect_on(network.clone(), host, false)?)
            },
            channel: None,
            endpoint,
            selection,
            view: None,
            pending: None,
            settings_pending: None,
            visibility_pending: None,
            commit: None,
            heard: Instant::now(),
            sent: Instant::now(),
            consumed: false,
            returning: false,
            network,
            assets: std::collections::BTreeMap::default(),
            shared: std::collections::BTreeSet::default(),
            received_assets: std::collections::BTreeMap::default(),
            requests: std::collections::VecDeque::new(),
        };
        if let Some(stream) = stream.take() {
            guest.install_channel(Channel::new(stream))?;
        }
        Ok(guest)
    }
    pub(super) fn redirect(&mut self, address: impl Into<Route>) -> Result<()> {
        let address = address.into();
        self.connecting = Some(Channel::connect_on(self.network.clone(), address, true)?);
        self.channel = None;
        self.identity = Identity::Rejoin(self.identity.credential().to_owned());
        self.view = None;
        self.pending = None;
        self.settings_pending = None;
        self.visibility_pending = None;
        self.requests.clear();
        self.heard = Instant::now();
        self.sent = self.heard;
        Ok(())
    }
    pub fn leave(&mut self) -> Result<()> {
        if let Some(channel) = self.channel.take() {
            let mut messages = std::mem::take(&mut self.requests);
            messages.push_back(Frame::Leave);
            super::migration::send_departure(vec![(channel, messages)])?;
        }
        Ok(())
    }
    pub fn resume(&mut self, endpoint: Endpoint) -> Result<()> {
        self.endpoint = endpoint;
        self.consumed = false;
        self.commit = None;
        self.state = None;
        self.pending = None;
        self.settings_pending = None;
        self.visibility_pending = None;
        self.returning = false;
        self.heard = Instant::now();
        self.sent = self.heard;
        self.channel
            .as_mut()
            .ok_or(Error::MatchChanged)?
            .queue(&Frame::Endpoint(endpoint))?;
        Ok(())
    }
    pub fn share_car(&mut self, key: String, source: String) -> Result<()> {
        if self.commit.is_some() || self.assets.len() >= 16 {
            return Err(Error::MatchChanged);
        }
        if self.shared.insert(key.clone()) {
            self.received_assets.insert(key.clone(), source.clone());
            self.assets.insert(key, source);
        }
        Ok(())
    }
    pub fn select(&mut self, selection: PlayerSelection, ready: bool) -> Result<()> {
        if self.spectating {
            return Err(Error::Setup("spectators do not choose cars or ready up"));
        }
        if self.commit.is_some() {
            return Err(Error::MatchChanged);
        }
        let view = self
            .view
            .as_ref()
            .ok_or(Error::Setup("still connecting to lobby"))?;
        self.pending = Some((selection, ready, view.generation));
        Ok(())
    }
    pub(super) fn request(&mut self, frame: Frame) -> Result<()> {
        if self.requests.len() >= 16 {
            return Err(Error::MatchChanged);
        }
        self.requests.push_back(frame);
        Ok(())
    }
    pub(super) fn change_mode(
        &mut self,
        endpoint: Endpoint,
        selection: PlayerSelection,
        spectating: bool,
    ) -> Result<()> {
        if self.commit.is_some() || self.consumed {
            return Err(Error::MatchChanged);
        }
        let view = self.view.as_ref().ok_or(Error::MatchChanged)?;
        if !spectating && self.spectating && view.members.len() >= view.settings.capacity.get() {
            return Err(Error::Setup("room is full"));
        }
        self.pending = None;
        self.request(Frame::Mode {
            endpoint,
            selection,
            spectating,
        })
    }
    pub(super) fn publish_state(&mut self, state: Vec<u8>) {
        if state.len() <= crate::protocol::MAX_MANIFEST_BYTES {
            self.outgoing_state = Some(state);
        }
    }
    fn owner_request(&mut self, frame: Frame) -> Result<()> {
        if self.recovery.active {
            return Err(Error::Setup("recovering room connection"));
        }
        if self
            .view
            .as_ref()
            .is_none_or(|v| v.owner != self.endpoint.nonce)
            || self.requests.len() >= 16
        {
            return Err(Error::MatchChanged);
        }
        self.requests.push_back(frame);
        Ok(())
    }
    pub fn set_listed(&mut self, listed: bool) -> Result<()> {
        let revision = self.visibility_pending.as_ref().map_or(
            self.view
                .as_ref()
                .ok_or(Error::MatchChanged)?
                .visibility_revision,
            |(r, _)| *r,
        ) + 1;
        self.owner_request(Frame::Visibility { revision, listed })?;
        self.visibility_pending = Some((revision, listed));
        self.view.as_mut().ok_or(Error::MatchChanged)?.listed = listed;
        Ok(())
    }
    pub fn settings(&mut self, settings: super::Settings) -> Result<()> {
        let view = self.view.as_ref().ok_or(Error::MatchChanged)?;
        settings.validate_change(view)?;
        let revision = self
            .settings_pending
            .as_ref()
            .map_or(view.settings_revision, |(r, _)| *r)
            + 1;
        self.owner_request(Frame::Settings {
            revision,
            settings: settings.clone(),
        })?;
        self.settings_pending = Some((revision, settings.clone()));
        let view = self.view.as_mut().ok_or(Error::MatchChanged)?;
        view.settings = settings;
        for member in &mut view.members {
            member.ready = false;
        }
        Ok(())
    }
    pub fn transfer_host(&mut self, target: u64, manifest: crate::SharedContent) -> Result<()> {
        let view = self.view.as_ref().ok_or(Error::MatchChanged)?;
        if self.commit.is_some()
            || self.consumed
            || self.settings_pending.is_some()
            || !view.members.iter().any(|m| m.id == target)
            || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES
        {
            return Err(Error::MatchChanged);
        }
        let players = view.players()?;
        self.owner_request(Frame::TransferHost {
            target,
            players,
            manifest,
        })
    }
    pub fn start(&mut self, manifest: crate::SharedContent) -> Result<()> {
        if self.settings_pending.is_some() {
            return Err(Error::Setup("wait for room settings to be acknowledged"));
        }
        self.owner_request(Frame::RequestStart { manifest })
    }
    pub fn return_to_lobby(&mut self) -> Result<()> {
        self.owner_request(Frame::RequestReturn)
    }
    pub fn shared_cars(&self) -> std::collections::BTreeMap<String, String> {
        self.received_assets.clone()
    }
    fn finish_connecting(&mut self) -> Result<()> {
        if let Some(result) = self.connecting.as_mut().and_then(FutureExt::now_or_never) {
            self.connecting = None;
            self.install_channel(result?)?;
        }
        Ok(())
    }
    fn install_channel(&mut self, mut channel: Channel) -> Result<()> {
        channel.queue(&Frame::Hello {
            endpoint: self.endpoint,
            selection: self.selection.clone(),
            spectating: self.spectating,
            key: self.key.clone(),
            credential: self.identity.credential().to_owned(),
            rejoining: matches!(self.identity, Identity::Rejoin(_)),
        })?;
        self.channel = Some(channel);
        Ok(())
    }
    fn receive(&mut self, now: Instant) -> Result<()> {
        let Some(channel) = &mut self.channel else {
            return Ok(());
        };
        let received = channel.received_bytes();
        let frames = channel.receive()?;
        if channel.received_bytes() != received {
            self.heard = now;
        }
        let mut redirect = None;
        for frame in frames {
            let Some(frame) = self
                .recovery
                .message(frame, self.endpoint.nonce, now, channel)?
            else {
                continue;
            };
            match frame {
                Frame::ServerRedirect {
                    destination,
                    rejoining,
                } => redirect = Some((destination, rejoining)),
                Frame::ReplicaCommit(id) => {
                    self.recovery.commit(id)?;
                    if self.consumed
                        && let Some(replica) = &self.recovery.committed
                    {
                        self.view = Some(replica.view.clone());
                    }
                }
                Frame::Notice(message) => self.notice = Some(message),
                Frame::HostContent { players, manifest } if self.commit.is_none() => {
                    self.host_content = Some((players, manifest));
                }
                Frame::Asset { key, source } if self.commit.is_none() => {
                    receive_car(&mut self.received_assets, key, source)?;
                }
                Frame::View(mut view) if self.commit.is_none() => {
                    view.validate(self.endpoint.nonce)?;
                    if let Some((revision, settings)) = &self.settings_pending {
                        if view.settings_revision < *revision {
                            view.settings = settings.clone();
                        } else {
                            self.settings_pending = None;
                            if let Some((_, _, generation)) = &mut self.pending {
                                *generation = view.generation;
                            }
                        }
                    }
                    reconcile_visibility(&mut view, &mut self.visibility_pending);
                    self.spectating = view.spectators.contains(&self.endpoint.nonce);
                    if let Some(member) = view.members.iter().find(|m| m.id == self.endpoint.nonce)
                    {
                        self.selection.clone_from(&member.selection);
                    }
                    self.view = Some(view);
                }
                Frame::Start { view, manifest } if self.commit.is_none() => {
                    view.validate(self.endpoint.nonce)?;
                    if !view.can_start() || (view.kind == Kind::Casual && manifest.is_empty()) {
                        return Err(Error::MatchChanged);
                    }
                    channel.queue(&Frame::Ack(view.generation))?;
                    self.view = Some(view.clone());
                    self.commit = Some((view, manifest));
                    self.pending = None;
                }
                Frame::SpectatorState { state } if self.spectating => {
                    self.state = Some(state);
                }
                Frame::Rejected(reason) => return Err(Error::LobbyRejected(reason)),
                Frame::Heartbeat => {}
                Frame::Return(generation)
                    if (self.consumed || self.spectating)
                        && self
                            .view
                            .as_ref()
                            .is_some_and(|view| view.generation == generation) =>
                {
                    self.returning = true;
                    if self.spectating {
                        self.commit = None;
                    }
                }
                _ => return Err(Error::Setup("unexpected lobby response")),
            }
        }
        if let Some((destination, rejoining)) = redirect {
            self.relocate(destination, rejoining)?;
        }
        Ok(())
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if self.poll_relocation()? {
            return Ok(());
        }
        self.recovery
            .poll(self.endpoint.nonce, self.identity.credential(), now)?;
        if self.recovery.active {
            return Ok(());
        }
        self.finish_connecting()?;
        if let Err(error) = self.receive(now) {
            if matches!(error, Error::Io(_)) && self.recovery.lost_primary(now) {
                self.channel = None;
                return Ok(());
            }
            return Err(error);
        }
        let Some(channel) = &mut self.channel else {
            return Ok(());
        };
        if self.recovery.active {
            self.channel = None;
            return Ok(());
        }
        if channel.closed || now.saturating_duration_since(self.heard) > Duration::from_secs(15) {
            if self.recovery.lost_primary(now) {
                self.channel = None;
                return Ok(());
            }
            return Err(Error::Setup("lobby host disconnected or timed out"));
        }
        if channel.flushed()
            && let Some(request) = self.requests.pop_front()
        {
            let size = request.payload_size();
            channel.queue_sized(size, move || request)?;
            self.sent = now;
        }
        if channel.flushed()
            && let Some(state) = self.outgoing_state.take()
        {
            channel.queue_sized(state.len(), move || Frame::SpectatorState { state })?;
        }
        if channel.flushed() && self.commit.is_none() {
            if let Some((key, source)) = self.assets.pop_first() {
                channel.queue_sized(source.len(), move || Frame::Asset { key, source })?;
                self.sent = now;
            } else if self.settings_pending.is_none()
                && let Some((selection, ready, generation)) = self.pending.take()
            {
                channel.queue(&Frame::Change {
                    selection,
                    ready,
                    generation,
                })?;
                self.sent = now;
            } else if now.saturating_duration_since(self.sent) >= Duration::from_secs(2) {
                channel.queue(&Frame::Heartbeat)?;
                self.sent = now;
            }
        }
        if channel.flushed() && now.saturating_duration_since(self.sent) >= Duration::from_secs(2) {
            channel.queue(&Frame::Heartbeat)?;
            self.sent = now;
        }
        channel.flush()
    }
    pub fn take_commit(&mut self) -> Option<(View, crate::SharedContent)> {
        if self.consumed || !self.channel.as_ref()?.flushed() {
            return None;
        }
        let commit = self.commit.take()?;
        self.consumed = true;
        Some(commit)
    }
}

/// Preserve the latest local toggle until its revision is acknowledged.
fn reconcile_visibility(view: &mut View, pending: &mut Option<(u64, bool)>) {
    if let Some((revision, listed)) = *pending {
        if view.visibility_revision < revision {
            view.listed = listed;
        } else {
            *pending = None;
        }
    }
}

fn receive_car(
    assets: &mut std::collections::BTreeMap<String, String>,
    key: String,
    source: String,
) -> Result<()> {
    if super::shared_car_key(&source)? != key || (assets.len() >= 256 && !assets.contains_key(&key))
    {
        return Err(Error::InvalidManifest);
    }
    assets.insert(key, source);
    Ok(())
}
