use super::{Config, Instance, MAX_INSTANCES, Message, Transfer, link::Link};
use crate::{Error, Result, rooms::Room};
use futures::FutureExt;
use nfm_runtime::TcpListener;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};
pub enum Event {
    Transfer { from: u64, message: Transfer },
}
struct Remote {
    instance: Instance,
    revision: u64,
    rooms: Vec<Room>,
    heard: Instant,
}
struct Connection {
    link: Link,
    initialized: bool,
}
pub struct Node {
    listener: TcpListener,
    config: Config,
    local: Instance,
    key: [u8; 32],
    revision: u64,
    rooms: Vec<Room>,
    remotes: BTreeMap<u64, Remote>,
    links: Vec<Connection>,
    connecting: Vec<(SocketAddr, nfm_runtime::Task<Result<Link>>)>,
    known: BTreeSet<SocketAddr>,
    retry: Instant,
    events: VecDeque<Event>,
}
impl Node {
    /// # Errors
    /// Reports invalid configuration, missing secrets, or unavailable listeners.
    pub fn bind(config: Config) -> Result<Self> {
        let secret = std::env::var(&config.secret_env)
            .map_err(|_| Error::Setup("regional secret environment variable is missing"))?;
        Self::with_secret(config, &secret)
    }
    /// Construct with an explicit secret, useful for embedding and socket tests.
    /// # Errors
    /// Rejects invalid configuration, short secrets and unavailable listeners.
    pub fn with_secret(config: Config, secret: &str) -> Result<Self> {
        config.validate()?;
        if secret.len() < 32 {
            return Err(Error::Setup(
                "regional secret must contain at least 32 bytes",
            ));
        }
        let listener = TcpListener::bind(config.bind)?;
        let local = Instance {
            id: crate::identity::new_nonce()?,
            internal: config.advertise,
            public: config.public,
            draining: false,
        };
        let known = config.peers.iter().copied().collect();
        Ok(Self {
            listener,
            local,
            config,
            key: *blake3::hash(secret.as_bytes()).as_bytes(),
            revision: 0,
            rooms: vec![],
            remotes: BTreeMap::new(),
            links: vec![],
            connecting: vec![],
            known,
            retry: Instant::now(),
            events: VecDeque::new(),
        })
    }
    #[must_use]
    pub fn instance(&self) -> &Instance {
        &self.local
    }
    #[must_use]
    pub fn peers(&self) -> Vec<Instance> {
        self.remotes.values().map(|r| r.instance.clone()).collect()
    }
    #[must_use]
    pub fn connected(&self, id: u64) -> bool {
        self.links
            .iter()
            .any(|c| c.initialized && c.link.remote().is_some_and(|p| p.id == id))
    }
    #[must_use]
    pub fn directory(&self) -> Vec<Room> {
        let mut rooms = BTreeMap::<u64, Room>::new();
        for room in self
            .rooms
            .iter()
            .chain(self.remotes.values().flat_map(|r| &r.rooms))
        {
            if rooms
                .get(&room.id)
                .is_none_or(|old| room.generation > old.generation)
            {
                rooms.insert(room.id, room.clone());
            }
        }
        rooms.into_values().collect()
    }
    pub fn take_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }
    pub fn set_draining(&mut self, draining: bool) {
        if self.local.draining != draining {
            self.local.draining = draining;
            self.revision += 1;
            let snapshot = self.snapshot();
            self.broadcast(&snapshot);
        }
    }
    /// Publish only locally owned rooms; remote records cannot be republished as local authority.
    /// # Errors
    /// Rejects oversized or invalid local directories.
    pub fn publish(&mut self, rooms: Vec<Room>) -> Result<()> {
        if rooms.len() > crate::rooms::MAX_ROOMS
            || rooms.iter().any(|r| r.server != self.local.public)
        {
            return Err(Error::InvalidManifest);
        }
        if self.rooms == rooms {
            return Ok(());
        }
        let upsert = rooms
            .iter()
            .filter(|r| !self.rooms.contains(r))
            .cloned()
            .collect();
        let remove = self
            .rooms
            .iter()
            .filter(|r| !rooms.iter().any(|new| new.id == r.id))
            .map(|r| r.id)
            .collect();
        self.rooms = rooms;
        self.revision += 1;
        self.broadcast(&Message::Delta {
            revision: self.revision,
            instance: self.local.clone(),
            upsert,
            remove,
        });
        Ok(())
    }
    /// # Errors
    /// Reports an unavailable peer or bounded outgoing queue exhaustion.
    pub fn send(&mut self, to: u64, message: Transfer) -> Result<()> {
        let link = self
            .links
            .iter_mut()
            .find(|c| c.link.remote().is_some_and(|r| r.id == to))
            .ok_or(Error::Setup("regional destination is not connected"))?;
        link.link.queue(Message::Transfer(Box::new(message)))
    }
    fn snapshot(&self) -> Message {
        Message::Snapshot {
            revision: self.revision,
            instance: self.local.clone(),
            rooms: self.rooms.clone(),
        }
    }
    fn broadcast(&mut self, message: &Message) {
        for connection in &mut self.links {
            if connection.initialized && connection.link.queue(message.clone()).is_err() {
                connection.initialized = false;
            }
        }
    }
    /// # Errors
    /// Reports listener failures; individual peer failures are retried independently.
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        self.accept()?;
        self.connect(now)?;
        let mut links = std::mem::take(&mut self.links);
        for mut connection in links.drain(..) {
            let result = (|| -> Result<()> {
                let messages = connection.link.poll(&self.key, now)?;
                let Some(peer) = connection.link.remote().cloned() else {
                    return Ok(());
                };
                if !connection.initialized {
                    connection.link.queue(self.snapshot())?;
                    let mut peers = self.peers();
                    peers.push(self.local.clone());
                    connection.link.queue(Message::Peers(peers))?;
                    connection.initialized = true;
                }
                if self.remotes.len() >= MAX_INSTANCES - 1 && !self.remotes.contains_key(&peer.id) {
                    return Err(Error::Setup("regional instance limit reached"));
                }
                self.known.insert(peer.internal);
                if let Some(remote) = self.remotes.get_mut(&peer.id) {
                    remote.heard = now;
                }
                for message in messages {
                    self.receive(&peer, &mut connection.link, message, now)?;
                }
                Ok(())
            })();
            if result.is_ok() {
                self.links.push(connection);
            } else if let Err(error) = result {
                tracing::debug!(%error,"regional peer connection closed");
            }
        }
        // Equal node IDs identify duplicate bidirectional dial attempts, not two
        // authorities. Keep either healthy link; updates are revision-idempotent.
        self.remotes
            .retain(|_, r| now.saturating_duration_since(r.heard) < Duration::from_secs(15));
        Ok(())
    }
    fn accept(&mut self) -> Result<()> {
        for _ in 0..32 {
            match self.listener.accept() {
                Ok((stream, _)) if self.links.len() + self.connecting.len() < MAX_INSTANCES * 2 => {
                    self.links.push(Connection {
                        link: Link::accepted(stream, self.local.clone(), self.config.name.clone())?,
                        initialized: false,
                    });
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
    fn connect(&mut self, now: Instant) -> Result<()> {
        let pending = std::mem::take(&mut self.connecting);
        for (address, mut worker) in pending {
            let Some(result) = (&mut worker).now_or_never() else {
                self.connecting.push((address, worker));
                continue;
            };
            if let Ok(link) = result {
                self.links.push(Connection {
                    link,
                    initialized: false,
                });
            }
        }
        if now < self.retry {
            return Ok(());
        }
        self.retry = now + Duration::from_secs(1);
        for address in &self.known {
            if *address == self.local.internal
                || self.connecting.iter().any(|(a, _)| a == address)
                || self
                    .links
                    .iter()
                    .any(|c| c.link.remote().is_some_and(|p| p.internal == *address))
            {
                continue;
            }
            if self.links.len() + self.connecting.len() >= MAX_INSTANCES * 2 {
                break;
            }
            self.connecting.push((
                *address,
                Link::connect(*address, self.local.clone(), self.config.name.clone())?,
            ));
        }
        Ok(())
    }
    fn receive(
        &mut self,
        peer: &Instance,
        link: &mut Link,
        message: Message,
        now: Instant,
    ) -> Result<()> {
        match message {
            Message::Snapshot {
                revision,
                instance,
                rooms,
            } => {
                if instance.id != peer.id || rooms.iter().any(|r| r.server != instance.public) {
                    return Err(Error::InvalidManifest);
                }
                let discovered = !self.remotes.contains_key(&peer.id);
                if self
                    .remotes
                    .get(&peer.id)
                    .is_none_or(|r| revision >= r.revision)
                {
                    self.remotes.insert(
                        peer.id,
                        Remote {
                            instance,
                            revision,
                            rooms,
                            heard: now,
                        },
                    );
                }
                if discovered {
                    let mut peers = self.peers();
                    peers.push(self.local.clone());
                    link.queue(Message::Peers(peers.clone()))?;
                    self.broadcast(&Message::Peers(peers));
                }
            }
            Message::Delta {
                revision,
                instance,
                upsert,
                remove,
            } => {
                if instance.id != peer.id || upsert.iter().any(|r| r.server != instance.public) {
                    return Err(Error::InvalidManifest);
                }
                match self.remotes.get_mut(&peer.id) {
                    Some(remote) if revision == remote.revision + 1 => {
                        remote.rooms.retain(|r| {
                            !remove.contains(&r.id) && !upsert.iter().any(|u| u.id == r.id)
                        });
                        remote.rooms.extend(upsert);
                        if remote.rooms.len() > crate::rooms::MAX_ROOMS {
                            return Err(Error::InvalidManifest);
                        }
                        remote.revision = revision;
                        remote.instance = instance;
                        remote.heard = now;
                    }
                    Some(remote) if revision <= remote.revision => {}
                    _ => link.queue(Message::Resync)?,
                }
            }
            Message::Resync => link.queue(self.snapshot())?,
            Message::Peers(peers) => {
                for instance in peers {
                    if self.known.len() < MAX_INSTANCES
                        && crate::config::reachable(instance.internal)
                    {
                        self.known.insert(instance.internal);
                    }
                }
            }
            Message::Transfer(message) => {
                if self.events.len() >= 256 {
                    return Err(Error::InvalidManifest);
                }
                self.events.push_back(Event::Transfer {
                    from: peer.id,
                    message: *message,
                });
            }
            Message::Heartbeat => {}
        }
        Ok(())
    }
}

impl nfm_io::Ready for Node {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        let mut ready = self.listener.poll_ready(cx).is_ready();
        for connection in &mut self.links {
            ready |= connection.link.poll_ready(cx).is_ready();
        }
        self.connecting.retain_mut(|(_, task)| {
            use std::task::Poll;
            match task.poll_unpin(cx) {
                Poll::Pending => true,
                Poll::Ready(result) => {
                    if let Ok(link) = result {
                        self.links.push(Connection {
                            link,
                            initialized: false,
                        });
                    }
                    ready = true;
                    false
                }
            }
        });
        if ready {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    }
}
