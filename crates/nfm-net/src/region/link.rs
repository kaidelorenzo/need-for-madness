//! Challenge-bound keyed BLAKE3 authentication and integrity. Regional links must
//! run on a private network or encrypted tunnel; this transport is not encryption.
use super::{Instance, MAX_TRANSFER, Message};
use crate::{Error, Result, control::Channel};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
type Wire = Channel<Frame, b'N', { MAX_TRANSFER + 1024 * 1024 }>;
#[derive(Clone, Serialize, Deserialize)]
struct Hello {
    region: String,
    instance: Instance,
    nonce: u64,
}
#[derive(Serialize, Deserialize)]
enum Frame {
    Hello(Hello),
    Proof([u8; 32]),
    Data {
        sequence: u64,
        #[serde(
            deserialize_with = "super::bytes",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        bytes: Vec<u8>,
        mac: [u8; 32],
    },
}
pub(super) struct Link {
    wire: Wire,
    local: Hello,
    remote: Option<Hello>,
    authenticated: bool,
    sequence: u64,
    received: u64,
    queue: VecDeque<Message>,
    heard: Instant,
    sent: Instant,
}
impl Link {
    pub fn connect(
        address: std::net::SocketAddr,
        instance: Instance,
        region: String,
    ) -> Result<nfm_runtime::Task<Result<Self>>> {
        let worker = Wire::connect(address)?;
        Ok(nfm_runtime::spawn(async move {
            Self::new(worker.await?, instance, region)
        })?)
    }
    pub fn accepted(
        stream: nfm_runtime::TcpStream,
        instance: Instance,
        region: String,
    ) -> Result<Self> {
        Self::new(Wire::new(stream), instance, region)
    }
    fn new(mut wire: Wire, instance: Instance, region: String) -> Result<Self> {
        let local = Hello {
            instance,
            region,
            nonce: crate::identity::new_nonce()?,
        };
        wire.queue(&Frame::Hello(local.clone()))?;
        Ok(Self {
            wire,
            local,
            remote: None,
            authenticated: false,
            sequence: 0,
            received: 0,
            queue: VecDeque::new(),
            heard: Instant::now(),
            sent: Instant::now(),
        })
    }
    pub fn remote(&self) -> Option<&Instance> {
        self.authenticated
            .then(|| &self.remote.as_ref().unwrap().instance)
    }
    pub fn queue(&mut self, message: Message) -> Result<()> {
        if matches!(&message, Message::Transfer(t) if matches!(t.as_ref(),super::Transfer::Offer{..}))
            && (!self.wire.flushed() || !self.queue.is_empty())
        {
            return Err(Error::Setup("regional transfer link is busy"));
        }
        if self.queue.len() >= 128 {
            return Err(Error::Setup("regional outgoing queue full"));
        }
        self.queue.push_back(message);
        Ok(())
    }
    pub fn poll(&mut self, key: &[u8; 32], now: Instant) -> Result<Vec<Message>> {
        let before = self.wire.received_bytes();
        let mut messages = Vec::new();
        for frame in self.wire.receive()? {
            match frame {
                Frame::Hello(hello) if self.remote.is_none() => {
                    if hello.region != self.local.region
                        || hello.instance.id == self.local.instance.id
                        || !crate::config::reachable(hello.instance.internal)
                        || !crate::config::reachable(hello.instance.public)
                    {
                        return Err(Error::Setup("invalid regional peer"));
                    }
                    self.wire
                        .queue(&Frame::Proof(proof(key, &self.local, &hello)?))?;
                    self.remote = Some(hello);
                }
                Frame::Proof(mac) if !self.authenticated => {
                    let remote = self.remote.as_ref().ok_or(Error::MatchChanged)?;
                    if blake3::Hash::from(mac)
                        != blake3::Hash::from(proof(key, remote, &self.local)?)
                    {
                        return Err(Error::Setup("regional authentication failed"));
                    }
                    self.authenticated = true;
                }
                Frame::Data {
                    sequence,
                    bytes,
                    mac,
                } if self.authenticated => {
                    let remote = self.remote.as_ref().unwrap();
                    if sequence != self.received + 1
                        || blake3::Hash::from(mac)
                            != blake3::Hash::from(data_mac(
                                key,
                                remote,
                                &self.local,
                                sequence,
                                &bytes,
                            )?)
                    {
                        return Err(Error::Setup(
                            "invalid regional message authentication or sequence",
                        ));
                    }
                    self.received = sequence;
                    messages
                        .push(postcard::from_bytes(&bytes).map_err(|_| Error::InvalidManifest)?);
                }
                _ => return Err(Error::InvalidManifest),
            }
        }
        if before != self.wire.received_bytes() {
            self.heard = now;
        }
        if self.wire.closed || now.saturating_duration_since(self.heard) > Duration::from_secs(15) {
            return Err(Error::Setup("regional peer disconnected"));
        }
        if self.authenticated && self.wire.flushed() {
            let message = self.queue.pop_front().or_else(|| {
                (now.saturating_duration_since(self.sent) > Duration::from_secs(2))
                    .then_some(Message::Heartbeat)
            });
            if let Some(message) = message {
                let bytes = postcard::to_allocvec(&message).map_err(|_| Error::InvalidManifest)?;
                self.sequence += 1;
                let mac = data_mac(
                    key,
                    &self.local,
                    self.remote.as_ref().unwrap(),
                    self.sequence,
                    &bytes,
                )?;
                self.wire.queue(&Frame::Data {
                    sequence: self.sequence,
                    bytes,
                    mac,
                })?;
                self.sent = now;
            }
        }
        self.wire.flush()?;
        Ok(messages)
    }
}
fn proof(key: &[u8; 32], sender: &Hello, receiver: &Hello) -> Result<[u8; 32]> {
    let bytes = postcard::to_allocvec(&("nfm-region-auth", sender, receiver))
        .map_err(|_| Error::InvalidManifest)?;
    Ok(*blake3::keyed_hash(key, &bytes).as_bytes())
}
fn data_mac(
    key: &[u8; 32],
    sender: &Hello,
    receiver: &Hello,
    seq: u64,
    bytes: &[u8],
) -> Result<[u8; 32]> {
    let mut hash = blake3::Hasher::new_keyed(key);
    hash.update(&proof(key, sender, receiver)?);
    hash.update(&seq.to_le_bytes());
    hash.update(bytes);
    Ok(*hash.finalize().as_bytes())
}

impl nfm_io::Ready for Link {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        if self.authenticated && !self.queue.is_empty() && self.wire.flushed() {
            return std::task::Poll::Ready(());
        }
        self.wire.poll_ready(cx)
    }
}
