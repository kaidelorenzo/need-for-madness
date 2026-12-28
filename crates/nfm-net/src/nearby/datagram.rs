use super::{Hub, MAX_PACKET, Out, State, allocate, check, send};
use crate::NativeAddress;
use futures::task::AtomicWaker;
use nfm_io::Ready;
use std::{
    collections::VecDeque,
    io,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};

pub(super) struct DatagramState {
    pub waker: AtomicWaker,
    incoming: Mutex<VecDeque<(Vec<u8>, NativeAddress)>>,
    outgoing: flume::Sender<Out>,
}
impl DatagramState {
    pub fn push(&self, bytes: Vec<u8>, source: NativeAddress) {
        let mut queue = self.incoming.lock().unwrap();
        // Like a UDP receive buffer, this may discard packets under congestion.
        if queue.len() < 256 {
            queue.push_back((bytes, source));
            self.waker.wake();
        }
    }
}
#[derive(Clone)]
pub struct Datagram {
    hub: Hub,
    state: Arc<DatagramState>,
    port: u16,
}
impl Datagram {
    #[must_use]
    pub fn local_addr(&self) -> NativeAddress {
        NativeAddress {
            node: self.hub.id(),
            port: self.port,
        }
    }
    #[must_use]
    pub fn hub(&self) -> Hub {
        self.hub.clone()
    }
    /// # Errors
    /// Returns `WouldBlock` when no datagram is available, or a transport failure.
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn recv_from(&self, bytes: &mut [u8]) -> io::Result<(usize, NativeAddress)> {
        check(&self.hub.0.state.lock().unwrap())?;
        let Some((packet, from)) = self.state.incoming.lock().unwrap().pop_front() else {
            return Err(io::ErrorKind::WouldBlock.into());
        };
        let count = bytes.len().min(packet.len());
        bytes[..count].copy_from_slice(&packet[..count]);
        Ok((count, from))
    }
    /// # Errors
    /// Reports congestion, oversized datagrams or a closed transport.
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn send_to(&self, bytes: &[u8], target: NativeAddress) -> io::Result<usize> {
        if bytes.len() > MAX_PACKET || target.port == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let via = {
            let state = self.hub.0.state.lock().unwrap();
            check(&state)?;
            state
                .relay
                .as_ref()
                .and_then(|relay| relay.via(self.hub.id(), target.node))
        };
        let mut packet = Vec::with_capacity(bytes.len() + if via.is_some() { 13 } else { 5 });
        if via.is_some() {
            packet.push(super::relay::REQUEST);
            packet.extend(target.node.to_be_bytes());
        } else {
            packet.push(1);
        }
        packet.extend(self.port.to_be_bytes());
        packet.extend(target.port.to_be_bytes());
        packet.extend(bytes);
        send(
            &self.state.outgoing,
            Out::Packet {
                peer: via.unwrap_or(target.node),
                reliable: false,
                bytes: packet,
            },
        )?;
        Ok(bytes.len())
    }
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn discard_received(&self) {
        self.state.incoming.lock().unwrap().clear();
    }
}
impl Ready for Datagram {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.state.waker.register(cx.waker());
        if !self.state.incoming.lock().unwrap().is_empty()
            || self.hub.0.state.lock().unwrap().error.is_some()
        {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
pub(super) fn bind(hub: Hub, port: u16) -> io::Result<Datagram> {
    let state = Arc::new(DatagramState {
        waker: AtomicWaker::new(),
        incoming: Mutex::default(),
        outgoing: hub.0.outgoing.clone(),
    });
    let chosen = {
        let mut shared = hub.0.state.lock().unwrap();
        check(&shared)?;
        let State {
            next_port,
            datagrams,
            ..
        } = &mut *shared;
        let port = allocate(next_port, datagrams, port)?;
        datagrams.insert(port, Arc::downgrade(&state));
        port
    };
    Ok(Datagram {
        hub,
        state,
        port: chosen,
    })
}
