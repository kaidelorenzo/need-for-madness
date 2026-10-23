//! Server room discovery. Room control reuses `lobby`; racing uses the existing authority.
use crate::{Error, Result, control::Channel};
use serde::{Deserialize, Serialize};
use std::{
    io,
    net::{SocketAddr, TcpListener},
    thread::JoinHandle,
    time::{Duration, Instant},
};
type Wire = Channel<Frame, b'R'>;
pub const MAX_ROOMS: usize = 64;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub id: u64,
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
    Create(u64),
    Created(u64),
    Heartbeat,
    Error(String),
}
fn rooms<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Room>, D::Error> {
    crate::protocol::Bounded::<_, MAX_ROOMS>::deserialize(d).map(|v| v.0)
}
struct Browser {
    id: u64,
    wire: Wire,
    heard: Instant,
    sent: Instant,
    dirty: bool,
}
pub struct Directory {
    listener: TcpListener,
    browsers: Vec<Browser>,
    rooms: Vec<Room>,
    next: u64,
}
pub struct Create {
    pub browser: u64,
    pub owner: u64,
}
impl Directory {
    /// # Errors
    /// Reports unavailable listening endpoints.
    pub fn bind(address: SocketAddr) -> Result<Self> {
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        Ok(Self {
            listener,
            browsers: Vec::new(),
            rooms: Vec::new(),
            next: 1,
        })
    }
    /// # Errors
    /// Reports socket inspection failures.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.listener.local_addr()?)
    }
    /// # Errors
    /// Reports listener failures; disconnected browsers are removed independently.
    pub fn poll(&mut self, rooms: Vec<Room>) -> Result<Vec<Create>> {
        if rooms.len() > MAX_ROOMS {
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
                        wire: Wire::new(stream)?,
                        heard: now,
                        sent: now,
                        dirty: true,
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
                        Frame::Create(owner) => requests.push(Create {
                            browser: browser.id,
                            owner,
                        }),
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
                if browser.wire.flushed()
                    && (browser.dirty || now.duration_since(browser.sent) > Duration::from_secs(2))
                {
                    browser.wire.queue(&Frame::Rooms(self.rooms.clone()))?;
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
    pub fn created(&mut self, browser: u64, room: u64) -> Result<()> {
        self.respond(browser, &Frame::Created(room))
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
pub struct Client {
    pub address: SocketAddr,
    pub nonce: u64,
    pub rooms: Vec<Room>,
    pub error: Option<String>,
    connecting: Option<JoinHandle<Result<Wire>>>,
    wire: Option<Wire>,
    created: Option<u64>,
    creating: bool,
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
        Ok(Self {
            address,
            nonce: crate::identity::new_nonce()?,
            rooms: Vec::new(),
            error: None,
            connecting: Some(Wire::connect(address)?),
            wire: None,
            created: None,
            creating: false,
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
        let now = Instant::now();
        if self
            .connecting
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            self.wire = Some(
                self.connecting
                    .take()
                    .ok_or(Error::MatchChanged)?
                    .join()
                    .map_err(|_| Error::Setup("server connection worker failed"))??,
            );
            self.heard = now;
        }
        let Some(wire) = &mut self.wire else {
            return Ok(());
        };
        let bytes = wire.received_bytes();
        for frame in wire.receive()? {
            match frame {
                Frame::Rooms(mut rooms) => {
                    for room in &mut rooms {
                        if room.address.ip().is_unspecified() {
                            room.address.set_ip(self.address.ip());
                        }
                    }
                    self.rooms = rooms;
                    self.received = true;
                }
                Frame::Created(room) => {
                    self.created = Some(room);
                    self.creating = false;
                }
                Frame::Error(error) => {
                    self.error = Some(error);
                    self.creating = false;
                }
                Frame::Heartbeat => {}
                Frame::Create(_) => return Err(Error::InvalidManifest),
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
        wire.flush()
    }
    /// # Errors
    /// Rejects creation before discovery completes or after disconnection.
    pub fn create(&mut self) -> Result<()> {
        if self.creating || self.created.is_some() {
            return Err(Error::Setup("room creation already in progress"));
        }
        if !self.connected() {
            return Err(Error::Setup("still connecting to server"));
        }
        let wire = self.wire.as_mut().ok_or(Error::MatchChanged)?;
        wire.queue(&Frame::Create(self.nonce))?;
        self.creating = true;
        wire.flush()
    }
    #[must_use]
    pub fn creating(&self) -> bool {
        self.creating || self.created.is_some()
    }
    pub fn take_created(&mut self) -> Option<Room> {
        let id = self.created?;
        let room = self.rooms.iter().find(|r| r.id == id)?.clone();
        self.created = None;
        Some(room)
    }
}
