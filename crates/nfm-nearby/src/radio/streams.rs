//! Bounded message framing and connection ownership for native Bluetooth streams.
//! The wire format is also used by Linux's LE L2CAP adapter.
use super::{Driver, Event, MAX_MESSAGE, MAX_PEERS};
use bytes::{Bytes, BytesMut};
use futures::{
    FutureExt, Sink, SinkExt, Stream, StreamExt,
    future::{AbortHandle, Abortable, LocalBoxFuture},
    stream::FuturesUnordered,
};
use std::{collections::BTreeMap, io};

use super::wire::Opened;
#[cfg(test)]
use super::wire::{bounded, codec, handshake};
struct Link {
    epoch: u64,
    preferred: bool,
    send: async_channel::Sender<Vec<u8>>,
    abort: AbortHandle,
}
impl Drop for Link {
    fn drop(&mut self) {
        self.abort.abort();
    }
}
type Packet = (u64, u64, Vec<u8>);
pub(super) struct Links {
    peers: BTreeMap<u64, Link>,
    tasks: FuturesUnordered<LocalBoxFuture<'static, (u64, u64)>>,
    incoming: async_channel::Receiver<Packet>,
    events: async_channel::Sender<Packet>,
    epoch: u64,
}
impl Default for Links {
    fn default() -> Self {
        let (events, incoming) = async_channel::bounded(256);
        Self {
            peers: BTreeMap::new(),
            tasks: FuturesUnordered::new(),
            incoming,
            events,
            epoch: 0,
        }
    }
}
impl Links {
    pub fn contains(&self, id: u64) -> bool {
        self.peers.contains_key(&id)
    }
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.peers.len()
    }
    pub fn insert<W>(&mut self, driver: &Driver, opened: Opened<W>)
    where
        W: Sink<Bytes, Error = io::Error> + Stream<Item = io::Result<BytesMut>> + Unpin + 'static,
    {
        let id = opened.id;
        let preferred = opened.outbound == (driver.id < id);
        if self
            .peers
            .get(&id)
            .is_some_and(|l| l.preferred || !preferred)
            || (!self.peers.contains_key(&id) && self.peers.len() + 1 >= MAX_PEERS)
        {
            return;
        }
        if self.peers.remove(&id).is_some() {
            driver.publish(Event::Disconnected(id));
        }
        self.epoch = self.epoch.wrapping_add(1);
        let epoch = self.epoch;
        let (send, outgoing) = async_channel::bounded(128);
        let (abort, registration) = AbortHandle::new_pair();
        let events = self.events.clone();
        self.tasks.push(
            async move {
                let _ = Abortable::new(
                    messages(opened.wire, outgoing, events, id, epoch),
                    registration,
                )
                .await;
                (id, epoch)
            }
            .boxed_local(),
        );
        self.peers.insert(
            id,
            Link {
                epoch,
                preferred,
                send,
                abort,
            },
        );
        driver.publish(Event::Connected(id));
    }
    pub fn send(
        &mut self,
        driver: &Driver,
        peer: u64,
        bytes: Vec<u8>,
        reliable: bool,
    ) -> io::Result<()> {
        if bytes.is_empty() || bytes.len() > MAX_MESSAGE {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if let Some(link) = self.peers.get(&peer)
            && let Err(error) = link.send.try_send(bytes)
            && (reliable || matches!(error, async_channel::TrySendError::Closed(_)))
        {
            self.remove(driver, peer);
        }
        Ok(())
    }
    pub fn remove(&mut self, driver: &Driver, id: u64) {
        if self.peers.remove(&id).is_some() {
            driver.publish(Event::Disconnected(id));
        }
    }
    pub fn clear(&mut self, driver: &Driver) {
        for id in self.peers.keys() {
            driver.publish(Event::Disconnected(*id));
        }
        self.peers.clear();
        self.tasks.clear();
        while self.incoming.try_recv().is_ok() {}
    }
    pub async fn next(&mut self) -> Event {
        loop {
            let next = async {
                if self.tasks.is_empty() {
                    futures::future::pending().await
                } else {
                    self.tasks.next().await.unwrap()
                }
            }
            .fuse();
            futures::pin_mut!(next);
            futures::select! {
                packet = self.incoming.recv().fuse() => {
                    let (peer, epoch, bytes) = packet.expect("link sender is owned by self");
                    if self.peers.get(&peer).is_some_and(|l| l.epoch == epoch) {
                        return Event::Data {peer, bytes};
                    }
                }
                closed = next => {
                    let (id, epoch) = closed;
                    if self.peers.get(&id).is_some_and(|l| l.epoch == epoch) {
                        self.peers.remove(&id);
                        return Event::Disconnected(id);
                    }
                }
            }
        }
    }
}
async fn messages<W>(
    wire: W,
    outgoing: async_channel::Receiver<Vec<u8>>,
    events: async_channel::Sender<Packet>,
    peer: u64,
    epoch: u64,
) -> io::Result<()>
where
    W: Sink<Bytes, Error = io::Error> + Stream<Item = io::Result<BytesMut>> + Unpin,
{
    let (mut write, mut read) = wire.split();
    let receiving = async {
        loop {
            let bytes = read.next().await.ok_or(io::ErrorKind::UnexpectedEof)??;
            if bytes.is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            events
                .send((peer, epoch, bytes.to_vec()))
                .await
                .map_err(io::Error::other)?;
        }
    };
    let sending = async {
        while let Ok(bytes) = outgoing.recv().await {
            write.send(Bytes::from(bytes)).await?;
        }
        Ok(())
    };
    futures::pin_mut!(receiving, sending);
    match futures::future::select(receiving, sending).await {
        futures::future::Either::Left((result, _))
        | futures::future::Either::Right((result, _)) => result,
    }
}

#[cfg(test)]
mod tests;
