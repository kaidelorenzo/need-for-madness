use super::{Channel, Error, Frame, Kind, Member, Result, Settings, View};
use crate::link::{Listener as TcpListener, Network, Route};
use nfm_sim::player::PlayerSelection;
use std::time::Instant;
use std::{io, time::Duration};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Pending,
    Probe,
    Sent,
    Acknowledged,
    Returning,
}
pub(super) struct Guest {
    pub(super) channel: Channel,
    pub(super) source: Route,
    pub(super) id: Option<u64>,
    pub(super) spectating: bool,
    pub(super) credential: Option<String>,
    last_state: Option<u32>,
    pub(super) restored: Option<(usize, PlayerSelection)>,
    heard: Instant,
    dirty: bool,
    delivery: Delivery,
    sent: Instant,
    shared: std::collections::BTreeSet<String>,
    replica: Option<[u8; 32]>,
    replica_commit: Option<[u8; 32]>,
    pub(super) redirected: bool,
    pub(super) handoff_rejoining: Option<bool>,
}
impl Guest {
    fn queue_asset(&mut self, key: &str, source: &str) -> Result<()> {
        let asset_key = key.to_owned();
        let source = source.to_owned();
        self.channel
            .queue_sized(source.len(), move || Frame::Asset {
                key: asset_key,
                source,
            })?;
        self.shared.insert(key.to_owned());
        self.channel.flush()
    }
}
pub(super) struct Host {
    pub(super) handoff: super::transfer::Handoff,
    pub(super) listener: TcpListener,
    pub(super) bind: Route,
    pub(super) local: Option<u64>,
    pub transferred_content: Option<(nfm_sim::roster::PlayerCount, crate::SharedContent)>,
    pub start_request: Option<crate::SharedContent>,
    pub state: Option<(u32, Vec<u8>)>,
    pub view: View,
    pub(super) guests: Vec<Guest>,
    pub reservations: Vec<super::rejoin::Reservation>,
    pub(super) manifest: Option<crate::SharedContent>,
    pub(super) consumed: bool,
    returning: bool,
    pub(super) content: Option<(nfm_sim::roster::PlayerCount, crate::SharedContent)>,
    pub(super) local_state: Option<Vec<u8>>,
    pub(super) primary: super::recovery::Primary,
    pub(super) secret: String,
    pub(super) recovery_join: bool,
    pub assets: std::collections::BTreeMap<String, String>,
}
impl Host {
    pub(super) fn notice_owner(&mut self, message: &str) -> Result<()> {
        if let Some(guest) = self
            .guests
            .iter_mut()
            .find(|guest| guest.id == Some(self.view.owner))
        {
            guest.channel.queue(&Frame::Notice(message.to_owned()))?;
        }
        Ok(())
    }
    pub fn new(
        bind: Route,
        kind: Kind,
        settings: Settings,
        local: u64,
        selection: PlayerSelection,
    ) -> Result<Self> {
        Self::new_on(Network::Ip, bind, kind, settings, local, selection)
    }
    #[allow(
        clippy::needless_pass_by_value,
        reason = "Factory ownership agrees with the IP host constructor"
    )]
    pub fn new_on(
        network: Network,
        bind: Route,
        kind: Kind,
        settings: Settings,
        local: u64,
        selection: PlayerSelection,
    ) -> Result<Self> {
        let listener = network.listen(bind)?;
        Self::with_listener(listener, bind, kind, settings, local, selection)
    }
    pub(super) fn with_listener(
        listener: TcpListener,
        bind: Route,
        kind: Kind,
        settings: Settings,
        local: u64,
        selection: PlayerSelection,
    ) -> Result<Self> {
        let secret = format!(
            "{:016x}{:016x}",
            crate::identity::new_nonce()?,
            crate::identity::new_nonce()?
        );
        let mut primary = super::recovery::Primary::new(local);
        primary
            .verifiers
            .insert(local, *blake3::hash(secret.as_bytes()).as_bytes());
        Ok(Self {
            handoff: super::transfer::Handoff::Open,
            listener,
            bind,
            local: Some(local),
            transferred_content: None,
            start_request: None,
            state: None,
            view: View {
                kind,
                owner: local,
                departed: Vec::new(),
                room_key: None,
                listed: true,
                visibility_revision: 0,
                settings,
                generation: 1,
                settings_revision: 0,
                spectators: Vec::new(),
                members: vec![Member {
                    id: local,
                    address: bind,
                    selection,
                    ready: false,
                }],
            },
            guests: Vec::new(),
            reservations: Vec::new(),
            manifest: None,
            consumed: false,
            returning: false,
            content: None,
            local_state: None,
            primary,
            secret,
            recovery_join: false,
            assets: std::collections::BTreeMap::default(),
        })
    }
    pub fn dedicated(
        bind: Route,
        settings: Settings,
        owner: u64,
        key: String,
        listed: bool,
    ) -> Result<Self> {
        let mut host = Self::new(
            bind,
            Kind::Authoritative,
            settings,
            owner,
            PlayerSelection::default(),
        )?;
        host.view.members.clear();
        host.local = None;
        host.view.room_key = Some(key);
        host.view.listed = listed;
        Ok(host)
    }
    pub fn connected_players(&self) -> usize {
        usize::from(
            self.local
                .is_some_and(|id| self.view.members.iter().any(|m| m.id == id)),
        ) + self
            .guests
            .iter()
            .filter(|g| g.id.is_some() && !g.spectating)
            .count()
    }
    pub(super) fn changed(&mut self, invalidate: bool) {
        self.primary.dirty = true;
        if invalidate {
            self.view.generation += 1;
            for member in &mut self.view.members {
                member.ready = false;
            }
        }
        for guest in &mut self.guests {
            guest.dirty = true;
        }
    }
    pub fn share_car(&mut self, key: String, source: String) -> Result<()> {
        if self.handoff.is_frozen() || self.manifest.is_some() {
            return Err(Error::MatchChanged);
        }
        if !self.assets.contains_key(&key)
            && (self.assets.len() >= 256
                || self.assets.values().map(String::len).sum::<usize>() + source.len()
                    > crate::protocol::MAX_MANIFEST_BYTES)
        {
            return Err(Error::InvalidManifest);
        }
        self.assets.insert(key, source);
        Ok(())
    }
    pub fn select(&mut self, selection: PlayerSelection, ready: bool) -> Result<()> {
        if self.handoff.is_frozen() || self.manifest.is_some() {
            return Err(Error::MatchChanged);
        }
        let member = self
            .view
            .members
            .iter_mut()
            .find(|m| Some(m.id) == self.local)
            .ok_or(Error::MatchChanged)?;
        member.ready = ready
            && member.selection == selection
            && selection.car.as_ref().is_none_or(|key| {
                nfm_sim::catalog::CAR_NAMES.contains(&key.as_str()) || self.assets.contains_key(key)
            });
        member.selection = selection;
        self.changed(false);
        Ok(())
    }
    pub fn owns_controls(&self) -> bool {
        self.local.is_none_or(|id| id == self.view.owner)
    }
    pub fn transfer_host(
        &mut self,
        target: u64,
        players: nfm_sim::roster::PlayerCount,
        manifest: crate::SharedContent,
    ) -> Result<()> {
        if self.manifest.is_some() || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES {
            return Err(Error::MatchChanged);
        }
        if !self.view.members.iter().any(|m| m.id == target) {
            return Err(Error::Setup("choose a connected driver as host"));
        }
        if self.local == Some(target) {
            self.transferred_content = Some((players, manifest));
        } else {
            let guest = self
                .guests
                .iter_mut()
                .find(|g| !g.spectating && g.id == Some(target))
                .ok_or(Error::MatchChanged)?;
            let size = manifest.len();
            guest
                .channel
                .queue_sized(size, move || Frame::HostContent { players, manifest })?;
        }
        self.view.owner = target;
        self.changed(false);
        Ok(())
    }
    pub fn settings(&mut self, settings: Settings) -> Result<()> {
        if !self.has_quorum() {
            return Err(Error::Setup("waiting for room majority"));
        }
        if self.handoff.is_frozen() || self.manifest.is_some() {
            return Err(Error::MatchChanged);
        }
        settings.validate_change(&self.view)?;
        if self.view.settings != settings {
            self.view.settings = settings;
            self.view.settings_revision += 1;
            self.changed(true);
        }
        Ok(())
    }
    pub fn start(&mut self, manifest: crate::SharedContent) -> Result<()> {
        if !self.has_quorum() {
            return Err(Error::Setup("waiting for room majority"));
        }
        if self.handoff.is_frozen()
            || self.manifest.is_some()
            || !self.view.can_start()
            || self
                .guests
                .iter()
                .any(|g| g.id.is_none() && g.delivery != Delivery::Probe)
            || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES
            || (self.view.kind == Kind::Casual && manifest.is_empty())
        {
            return Err(Error::Setup("all players must be ready before starting"));
        }
        self.manifest = Some(manifest);
        self.changed(false);
        Ok(())
    }
    pub fn return_to_lobby(&mut self) -> Result<()> {
        if !self.has_quorum() {
            return Err(Error::Setup("waiting for room majority"));
        }
        if !self.consumed || self.manifest.is_none() {
            return Err(Error::MatchChanged);
        }
        self.returning = true;
        for guest in self.guests.iter_mut().filter(|g| g.spectating) {
            guest.channel.queue(&Frame::Return(self.view.generation))?;
            guest.delivery = Delivery::Returning;
        }
        Ok(())
    }
    pub fn returning(&self) -> bool {
        self.returning
            && self
                .guests
                .iter()
                .all(|g| g.spectating || (g.delivery == Delivery::Returning && g.channel.flushed()))
    }
    pub fn resume(&mut self, endpoint: super::Endpoint) {
        self.manifest = None;
        self.view.departed.clear();
        self.state = None;
        self.consumed = false;
        self.returning = false;
        if let Some(id) = self.local
            && let Some(member) = self.view.members.iter_mut().find(|m| m.id == id)
        {
            member.address = member.address.with_port(endpoint.address.port());
        }
        for guest in &mut self.guests {
            guest.delivery = Delivery::Pending;
            guest.last_state = None;
            guest.heard = Instant::now();
            guest.sent = guest.heard;
        }
        let host = self
            .local
            .filter(|id| self.view.members.iter().any(|m| m.id == *id));
        self.view
            .members
            .retain(|m| Some(m.id) == host || self.guests.iter().any(|g| g.id == Some(m.id)));
        self.view
            .spectators
            .retain(|id| self.local == Some(*id) || self.guests.iter().any(|g| g.id == Some(*id)));
        self.changed(true);
    }
    fn endpoint(&mut self, index: usize, mut endpoint: super::Endpoint) -> Result<()> {
        if self.guests[index].id != Some(endpoint.nonce) {
            return Err(Error::MatchChanged);
        }
        if endpoint.address.is_unspecified() || endpoint.address.native() {
            endpoint.address = endpoint.address.observed(self.guests[index].source)?;
        }
        if !endpoint.address.reachable()
            || !endpoint.address.same_family(self.bind)
            || self
                .view
                .members
                .iter()
                .any(|member| member.id != endpoint.nonce && member.address == endpoint.address)
        {
            return Err(Error::Setup("invalid returning peer endpoint"));
        }
        let member = self
            .view
            .members
            .iter_mut()
            .find(|member| member.id == endpoint.nonce)
            .ok_or(Error::MatchChanged)?;
        member.address = endpoint.address;
        member.ready = false;
        self.changed(false);
        Ok(())
    }
    pub fn remove(&mut self, id: u64) -> Result<()> {
        if self.manifest.is_some() || id == self.view.owner {
            return Err(Error::MatchChanged);
        }
        self.guests.retain(|g| g.id != Some(id));
        self.view.members.retain(|m| m.id != id);
        self.changed(true);
        Ok(())
    }
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        if !self.handoff.is_frozen() {
            self.reservations.retain(|r| r.expires > now);
        }
        for _ in 0..32 {
            match self.listener.accept() {
                Ok((stream, source)) => {
                    if self.returning || self.guests.len() >= self.view.settings.capacity.get() + 32
                    {
                        continue;
                    }
                    if self.bind.is_unspecified() {
                        self.bind = self.bind.observed(stream.local_addr()?)?;
                    }
                    if let Some(member) = self
                        .view
                        .members
                        .iter_mut()
                        .find(|m| Some(m.id) == self.local)
                        && member.address.is_unspecified()
                    {
                        member.address = member.address.observed(stream.local_addr()?)?;
                    }
                    self.guests.push(Guest {
                        channel: Channel::new(stream),
                        source,
                        id: None,
                        spectating: false,
                        credential: None,
                        last_state: None,
                        restored: None,
                        heard: now,
                        dirty: true,
                        delivery: Delivery::Pending,
                        sent: now,
                        shared: std::collections::BTreeSet::default(),
                        replica: None,
                        replica_commit: None,
                        redirected: false,
                        handoff_rejoining: None,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            }
        }
        let mut index = 0;
        while index < self.guests.len() {
            let result = self.poll_guest(index, now);
            if let Err(error) = result {
                if self.manifest.is_some()
                    && !self.consumed
                    && !self.guests[index].spectating
                    && self.guests[index].id.is_some()
                {
                    return Err(error);
                }
                if self.guests[index].id.is_none() {
                    let _ = self.guests[index]
                        .channel
                        .queue(&Frame::Rejected(error.to_string()));
                    let _ = self.guests[index].channel.flush();
                }
                let guest = self.guests.remove(index);
                if !self.handoff.is_frozen() {
                    self.reserve(&guest, now);
                }
                if let Some(id) = guest.id
                    && self.manifest.is_some()
                    && !self.view.departed.contains(&id)
                {
                    self.view.departed.push(id);
                    self.changed(false);
                }
                if guest.spectating {
                    self.view.spectators.retain(|id| Some(*id) != guest.id);
                    self.changed(false);
                    continue;
                }
                if guest.id == Some(self.view.owner) {
                    self.succeed(guest.id.unwrap())?;
                }
                if self.manifest.is_none()
                    && let Some(id) = guest.id
                {
                    self.view.members.retain(|m| m.id != id);
                    if self.view.owner == id
                        && let Some(member) = self.view.members.first()
                    {
                        self.view.owner = member.id;
                    }
                    self.changed(true);
                }
            } else {
                index += 1;
            }
        }
        self.prepare_replica()?;
        self.commit_replica();
        Ok(())
    }
    fn poll_guest(&mut self, index: usize, now: Instant) -> Result<()> {
        let received = self.guests[index].channel.received_bytes();
        let frames = self.guests[index].channel.receive()?;
        if self.guests[index].channel.received_bytes() != received {
            self.guests[index].heard = now;
        }
        for frame in frames {
            self.frame(index, frame)?;
        }
        let guest = &mut self.guests[index];
        if guest.delivery == Delivery::Probe {
            guest.channel.flush()?;
            return if guest.channel.flushed() {
                Err(Error::Setup("election probe complete"))
            } else {
                Ok(())
            };
        }
        if guest.channel.flushed()
            && !guest.redirected
            && (guest.id.is_some() || guest.handoff_rejoining.is_some())
            && let Some(destination) = self.handoff.destination()
        {
            guest.channel.queue(&Frame::ServerRedirect {
                destination,
                rejoining: guest.id.is_some() || guest.handoff_rejoining == Some(true),
            })?;
            guest.redirected = true;
        }
        let timeout = if guest.id.is_some() { 15 } else { 3 };
        if guest.channel.closed
            || now.saturating_duration_since(guest.heard) > Duration::from_secs(timeout)
        {
            return Err(Error::Setup("lobby peer disconnected"));
        }
        if guest.channel.flushed()
            && guest.id.is_some()
            && let Some((key, source)) = self
                .assets
                .iter()
                .find(|(key, _)| !guest.shared.contains(*key))
        {
            return guest.queue_asset(key, source);
        }
        if guest.channel.flushed()
            && guest.id.is_some()
            && let Some(frame) = self.primary.frame(
                guest.id.unwrap(),
                &mut guest.replica,
                &mut guest.replica_commit,
            )
        {
            let size = frame.payload_size();
            guest.channel.queue_sized(size, move || frame)?;
            return guest.channel.flush();
        }
        if matches!(guest.delivery, Delivery::Acknowledged | Delivery::Returning) {
            if guest.channel.flushed() {
                if self.returning && guest.delivery != Delivery::Returning {
                    guest.channel.queue(&Frame::Return(self.view.generation))?;
                    guest.delivery = Delivery::Returning;
                } else if guest.spectating
                    && let Some((frame, state)) = &self.state
                    && guest.last_state != Some(*frame)
                {
                    guest.channel.queue(&Frame::SpectatorState {
                        state: state.clone(),
                    })?;
                    guest.last_state = Some(*frame);
                    guest.sent = now;
                } else if now.saturating_duration_since(guest.sent) >= Duration::from_secs(2) {
                    guest.channel.queue(&Frame::Heartbeat)?;
                    guest.sent = now;
                }
            }
            return guest.channel.flush();
        }
        if guest.channel.flushed() && guest.id.is_some() {
            if let Some(manifest) = &self.manifest {
                if guest.delivery == Delivery::Pending
                    && (self.view.kind != Kind::Casual
                        || self.primary.committed.as_ref().is_some_and(|r| r.frozen))
                {
                    let size = manifest.len();
                    let view = self.view.clone();
                    let manifest = manifest.clone();
                    guest
                        .channel
                        .queue_sized(size, move || Frame::Start { view, manifest })?;
                    guest.delivery = Delivery::Sent;
                }
            } else if guest.dirty {
                guest.channel.queue(&Frame::View(self.view.clone()))?;
                guest.dirty = false;
            }
        }
        guest.channel.flush()
    }
    fn validate_join(&self, id: u64, spectating: bool, key: Option<&str>) -> Result<()> {
        if key != self.view.room_key.as_deref() {
            return Err(Error::Setup("room key does not match"));
        }
        if self.local.is_none()
            && !spectating
            && self.view.members.is_empty()
            && self.reservations.is_empty()
            && self.view.owner != 0
            && id != self.view.owner
        {
            return Err(Error::Setup("waiting for the room creator"));
        }
        if spectating {
            if self.view.spectators.len() >= 32 && !self.view.spectators.contains(&id) {
                return Err(Error::Setup("spectator capacity reached"));
            }
        } else if (self.manifest.is_some()
            && !(self.recovery_join && self.view.members.iter().any(|m| m.id == id)))
            || (self.view.members.len() >= self.view.settings.capacity.get()
                && !self.view.members.iter().any(|m| m.id == id))
        {
            return Err(Error::Setup("room is racing or full"));
        }
        Ok(())
    }
    fn hello(
        &mut self,
        index: usize,
        mut endpoint: super::Endpoint,
        selection: nfm_sim::player::PlayerSelection,
        spectating: bool,
    ) -> Result<()> {
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        if endpoint.address.is_unspecified() || endpoint.address.native() {
            endpoint.address = endpoint.address.observed(self.guests[index].source)?;
        }
        if !endpoint.address.reachable()
            || !endpoint.address.same_family(self.bind)
            || self.view.spectators.contains(&endpoint.nonce)
            || self
                .view
                .members
                .iter()
                .any(|m| m.id == endpoint.nonce || m.address == endpoint.address)
        {
            return Err(Error::Setup("invalid joining peer"));
        }
        self.guests[index].id = Some(endpoint.nonce);
        self.guests[index].spectating = spectating;
        if spectating {
            self.view.spectators.push(endpoint.nonce);
            self.changed(false);
            return Ok(());
        }
        let (position, selection) = self.guests[index]
            .restored
            .take()
            .unwrap_or((self.view.members.len(), selection));
        let position = position.min(self.view.members.len());
        self.view.members.insert(
            position,
            Member {
                id: endpoint.nonce,
                address: endpoint.address,
                selection,
                ready: self.recovery_join && self.manifest.is_some(),
            },
        );
        if !self.view.members.iter().any(|m| m.id == self.view.owner) {
            self.view.owner = endpoint.nonce;
            if let Some((players, manifest)) = self.content.clone() {
                self.transfer_host(endpoint.nonce, players, manifest)?;
            }
        }
        self.changed(self.manifest.is_none());
        Ok(())
    }
    fn request_start(&mut self, manifest: crate::SharedContent) -> Result<()> {
        if self.local.is_some() {
            self.start(manifest)
        } else {
            self.start_request = Some(manifest);
            Ok(())
        }
    }
    fn owner_frame(&mut self, index: usize, frame: Frame) -> Result<Option<Frame>> {
        match frame {
            Frame::CacheContent { players, manifest }
                if self.guests[index].id == Some(self.view.owner) && self.manifest.is_none() =>
            {
                self.content = Some((players, manifest));
                self.primary.dirty = true;
            }
            Frame::TransferHost {
                target,
                players,
                manifest,
            } if self.guests[index].id == Some(self.view.owner) => {
                self.transfer_host(target, players, manifest)?;
            }
            Frame::Visibility { revision, listed }
                if self.guests[index].id == Some(self.view.owner)
                    && revision > self.view.visibility_revision =>
            {
                self.view.listed = listed;
                self.view.visibility_revision = revision;
                self.changed(false);
            }
            Frame::Settings { revision, settings }
                if self.guests[index].id == Some(self.view.owner)
                    && revision > self.view.settings_revision =>
            {
                self.settings(settings)?;
                self.view.settings_revision = revision;
                self.changed(false);
            }
            Frame::RequestStart { manifest }
                if self.guests[index].id == Some(self.view.owner)
                    && self.view.can_start()
                    && self.manifest.is_none() =>
            {
                self.request_start(manifest)?;
            }
            Frame::RequestReturn if self.guests[index].id == Some(self.view.owner) => {
                self.return_to_lobby()?;
            }
            // Valid edits can already be in flight when their sender gives up
            // ownership. They must not mutate the room or disconnect that player.
            Frame::CacheContent { .. }
            | Frame::TransferHost { .. }
            | Frame::Visibility { .. }
            | Frame::Settings { .. }
            | Frame::RequestStart { .. }
            | Frame::RequestReturn => {}
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
    fn recovery_frame(&mut self, index: usize, frame: Frame) -> Result<Option<Frame>> {
        match frame {
            Frame::ReplicaAck(id) => {
                let peer = self.guests[index].id.ok_or(Error::MatchChanged)?;
                self.primary.ack(peer, id);
            }
            Frame::ElectionRequest(request) if self.guests[index].id.is_none() => {
                if let Some((replica, certificate)) = &self.primary.certificate
                    && replica.auth(request.candidate.nonce, &request.credential)
                {
                    self.guests[index]
                        .channel
                        .queue(&Frame::ElectionCommit(certificate.clone()))?;
                    self.guests[index].delivery = Delivery::Probe;
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
    fn switch_mode(
        &mut self,
        index: usize,
        endpoint: super::Endpoint,
        selection: PlayerSelection,
        spectating: bool,
    ) -> Result<()> {
        if self.guests[index].id != Some(endpoint.nonce) {
            return Err(Error::MatchChanged);
        }
        match self.change_mode(endpoint, selection, spectating) {
            Ok(()) => self.guests[index].spectating = spectating,
            Err(error) => self.guests[index]
                .channel
                .queue(&Frame::Notice(error.to_string()))?,
        }
        Ok(())
    }
    fn frame(&mut self, index: usize, frame: Frame) -> Result<()> {
        let Some(frame) = self.transfer_frame(index, frame)? else {
            return Ok(());
        };
        let Some(frame) = self.recovery_frame(index, frame)? else {
            return Ok(());
        };
        let Some(frame) = self.owner_frame(index, frame)? else {
            return Ok(());
        };
        match frame {
            Frame::Mode {
                endpoint,
                selection,
                spectating,
            } => {
                self.switch_mode(index, endpoint, selection, spectating)?;
            }
            Frame::SpectatorState { state }
                if self.view.kind == Kind::Casual
                    && self.guests[index].id
                        == self
                            .view
                            .members
                            .iter()
                            .find(|m| !self.view.departed.contains(&m.id))
                            .map(|m| m.id) =>
            {
                self.publish_state(0, state);
            }
            Frame::Leave => {
                self.guests[index].credential = None;
                return Err(Error::Setup("player left the room"));
            }
            Frame::Hello {
                endpoint,
                selection,
                spectating,
                key,
                credential,
                rejoining,
            } if self.guests[index].id.is_none() => {
                self.validate_join(endpoint.nonce, spectating, key.as_deref())?;
                self.accept_identity(index, endpoint.nonce, &credential, rejoining, spectating)?;
                self.hello(index, endpoint, selection, spectating)?;
                self.primary.verifiers.insert(
                    endpoint.nonce,
                    *blake3::hash(credential.as_bytes()).as_bytes(),
                );
                self.guests[index].credential = Some(credential);
            }
            Frame::Asset { key, source } if self.manifest.is_none() => {
                if super::shared_car_key(&source)? != key {
                    return Err(Error::InvalidManifest);
                }
                self.share_car(key, source)?;
            }
            Frame::Change {
                selection,
                ready,
                generation,
            } if self.manifest.is_none() => {
                selection.validate().map_err(|_| Error::InvalidManifest)?;
                let id = self.guests[index].id.ok_or(Error::MatchChanged)?;
                let member = self
                    .view
                    .members
                    .iter_mut()
                    .find(|m| m.id == id)
                    .ok_or(Error::MatchChanged)?;
                member.ready = ready
                    && generation == self.view.generation
                    && member.selection == selection
                    && selection.car.as_ref().is_none_or(|key| {
                        nfm_sim::catalog::CAR_NAMES.contains(&key.as_str())
                            || self.assets.contains_key(key)
                    });
                member.selection = selection;
                self.changed(false);
            }
            Frame::Ack(generation)
                if self.manifest.is_some()
                    && self.guests[index].delivery == Delivery::Sent
                    && generation == self.view.generation =>
            {
                self.guests[index].delivery = Delivery::Acknowledged;
            }
            // A loading spectator can acknowledge the old Start after players
            // have already returned. It must not hold up or leave the next lobby.
            Frame::Ack(generation) if generation < self.view.generation => {}
            Frame::Endpoint(endpoint) if self.manifest.is_none() || self.returning => {
                if !self.guests[index].spectating {
                    self.endpoint(index, endpoint)?;
                }
            }
            Frame::Heartbeat => self.guests[index].dirty = true,
            // Input sent before the commit may arrive after the host froze the roster.
            Frame::Change { .. } | Frame::Asset { .. } if self.manifest.is_some() => {}
            _ => return Err(Error::Setup("unexpected lobby request")),
        }
        Ok(())
    }
    pub fn take_commit(&mut self) -> Option<(View, crate::SharedContent)> {
        if self.consumed
            || !self.guests.iter().all(|g| {
                g.spectating || matches!(g.delivery, Delivery::Acknowledged | Delivery::Returning)
            })
        {
            return None;
        }
        let manifest = self.manifest.as_ref()?.clone();
        self.consumed = true;
        Some((self.view.clone(), manifest))
    }
}

impl nfm_io::Ready for Host {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        let mut ready =
            self.listener.poll_ready(cx).is_ready() | self.primary.poll_ready(cx).is_ready();
        for guest in &mut self.guests {
            ready |= guest.channel.poll_ready(cx).is_ready();
        }
        if ready {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    }
}
