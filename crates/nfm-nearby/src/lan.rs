//! DNS-SD discovers endpoints; the ordinary lobby handshake validates content and peers.
use mdns_sd::{
    DaemonEvent, Receiver, ResolvedService, ScopedIp, ServiceDaemon, ServiceEvent, ServiceInfo,
};
use std::{
    collections::BTreeMap,
    net::{IpAddr, SocketAddr, SocketAddrV6},
};

pub const SERVICE: &str = "_nfm._tcp.local.";
const MAX_ROOMS: usize = 64;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Discovery(#[from] mdns_sd::Error),
    #[error("invalid nearby game advertisement")]
    Invalid,
    #[error("LAN discovery service stopped")]
    Stopped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    /// Listener identity, independent of the player owning room controls.
    pub id: u64,
    pub protocol: u8,
    pub title: String,
    pub bind: SocketAddr,
    pub players: u8,
    pub capacity: u8,
    pub racing: bool,
}
impl Announcement {
    fn service(&self) -> Result<ServiceInfo, Error> {
        if self.id == 0
            || self.bind.port() == 0
            || self.bind.ip().is_multicast()
            || self.players > self.capacity
            || !(2..=8).contains(&self.capacity)
            || !valid_title(&self.title)
        {
            return Err(Error::Invalid);
        }
        let instance = format!("nfm-{:016x}", self.id);
        let properties = [
            ("version".to_owned(), self.protocol.to_string()),
            ("name".to_owned(), self.title.clone()),
            ("id".to_owned(), format!("{:016x}", self.id)),
            ("players".to_owned(), self.players.to_string()),
            ("capacity".to_owned(), self.capacity.to_string()),
            ("racing".to_owned(), u8::from(self.racing).to_string()),
        ];
        let ip = if self.bind.ip().is_unspecified() {
            String::new()
        } else {
            self.bind.ip().to_string()
        };
        let mut info = ServiceInfo::new(
            SERVICE,
            &instance,
            &format!("{instance}.local."),
            ip.as_str(),
            self.bind.port(),
            &properties[..],
        )?;
        info.set_interfaces(vec![if !self.bind.ip().is_unspecified() {
            mdns_sd::IfKind::Addr(self.bind.ip())
        } else if self.bind.is_ipv4() {
            mdns_sd::IfKind::IPv4
        } else {
            mdns_sd::IfKind::IPv6
        }]);
        Ok(if self.bind.ip().is_unspecified() {
            info.enable_addr_auto()
        } else {
            info
        })
    }
}
fn valid_title(title: &str) -> bool {
    !title.trim().is_empty()
        && title.len() <= 192
        && title.chars().count() <= 64
        && !title.chars().any(char::is_control)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub id: u64,
    pub title: String,
    pub addresses: Vec<SocketAddr>,
    pub players: u8,
    pub capacity: u8,
    pub racing: bool,
}
impl Game {
    fn resolved(info: &ResolvedService, protocol: u8) -> Option<Self> {
        if info.ty_domain != SERVICE
            || info.port == 0
            || info.get_property_val_str("version")?.parse::<u8>().ok()? != protocol
        {
            return None;
        }
        let id = u64::from_str_radix(info.get_property_val_str("id")?, 16).ok()?;
        let title = info.get_property_val_str("name")?.to_owned();
        let players = info.get_property_val_str("players")?.parse::<u8>().ok()?;
        let capacity = info.get_property_val_str("capacity")?.parse::<u8>().ok()?;
        let racing = match info.get_property_val_str("racing")? {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        if id == 0 || !valid_title(&title) || players > capacity || !(2..=8).contains(&capacity) {
            return None;
        }
        let mut addresses: Vec<_> = info
            .addresses
            .iter()
            .filter_map(|address| {
                let scope = match address {
                    ScopedIp::V6(v6) => v6.scope_id().index,
                    _ => 0,
                };
                scoped_address(address.to_ip_addr(), info.port, scope)
            })
            .collect();
        addresses.sort_unstable();
        addresses.dedup();
        addresses.truncate(16);
        (!addresses.is_empty()).then_some(Self {
            id,
            title,
            addresses,
            players,
            capacity,
            racing,
        })
    }
}

fn scoped_address(ip: IpAddr, port: u16, interface: u32) -> Option<SocketAddr> {
    if ip.is_unspecified() || ip.is_multicast() {
        return None;
    }
    match ip {
        IpAddr::V6(ip) if ip.is_unicast_link_local() => {
            (interface != 0).then_some(SocketAddr::V6(SocketAddrV6::new(ip, port, 0, interface)))
        }
        _ => Some(SocketAddr::new(ip, port)),
    }
}

/// One owned daemon serves browsing and advertising; neither runs on the render loop.
pub struct Discovery {
    daemon: ServiceDaemon,
    events: Option<Receiver<ServiceEvent>>,
    monitor: Receiver<DaemonEvent>,
    protocol: u8,
    games: BTreeMap<String, Game>,
    announced: Option<Announcement>,
}
impl Discovery {
    /// # Errors
    /// Reports multicast/interface setup failures, including native permission denial.
    pub fn new(protocol: u8) -> Result<Self, Error> {
        let daemon = ServiceDaemon::new()?;
        let monitor = daemon.monitor()?;
        Ok(Self {
            daemon,
            monitor,
            events: None,
            protocol,
            games: BTreeMap::new(),
            announced: None,
        })
    }
    /// # Errors
    /// Reports failure to start/stop the DNS-SD browser.
    pub fn browse(&mut self, enabled: bool) -> Result<(), Error> {
        if enabled && self.events.is_none() {
            self.events = Some(self.daemon.browse(SERVICE)?);
        }
        if !enabled && self.events.take().is_some() {
            self.daemon.stop_browse(SERVICE)?;
            self.games.clear();
        }
        Ok(())
    }
    /// None withdraws the listing. Callers must not announce private rooms.
    /// # Errors
    /// Rejects malformed records or daemon failures. No room key or credential is published.
    pub fn announce(&mut self, announcement: Option<Announcement>) -> Result<(), Error> {
        if self.announced == announcement {
            return Ok(());
        }
        let next = announcement
            .as_ref()
            .map(Announcement::service)
            .transpose()?;
        if let Some(info) = next {
            self.daemon.register(info)?;
        }
        if let Some(previous) = &self.announced
            && announcement
                .as_ref()
                .is_none_or(|next| previous.id != next.id)
        {
            self.daemon
                .unregister(&format!("nfm-{:016x}.{SERVICE}", previous.id))?;
        }
        self.announced = announcement;
        Ok(())
    }
    /// Drain only a bounded batch of library events. mDNS owns TTL and interface expiry.
    /// # Errors
    /// Surfaces asynchronous socket and permission errors from the daemon.
    pub fn poll(&mut self) -> Result<(), Error> {
        for _ in 0..256 {
            match self.monitor.try_recv() {
                Ok(DaemonEvent::Error(error)) => return Err(error.into()),
                Ok(_) => {}
                Err(mdns_sd::TryRecvError::Empty) => break,
                Err(mdns_sd::TryRecvError::Disconnected) => return Err(Error::Stopped),
            }
        }
        for _ in 0..256 {
            let Some(event) = self
                .events
                .as_ref()
                .and_then(|events| events.try_recv().ok())
            else {
                break;
            };
            self.apply(event);
        }
        Ok(())
    }
    fn apply(&mut self, event: ServiceEvent) {
        match event {
            ServiceEvent::ServiceResolved(info) => {
                let name = info.fullname.clone();
                if let Some(game) = Game::resolved(&info, self.protocol) {
                    if self.games.contains_key(&name) || self.games.len() < MAX_ROOMS {
                        self.games.insert(name, game);
                    }
                } else {
                    self.games.remove(&name);
                }
            }
            ServiceEvent::ServiceRemoved(_, name) => {
                self.games.remove(&name);
            }
            _ => {}
        }
    }
    pub fn games(&self) -> impl Iterator<Item = &Game> {
        self.games.values().filter(|game| {
            self.announced
                .as_ref()
                .is_none_or(|ours| game.id != ours.id)
        })
    }
}
impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

#[cfg(test)]
mod tests;
