use super::{Channel, Error, Frame, Kind, Member, Result, Settings, View};
use nfm_sim::player::PlayerSelection;
use std::{io, net::TcpListener, time::Duration};
use std::{net::SocketAddr, time::Instant};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Delivery {
    Pending,
    Sent,
    Acknowledged,
    Returning,
}
struct Guest {
    channel: Channel,
    source: SocketAddr,
    id: Option<u64>,
    heard: Instant,
    dirty: bool,
    delivery: Delivery,
    sent: Instant,
    shared: std::collections::BTreeSet<String>,
}
pub(super) struct Host {
    listener: TcpListener,
    bind: SocketAddr,
    local: bool,
    pub start_request: Option<Vec<u8>>,
    pub view: View,
    guests: Vec<Guest>,
    manifest: Option<Vec<u8>>,
    consumed: bool,
    returning: bool,
    pub assets: std::collections::BTreeMap<String, String>,
}
impl Host {
    pub fn new(
        bind: SocketAddr,
        kind: Kind,
        settings: Settings,
        local: u64,
        selection: PlayerSelection,
    ) -> Result<Self> {
        let listener = TcpListener::bind(bind)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            bind,
            local: true,
            start_request: None,
            view: View {
                kind,
                owner: local,
                settings,
                generation: 1,
                settings_revision: 0,
                members: vec![Member {
                    id: local,
                    address: bind,
                    selection,
                    ready: false,
                }],
            },
            guests: Vec::new(),
            manifest: None,
            consumed: false,
            returning: false,
            assets: std::collections::BTreeMap::default(),
        })
    }
    pub fn dedicated(bind: SocketAddr, settings: Settings, owner: u64) -> Result<Self> {
        let mut host = Self::new(
            bind,
            Kind::Authoritative,
            settings,
            owner,
            PlayerSelection::default(),
        )?;
        host.view.members.clear();
        host.local = false;
        Ok(host)
    }
    pub fn connected_players(&self) -> usize {
        usize::from(self.local) + self.guests.iter().filter(|g| g.id.is_some()).count()
    }
    fn changed(&mut self, invalidate: bool) {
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
        if self.manifest.is_some() {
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
        if self.manifest.is_some() {
            return Err(Error::MatchChanged);
        }
        let member = &mut self.view.members[0];
        member.ready = ready
            && member.selection == selection
            && selection.car.as_ref().is_none_or(|key| {
                nfm_sim::catalog::CAR_NAMES.contains(&key.as_str()) || self.assets.contains_key(key)
            });
        member.selection = selection;
        self.changed(false);
        Ok(())
    }
    pub fn settings(&mut self, settings: Settings) -> Result<()> {
        if self.manifest.is_some() {
            return Err(Error::MatchChanged);
        }
        settings.validate(self.view.members.len())?;
        if self.view.settings != settings {
            self.view.settings = settings;
            self.view.settings_revision += 1;
            self.changed(true);
        }
        Ok(())
    }
    pub fn start(&mut self, manifest: Vec<u8>) -> Result<()> {
        if self.manifest.is_some()
            || !self.view.can_start()
            || self.guests.iter().any(|g| g.id.is_none())
            || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES
            || (self.view.kind == Kind::Casual && manifest.is_empty())
        {
            return Err(Error::Setup("all players must be ready before starting"));
        }
        self.manifest = Some(manifest);
        Ok(())
    }
    pub fn return_to_lobby(&mut self) -> Result<()> {
        if !self.consumed || self.manifest.is_none() {
            return Err(Error::MatchChanged);
        }
        self.returning = true;
        Ok(())
    }
    pub fn returning(&self) -> bool {
        self.returning
            && self
                .guests
                .iter()
                .all(|g| g.delivery == Delivery::Returning && g.channel.flushed())
    }
    pub fn resume(&mut self, endpoint: super::Endpoint) {
        self.manifest = None;
        self.consumed = false;
        self.returning = false;
        if self.local {
            self.view.members[0]
                .address
                .set_port(endpoint.address.port());
        }
        for guest in &mut self.guests {
            guest.delivery = Delivery::Pending;
            guest.heard = Instant::now();
            guest.sent = guest.heard;
        }
        let host = self.local.then(|| self.view.members[0].id);
        self.view
            .members
            .retain(|m| Some(m.id) == host || self.guests.iter().any(|g| g.id == Some(m.id)));
        self.changed(true);
    }
    fn endpoint(&mut self, index: usize, mut endpoint: super::Endpoint) -> Result<()> {
        if self.guests[index].id != Some(endpoint.nonce) {
            return Err(Error::MatchChanged);
        }
        if endpoint.address.ip().is_unspecified() {
            endpoint.address.set_ip(self.guests[index].source.ip());
        }
        if !crate::config::reachable(endpoint.address)
            || endpoint.address.is_ipv4() != self.bind.is_ipv4()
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
        for _ in 0..32 {
            match self.listener.accept() {
                Ok((stream, source)) => {
                    if self.manifest.is_some()
                        || self.guests.len() + usize::from(self.local)
                            >= self.view.settings.capacity.get()
                    {
                        continue;
                    }
                    if self.local && self.view.members[0].address.ip().is_unspecified() {
                        self.view.members[0]
                            .address
                            .set_ip(stream.local_addr()?.ip());
                    }
                    self.guests.push(Guest {
                        channel: Channel::new(stream)?,
                        source,
                        id: None,
                        heard: now,
                        dirty: true,
                        delivery: Delivery::Pending,
                        sent: now,
                        shared: std::collections::BTreeSet::default(),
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
                if self.manifest.is_some() && !self.consumed {
                    return Err(error);
                }
                let guest = self.guests.remove(index);
                if !self.local
                    && guest.id == Some(self.view.owner)
                    && let Some(next) = self.guests.iter().find_map(|g| g.id)
                {
                    self.view.owner = next;
                    if self.consumed {
                        self.returning = true;
                    }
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
        let timeout = if guest.id.is_some() { 15 } else { 3 };
        if guest.channel.closed
            || now.saturating_duration_since(guest.heard) > Duration::from_secs(timeout)
        {
            return Err(Error::Setup("lobby peer disconnected"));
        }
        if matches!(guest.delivery, Delivery::Acknowledged | Delivery::Returning) {
            if guest.channel.flushed() {
                if self.returning && guest.delivery != Delivery::Returning {
                    guest.channel.queue(&Frame::Return(self.view.generation))?;
                    guest.delivery = Delivery::Returning;
                } else if now.saturating_duration_since(guest.sent) >= Duration::from_secs(2) {
                    guest.channel.queue(&Frame::Heartbeat)?;
                    guest.sent = now;
                }
            }
            return guest.channel.flush();
        }
        if guest.channel.flushed() && guest.id.is_some() {
            if let Some(manifest) = &self.manifest {
                if guest.delivery == Delivery::Pending {
                    guest.channel.queue(&Frame::Start {
                        view: self.view.clone(),
                        manifest: manifest.clone(),
                    })?;
                    guest.delivery = Delivery::Sent;
                }
            } else if let Some((key, source)) = self
                .assets
                .iter()
                .find(|(key, _)| !guest.shared.contains(*key))
            {
                guest.channel.queue(&Frame::Asset {
                    key: key.clone(),
                    source: source.clone(),
                })?;
                guest.shared.insert(key.clone());
            } else if guest.dirty {
                guest.channel.queue(&Frame::View(self.view.clone()))?;
                guest.dirty = false;
            }
        }
        guest.channel.flush()
    }
    fn frame(&mut self, index: usize, frame: Frame) -> Result<()> {
        match frame {
            Frame::Settings { revision, settings }
                if !self.local
                    && self.guests[index].id == Some(self.view.owner)
                    && revision > self.view.settings_revision =>
            {
                self.settings(settings)?;
                self.view.settings_revision = revision;
                self.changed(false);
            }
            Frame::RequestStart { manifest }
                if !self.local
                    && self.guests[index].id == Some(self.view.owner)
                    && self.view.can_start()
                    && self.manifest.is_none() =>
            {
                self.start_request = Some(manifest);
            }
            Frame::RequestReturn
                if !self.local && self.guests[index].id == Some(self.view.owner) =>
            {
                self.return_to_lobby()?;
            }
            Frame::Hello {
                mut endpoint,
                selection,
            } if self.guests[index].id.is_none() && self.manifest.is_none() => {
                selection.validate().map_err(|_| Error::InvalidManifest)?;
                if endpoint.address.ip().is_unspecified() {
                    endpoint.address.set_ip(self.guests[index].source.ip());
                }
                if !crate::config::reachable(endpoint.address)
                    || endpoint.address.is_ipv4() != self.bind.is_ipv4()
                    || self
                        .view
                        .members
                        .iter()
                        .any(|m| m.id == endpoint.nonce || m.address == endpoint.address)
                {
                    return Err(Error::Setup("invalid joining peer"));
                }
                self.guests[index].id = Some(endpoint.nonce);
                self.view.members.push(Member {
                    id: endpoint.nonce,
                    address: endpoint.address,
                    selection,
                    ready: false,
                });
                self.changed(true);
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
            Frame::Endpoint(endpoint) if self.manifest.is_none() || self.returning => {
                self.endpoint(index, endpoint)?;
            }
            Frame::Heartbeat => self.guests[index].dirty = true,
            // Input sent before the commit may arrive after the host froze the roster.
            Frame::Change { .. } | Frame::Asset { .. } if self.manifest.is_some() => {}
            _ => return Err(Error::Setup("unexpected lobby request")),
        }
        Ok(())
    }
    pub fn take_commit(&mut self) -> Option<(View, Vec<u8>)> {
        if self.consumed
            || !self
                .guests
                .iter()
                .all(|g| matches!(g.delivery, Delivery::Acknowledged | Delivery::Returning))
        {
            return None;
        }
        let manifest = self.manifest.as_ref()?.clone();
        self.consumed = true;
        Some((self.view.clone(), manifest))
    }
}
