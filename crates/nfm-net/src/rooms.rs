//! Server room discovery. Room control reuses `lobby`; racing uses the existing authority.
use crate::{Error, Result, control::Channel};
use futures::FutureExt;
use nfm_runtime::TcpListener;
use serde::{Deserialize, Serialize};
use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};
type Wire = Channel<Frame, b'R'>;
pub const MAX_ROOMS: usize = 64;
pub const MAX_REGIONAL_ROOMS: usize = MAX_ROOMS * 32;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub id: u64,
    pub generation: u64,
    pub server: SocketAddr,
    pub key: String,
    pub listed: bool,
    #[serde(with = "crate::protocol::socket_address")]
    pub address: SocketAddr,
    pub players: u16,
    pub capacity: u16,
    pub stage: u8,
    pub racing: bool,
}
#[derive(Serialize, Deserialize)]
enum Frame {
    Rooms(#[serde(deserialize_with = "rooms")] Vec<Room>),
    Create { owner: u64, listed: bool },
    Find { key: String, spectating: bool },
    Invitation { room: Room, spectating: bool },
    Redirect(Option<SocketAddr>),
    Heartbeat,
    Error(String),
}
fn rooms<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Room>, D::Error> {
    crate::protocol::Bounded::<_, MAX_REGIONAL_ROOMS>::deserialize(d).map(|v| v.0)
}
struct Browser {
    id: u64,
    wire: Wire,
    heard: Instant,
    sent: Instant,
    dirty: bool,
    redirected: bool,
}
pub struct Directory {
    listener: TcpListener,
    browsers: Vec<Browser>,
    rooms: Vec<Room>,
    next: u64,
    redirect: Option<SocketAddr>,
}
pub struct Create {
    pub browser: u64,
    pub owner: u64,
    pub listed: bool,
}
impl Directory {
    /// # Errors
    /// Reports unavailable listening endpoints.
    pub fn bind(address: SocketAddr) -> Result<Self> {
        let listener = TcpListener::bind(address)?;
        Ok(Self {
            listener,
            browsers: Vec::new(),
            rooms: Vec::new(),
            next: 1,
            redirect: None,
        })
    }
    pub fn redirect_to(&mut self, address: SocketAddr) {
        self.set_redirect(Some(address));
    }
    pub fn set_redirect(&mut self, address: Option<SocketAddr>) {
        if self.redirect != address {
            self.redirect = address;
            for browser in &mut self.browsers {
                browser.redirected = false;
            }
        }
    }
    #[must_use]
    pub fn connections(&self) -> usize {
        self.browsers.len()
    }
    /// # Errors
    /// Reports socket inspection failures.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.listener.local_addr()?)
    }
    /// # Errors
    /// Reports listener failures; disconnected browsers are removed independently.
    pub fn poll(&mut self, rooms: Vec<Room>) -> Result<Vec<Create>> {
        if rooms.len() > MAX_REGIONAL_ROOMS {
            return Err(Error::InvalidManifest);
        }
        if self.rooms != rooms {
            self.rooms = rooms;
            for browser in &mut self.browsers {
                browser.dirty = true;
            }
        }
        let now = Instant::now();
        for _ in 0..32 {
            match self.listener.accept() {
                Ok((stream, _)) if self.browsers.len() < 256 => {
                    self.browsers.push(Browser {
                        id: self.next,
                        wire: Wire::new(stream),
                        heard: now,
                        sent: now,
                        dirty: true,
                        redirected: false,
                    });
                    self.next += 1;
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            }
        }
        let mut requests = Vec::new();
        self.browsers.retain_mut(|browser| {
            let result = (|| -> Result<()> {
                let bytes = browser.wire.received_bytes();
                for frame in browser.wire.receive()? {
                    match frame {
                        Frame::Create {
                            owner: _,
                            listed: _,
                        } if self.redirect.is_some() => {
                            browser.wire.queue(&Frame::Redirect(self.redirect))?;
                        }
                        Frame::Create { owner, listed } => requests.push(Create {
                            browser: browser.id,
                            owner,
                            listed,
                        }),
                        Frame::Find { key, spectating } => {
                            let key = key.trim().replace('-', "").to_ascii_lowercase();
                            if let Some(room) = self.rooms.iter().find(|r| r.key == key) {
                                browser.wire.queue(&Frame::Invitation {
                                    room: room.clone(),
                                    spectating,
                                })?;
                            } else {
                                browser
                                    .wire
                                    .queue(&Frame::Error("No room matches that key".into()))?;
                            }
                        }
                        Frame::Heartbeat => {}
                        _ => return Err(Error::InvalidManifest),
                    }
                }
                if browser.wire.received_bytes() != bytes {
                    browser.heard = now;
                }
                if browser.wire.closed
                    || now.duration_since(browser.heard) > Duration::from_secs(15)
                {
                    return Err(Error::Setup("room browser disconnected"));
                }
                if browser.wire.flushed() && !browser.redirected {
                    browser.wire.queue(&Frame::Redirect(self.redirect))?;
                    browser.redirected = true;
                }
                if browser.wire.flushed()
                    && (browser.dirty || now.duration_since(browser.sent) > Duration::from_secs(2))
                {
                    browser.wire.queue(&Frame::Rooms(
                        self.rooms.iter().filter(|r| r.listed).cloned().collect(),
                    ))?;
                    browser.sent = now;
                    browser.dirty = false;
                }
                browser.wire.flush()
            })();
            result.is_ok()
        });
        Ok(requests)
    }
    /// # Errors
    /// Reports a disconnected requester or an outgoing frame budget violation.
    pub fn created(&mut self, browser: u64, room: Room) -> Result<()> {
        self.respond(
            browser,
            &Frame::Invitation {
                room,
                spectating: false,
            },
        )
    }
    /// # Errors
    /// Reports a disconnected requester or an outgoing frame budget violation.
    pub fn reject(&mut self, browser: u64, reason: String) -> Result<()> {
        self.respond(browser, &Frame::Error(reason))
    }
    fn respond(&mut self, id: u64, frame: &Frame) -> Result<()> {
        let browser = self
            .browsers
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or(Error::MatchChanged)?;
        browser.wire.queue(frame)?;
        browser.wire.flush()
    }
}
enum RouteUpdate {
    Unchanged,
    Changed(Option<SocketAddr>),
}
pub struct Client {
    advertised: Option<SocketAddr>,
    redirect: Option<Box<Client>>,
    retry_create: Option<bool>,
    retry_find: Option<(String, bool)>,
    pub address: SocketAddr,
    pub nonce: u64,
    pub rooms: Vec<Room>,
    pub error: Option<String>,
    connecting: Option<nfm_runtime::Task<Result<Wire>>>,
    wire: Option<Wire>,
    invitation: Option<(Room, bool)>,
    pending: bool,
    heard: Instant,
    sent: Instant,
    received: bool,
}
impl Client {
    /// # Errors
    /// Reports invalid addresses or connection-worker creation failures.
    pub fn connect(address: SocketAddr) -> Result<Self> {
        if !crate::config::reachable(address) {
            return Err(Error::Setup("invalid server address"));
        }
        Self::new(address, Some(Wire::connect(address)?), None)
    }
    /// # Errors
    /// Reports endpoint inspection or identity allocation failure.
    pub fn from_stream(stream: nfm_runtime::TcpStream) -> Result<Self> {
        Self::new(stream.peer_addr()?, None, Some(Wire::new(stream)))
    }
    fn new(
        address: SocketAddr,
        connecting: Option<nfm_runtime::Task<Result<Wire>>>,
        wire: Option<Wire>,
    ) -> Result<Self> {
        Ok(Self {
            advertised: None,
            redirect: None,
            retry_create: None,
            retry_find: None,
            address,
            nonce: crate::identity::new_nonce()?,
            rooms: Vec::new(),
            error: None,
            connecting,
            wire,
            invitation: None,
            pending: false,
            heard: Instant::now(),
            sent: Instant::now(),
            received: false,
        })
    }
    #[must_use]
    pub fn connected(&self) -> bool {
        self.received && self.wire.is_some()
    }
    /// # Errors
    /// Reports disconnection, timeout, or invalid responses.
    pub fn poll(&mut self) -> Result<()> {
        // Continue polling the anchor: its successor can change while a dial is
        // pending. There is only one candidate, so cycles cannot grow a tree.
        match self.poll_local() {
            Ok(RouteUpdate::Changed(Some(address))) => self.redirect_to(address)?,
            Ok(RouteUpdate::Changed(None)) => self.redirect = None,
            Ok(RouteUpdate::Unchanged) => {}
            Err(Error::Io(_) | Error::Setup(_)) if self.redirect.is_some() => {}
            Err(error) => return Err(error),
        }
        let Some(next) = &mut self.redirect else {
            return Ok(());
        };
        if let Err(error) = next.poll_local() {
            match error {
                Error::Io(_) | Error::Setup(_) => {
                    let address = next.address;
                    self.redirect = None;
                    self.redirect_to(address)?;
                    return Ok(());
                }
                other => return Err(other),
            }
        }
        if let Some(address) = next.advertised {
            self.redirect_to(address)?;
        } else if next.connected() {
            let mut replacement = *self.redirect.take().ok_or(Error::MatchChanged)?;
            replacement.invitation = self.invitation.take().or(replacement.invitation);
            replacement.retry_create = self.retry_create.take();
            replacement.retry_find = self.retry_find.take();
            *self = replacement;
            if let Some(listed) = self.retry_create.take() {
                self.create(listed)?;
            }
            if let Some((key, spectating)) = self.retry_find.take() {
                self.find(&key, spectating)?;
            }
        }
        Ok(())
    }
    fn poll_local(&mut self) -> Result<RouteUpdate> {
        let now = Instant::now();
        if let Some(result) = self.connecting.as_mut().and_then(FutureExt::now_or_never) {
            self.connecting = None;
            self.wire = Some(result?);
            self.heard = now;
        }
        let Some(wire) = &mut self.wire else {
            return Ok(RouteUpdate::Unchanged);
        };
        let bytes = wire.received_bytes();
        let mut redirect = None;
        for frame in wire.receive()? {
            match frame {
                Frame::Redirect(address) => redirect = Some(address),
                Frame::Rooms(mut rooms) => {
                    for room in &mut rooms {
                        if room.address.ip().is_unspecified() {
                            room.address.set_ip(self.address.ip());
                        }
                        if room.server.ip().is_unspecified() {
                            room.server.set_ip(self.address.ip());
                        }
                    }
                    self.rooms = rooms;
                    self.received = true;
                }
                Frame::Invitation {
                    mut room,
                    spectating,
                } => {
                    if room.address.ip().is_unspecified() {
                        room.address.set_ip(self.address.ip());
                    }
                    if room.server.ip().is_unspecified() {
                        room.server.set_ip(self.address.ip());
                    }
                    self.invitation = Some((room, spectating));
                    self.retry_create = None;
                    self.retry_find = None;
                    self.pending = false;
                }
                Frame::Error(error) => {
                    self.error = Some(error);
                    self.retry_create = None;
                    self.retry_find = None;
                    self.pending = false;
                }
                Frame::Heartbeat => {}
                Frame::Create { .. } | Frame::Find { .. } => return Err(Error::InvalidManifest),
            }
        }
        if wire.received_bytes() != bytes {
            self.heard = now;
        }
        if wire.closed || now.duration_since(self.heard) > Duration::from_secs(15) {
            return Err(Error::Setup("server disconnected or timed out"));
        }
        if wire.flushed() && now.duration_since(self.sent) > Duration::from_secs(2) {
            wire.queue(&Frame::Heartbeat)?;
            self.sent = now;
        }
        wire.flush()?;
        if let Some(address) = redirect {
            self.advertised = address;
        }
        Ok(redirect.map_or(RouteUpdate::Unchanged, RouteUpdate::Changed))
    }
    /// # Errors
    /// Rejects creation before discovery completes or after disconnection.
    pub fn create(&mut self, listed: bool) -> Result<()> {
        if self.pending || self.invitation.is_some() {
            return Err(Error::Setup("room request already in progress"));
        }
        if !self.connected() {
            return Err(Error::Setup("still connecting to server"));
        }
        let wire = self.wire.as_mut().ok_or(Error::MatchChanged)?;
        wire.queue(&Frame::Create {
            owner: self.nonce,
            listed,
        })?;
        self.pending = true;
        self.retry_create = Some(listed);
        wire.flush()
    }
    #[must_use]
    pub fn pending(&self) -> bool {
        self.pending || self.invitation.is_some()
    }
    /// # Errors
    /// Reports a disconnected browser or an invalid key.
    pub fn find(&mut self, key: &str, spectating: bool) -> Result<()> {
        if self.pending() || !self.connected() {
            return Err(Error::Setup("wait for the current server request"));
        }
        let key = key.trim().replace('-', "").to_ascii_lowercase();
        if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Setup("enter a 32-character room key"));
        }
        self.wire
            .as_mut()
            .ok_or(Error::Setup("not connected to server"))?
            .queue(&Frame::Find {
                key: key.clone(),
                spectating,
            })?;
        self.pending = true;
        self.retry_find = Some((key, spectating));
        self.wire.as_mut().ok_or(Error::MatchChanged)?.flush()
    }
    /// Keep the old browser until the replacement has supplied a directory.
    /// # Errors
    /// Reports invalid replacement addresses or worker creation failures.
    pub fn redirect_to(&mut self, address: SocketAddr) -> Result<()> {
        if address == self.address || self.redirect.as_ref().is_some_and(|c| c.address == address) {
            return Ok(());
        }
        let mut next = Self::connect(address)?;
        next.nonce = self.nonce;
        self.redirect = Some(Box::new(next));
        Ok(())
    }
    pub fn take_invitation(&mut self) -> Option<(Room, bool)> {
        self.invitation.take()
    }
}

