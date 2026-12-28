//! A duplex byte stream built from acknowledged GATT writes in each direction.
//! Each process allocates monotonic connection epochs. Both epochs accompany a
//! chunk, so an old write cannot enter either end of a replacement stream.
use super::{DATA, OPEN, STATUS};
use futures::{
    FutureExt, StreamExt,
    channel::oneshot,
    future::LocalBoxFuture,
    io::{AsyncRead, AsyncWrite},
};
use std::{
    collections::BTreeMap,
    io,
    pin::Pin,
    task::{Context, Poll},
};
use uuid::Uuid;

const MAX_ATT_VALUE: usize = 512;
pub(super) const HEADER: usize = 8;
type Write = Box<dyn Fn(Vec<u8>) -> LocalBoxFuture<'static, io::Result<()>>>;
pub(super) struct Pipe {
    read: Pin<Box<async_channel::Receiver<Vec<u8>>>>,
    buffered: io::Cursor<Vec<u8>>,
    write: Write,
    sending: Option<LocalBoxFuture<'static, io::Result<usize>>>,
    epochs: [u8; HEADER],
    limit: usize,
}
impl AsyncRead for Pipe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let count = io::Read::read(&mut self.buffered, bytes)?;
        if count != 0 {
            return Poll::Ready(Ok(count));
        }
        match futures::ready!(self.read.poll_next_unpin(cx)) {
            Some(value) => {
                self.buffered = io::Cursor::new(value);
                Poll::Ready(io::Read::read(&mut self.buffered, bytes))
            }
            None => Poll::Ready(Ok(0)),
        }
    }
}
impl AsyncWrite for Pipe {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.sending.is_none() {
            let count = bytes.len().min(self.limit - HEADER);
            let mut value = self.epochs.to_vec();
            value.extend_from_slice(&bytes[..count]);
            let write = (self.write)(value);
            self.sending = Some(
                async move {
                    write.await?;
                    Ok(count)
                }
                .boxed_local(),
            );
        }
        let result = futures::ready!(self.sending.as_mut().unwrap().as_mut().poll(cx));
        self.sending = None;
        Poll::Ready(result)
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
pub(super) struct Peer {
    pub own: u32,
    pub remote: Option<u32>,
    pub(super) client: Option<String>,
    // A replacement OPEN keeps our wire epoch, but must cancel the old
    // connection attempt, including a late failure from that attempt.
    pub pending: Option<oneshot::Sender<()>>,
    waiting_for_open: Option<oneshot::Sender<u32>>,
    input: async_channel::Sender<Vec<u8>>,
    output: Option<async_channel::Receiver<Vec<u8>>>,
}
impl Peer {
    pub fn opening(&self, protocol: u8, own_id: u64) -> Vec<u8> {
        let mut bytes = vec![protocol];
        bytes.extend_from_slice(&own_id.to_le_bytes()[..6]);
        bytes.extend(self.own.to_le_bytes());
        bytes
    }

    // The other side's encrypted OPEN may arrive before our write finishes.
    // Dropping this peer also cancels any wait for its epoch.
    pub fn remote_epoch(&mut self) -> oneshot::Receiver<u32> {
        let (send, receive) = oneshot::channel();
        if let Some(epoch) = self.remote {
            let _ = send.send(epoch);
        } else {
            self.waiting_for_open = Some(send);
        }
        receive
    }

    pub fn output_available(&self) -> bool {
        self.output.is_some()
    }
    fn new(own: u32) -> Self {
        let (input, output) = async_channel::bounded(128);
        Self {
            own,
            remote: None,
            client: None,
            pending: None,
            waiting_for_open: None,
            input,
            output: Some(output),
        }
    }
}
pub(super) struct Sessions {
    pub presence: Option<[u8; 9]>,
    own_id: u64,
    protocol: u8,
    next: u32,
    pub peers: BTreeMap<u64, Peer>,
    // Discovery is bounded to 64 devices; remembering their last epoch prevents
    // canceled native OPEN operations from resurrecting an older connection.
    retired: BTreeMap<u64, u32>,
}
impl Sessions {
    pub fn new(own_id: u64, protocol: u8) -> Self {
        Self {
            own_id,
            presence: None,
            protocol,
            next: 0,
            peers: BTreeMap::new(),
            retired: BTreeMap::new(),
        }
    }
    pub fn ensure(&mut self, peer: u64) -> io::Result<&mut Peer> {
        if peer == 0 || peer >= (1 << 48) || peer == self.own_id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !self.peers.contains_key(&peer) {
            if self.peers.len() + 1 >= super::super::MAX_PEERS
                || (!self.retired.contains_key(&peer)
                    && self.retired.len() >= super::super::MAX_DISCOVERED)
            {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.next = self
                .next
                .checked_add(1)
                .ok_or_else(|| io::Error::other("Bluetooth connection epoch exhausted"))?;
            self.peers.insert(peer, Peer::new(self.next));
        }
        Ok(self.peers.get_mut(&peer).unwrap())
    }
    /// Returns the peer and whether a previous byte stream must be replaced.
    pub fn receive_open(&mut self, client: &str, value: &[u8]) -> io::Result<(u64, bool)> {
        if value.len() != 11 || value[0] != self.protocol || client.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut id = [0; 8];
        id[..6].copy_from_slice(&value[1..7]);
        let id = u64::from_le_bytes(id);
        let epoch = u32::from_le_bytes(value[7..].try_into().unwrap());
        if id == 0 || id >= (1 << 48) || id == self.own_id {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if epoch == 0
            || self
                .retired
                .get(&id)
                .is_some_and(|old| epoch < *old || (epoch == *old && !self.peers.contains_key(&id)))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // An OS client identity can outlive a restarted game process. Its new
        // node identity replaces the old stream, rather than making status/data
        // lookup ambiguous. Closing the old ingress wakes its reader with EOF.
        let replaced: Vec<_> = self
            .peers
            .iter()
            .filter(|(peer, p)| **peer != id && p.client.as_deref() == Some(client))
            .map(|(id, _)| *id)
            .collect();
        for old in replaced {
            self.remove(old);
        }
        let peer = self.ensure(id)?;
        if peer.remote.is_some_and(|old| epoch < old) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let reset = peer.remote.is_some_and(|old| epoch > old);
        if reset {
            let own = peer.own;
            *peer = Peer::new(own);
        } else if peer.client.as_deref().is_some_and(|old| old != client) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        peer.remote = Some(epoch);
        peer.client = Some(client.to_owned());
        if let Some(send) = peer.waiting_for_open.take() {
            let _ = send.send(epoch);
        }
        Ok((id, reset))
    }
    pub fn read_status(&self, client: &str) -> io::Result<Vec<u8>> {
        self.peers
            .values()
            .find(|peer| peer.client.as_deref() == Some(client))
            .map(|peer| peer.own.to_le_bytes().to_vec())
            .ok_or(io::ErrorKind::NotConnected.into())
    }
    pub fn receive_data(&self, client: &str, value: &[u8]) -> io::Result<()> {
        if !(HEADER + 1..=MAX_ATT_VALUE).contains(&value.len()) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let source = u32::from_le_bytes(value[..4].try_into().unwrap());
        let destination = u32::from_le_bytes(value[4..HEADER].try_into().unwrap());
        let peer = self
            .peers
            .values()
            .find(|peer| peer.client.as_deref() == Some(client))
            .ok_or(io::ErrorKind::NotConnected)?;
        if source == 0 || peer.remote != Some(source) || peer.own != destination {
            return Err(io::ErrorKind::InvalidData.into());
        }
        peer.input
            .try_send(value[HEADER..].to_vec())
            .map_err(|_| io::ErrorKind::WouldBlock.into())
    }
    pub fn pipe(
        &mut self,
        id: u64,
        own: u32,
        remote: u32,
        limit: usize,
        write: Write,
    ) -> io::Result<Option<Pipe>> {
        if !(HEADER + 1..=MAX_ATT_VALUE).contains(&limit) || remote == 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let peer = self.peers.get_mut(&id).ok_or(io::ErrorKind::NotConnected)?;
        if peer.own != own || peer.remote != Some(remote) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let Some(read) = peer.output.take() else {
            return Ok(None);
        };
        let mut epochs = [0; HEADER];
        epochs[..4].copy_from_slice(&own.to_le_bytes());
        epochs[4..].copy_from_slice(&remote.to_le_bytes());
        Ok(Some(Pipe {
            read: Box::pin(read),
            buffered: io::Cursor::new(Vec::new()),
            write,
            sending: None,
            epochs,
            limit,
        }))
    }
    pub fn remove(&mut self, id: u64) {
        if let Some(peer) = self.peers.remove(&id)
            && let Some(epoch) = peer.remote
        {
            self.retired.insert(id, epoch);
        }
    }
    pub fn clear(&mut self) {
        let ids: Vec<_> = self.peers.keys().copied().collect();
        for id in ids {
            self.remove(id);
        }
    }
}

pub(super) enum Request {
    Read {
        characteristic: Uuid,
        client: String,
        offset: usize,
        reply: oneshot::Sender<io::Result<Vec<u8>>>,
    },
    Write {
        characteristic: Uuid,
        client: String,
        offset: usize,
        value: Vec<u8>,
        reply: oneshot::Sender<io::Result<()>>,
    },
}
impl Request {
    pub fn handle(self, sessions: &mut Sessions) -> Option<(u64, bool)> {
        match self {
            Self::Read {
                characteristic,
                client,
                offset,
                reply,
            } => {
                let value = if characteristic == STATUS {
                    sessions.read_status(&client)
                } else if characteristic == super::PRESENCE {
                    sessions
                        .presence
                        .map(|bytes| bytes.to_vec())
                        .ok_or_else(|| io::ErrorKind::NotFound.into())
                } else {
                    Err(io::ErrorKind::PermissionDenied.into())
                };
                let _ = reply.send(value.and_then(|value| {
                    value
                        .get(offset..)
                        .map(<[u8]>::to_vec)
                        .ok_or(io::ErrorKind::InvalidInput.into())
                }));
                None
            }
            Self::Write {
                characteristic,
                client,
                offset,
                value,
                reply,
            } => {
                let result = if offset != 0 {
                    Err(io::ErrorKind::InvalidInput.into())
                } else if characteristic == OPEN {
                    sessions.receive_open(&client, &value).map(Some)
                } else if characteristic == DATA {
                    sessions.receive_data(&client, &value).map(|()| None)
                } else {
                    Err(io::ErrorKind::PermissionDenied.into())
                };
                match result {
                    Ok(event) => {
                        let _ = reply.send(Ok(()));
                        event
                    }
                    Err(error) => {
                        let _ = reply.send(Err(error));
                        None
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests;