impl nfm_io::Ready for Directory {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        let mut ready = self.listener.poll_ready(cx).is_ready();
        for browser in &mut self.browsers {
            ready |= browser.wire.poll_ready(cx).is_ready();
        }
        if ready {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn poll(directories: &mut [Directory], client: &mut Client) -> Vec<Create> {
        let mut requests = Vec::new();
        for directory in directories {
            requests.extend(directory.poll(vec![]).unwrap());
        }
        client.poll().unwrap();
        std::thread::sleep(Duration::from_millis(1));
        requests
    }
    #[test]
    fn browser_cycles_stay_bounded_and_new_routes_preserve_pending_creation() {
        let bind = || Directory::bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let mut directories = [bind(), bind(), bind()];
        let addresses = directories.each_ref().map(|d| d.local_addr().unwrap());
        let mut client = Client::connect(addresses[0]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !client.connected() {
            assert!(poll(&mut directories, &mut client).is_empty());
            assert!(Instant::now() < deadline);
        }
        directories[0].redirect_to(addresses[1]);
        directories[1].redirect_to(addresses[0]);
        for _ in 0..100 {
            assert!(poll(&mut directories, &mut client).is_empty());
        }
        assert_eq!(client.address, addresses[0]);
        assert!(
            client
                .redirect
                .as_ref()
                .is_some_and(|c| c.redirect.is_none())
        );
        // Withdrawing the route cancels the dial, keeping the original browser.
        directories[0].set_redirect(None);
        while client.redirect.is_some() {
            assert!(poll(&mut directories, &mut client).is_empty());
            assert!(Instant::now() < deadline);
        }
        client.create(false).unwrap();
        directories[0].redirect_to(addresses[1]);
        for _ in 0..100 {
            assert!(poll(&mut directories, &mut client).is_empty());
        }
        // A learns a new route while the candidate still advertises a cycle.
        directories[0].redirect_to(addresses[2]);
        let request = loop {
            let mut requests = poll(&mut directories, &mut client);
            assert!(requests.len() <= 1);
            if let Some(request) = requests.pop() {
                break request;
            }
            assert!(Instant::now() < deadline);
        };
        assert_eq!(client.address, addresses[2]);
        assert_eq!(request.owner, client.nonce);
        assert!(!request.listed);
        let room = Room {
            id: 123,
            generation: 1,
            server: addresses[2],
            address: addresses[2],
            key: "0123456789abcdef0123456789abcdef".into(),
            listed: false,
            players: 0,
            capacity: 7,
            stage: 1,
            racing: false,
        };
        directories[2]
            .created(request.browser, room.clone())
            .unwrap();
        loop {
            assert!(poll(&mut directories, &mut client).is_empty());
            if let Some((invitation, false)) = client.take_invitation() {
                assert_eq!(invitation, room);
                break;
            }
            assert!(Instant::now() < deadline);
        }
    }
}
