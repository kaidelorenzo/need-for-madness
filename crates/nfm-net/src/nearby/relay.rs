//! Bluetooth race datagrams use the original listener as a single hop.
//! The listener derives the sender from the connected radio link.
use super::{MAX_PACKET, State, radio};
use crate::{NativeAddress, link::Route, lobby::Member};
use std::collections::BTreeSet;

pub(super) const REQUEST: u8 = 2;
pub(super) const DELIVERY: u8 = 3;

pub(super) struct Relay {
    host: u64,
    drivers: BTreeSet<NativeAddress>,
}

impl Relay {
    pub(super) fn new(host: u64, members: &[Member]) -> Self {
        let drivers = members
            .iter()
            .filter_map(|member| match member.address {
                Route::Nearby(address) => Some(address),
                Route::Ip(_) => None,
            })
            .collect();
        Self { host, drivers }
    }

    pub(super) fn via(&self, local: u64, target: u64) -> Option<u64> {
        (local != self.host && target != self.host).then_some(self.host)
    }

    // Requests carry a destination node. Deliveries carry a source node.
    // Both preserve the ordinary datagram ports and payload.
    pub(super) fn receive(
        &self,
        state: &State,
        local: u64,
        peer: u64,
        mut bytes: Vec<u8>,
    ) -> Option<radio::Command> {
        if !(13..=MAX_PACKET + 13).contains(&bytes.len()) {
            return None;
        }
        let other = u64::from_be_bytes(bytes[1..9].try_into().ok()?);
        let (from, to) = match bytes[0] {
            REQUEST if local == self.host => (peer, other),
            DELIVERY if peer == self.host => (other, local),
            _ => return None,
        };
        let source = NativeAddress {
            node: from,
            port: u16::from_be_bytes([bytes[9], bytes[10]]),
        };
        let target = NativeAddress {
            node: to,
            port: u16::from_be_bytes([bytes[11], bytes[12]]),
        };
        if from == to
            || from == self.host
            || to == self.host
            || !self.drivers.contains(&source)
            || !self.drivers.contains(&target)
        {
            return None;
        }
        if local == self.host {
            bytes[0] = DELIVERY;
            bytes[1..9].copy_from_slice(&from.to_be_bytes());
            return Some(radio::Command::Send {
                peer: to,
                bytes,
                reliable: false,
            });
        }
        let socket = state.datagrams.get(&target.port)?.upgrade()?;
        socket.push(bytes.split_off(13), source);
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_forward_between_committed_guest_endpoints() {
        let relay = Relay {
            host: 10,
            drivers: [20, 30].map(|node| NativeAddress { node, port: 42 }).into(),
        };
        let state = State::default();
        let mut request = vec![REQUEST];
        request.extend(30_u64.to_be_bytes());
        request.extend([0, 42, 0, 42, 1, 2]);
        let Some(radio::Command::Send {
            peer,
            bytes,
            reliable: false,
        }) = relay.receive(&state, 10, 20, request.clone())
        else {
            panic!("missing guest delivery")
        };
        assert_eq!(peer, 30);
        assert_eq!(bytes[0], DELIVERY);
        assert_eq!(&bytes[1..9], &20_u64.to_be_bytes());
        assert_eq!(&bytes[9..], &request[9..]);
        for peer in [10, 30, 40] {
            assert!(relay.receive(&state, 10, peer, request.clone()).is_none());
        }
        assert!(relay.receive(&state, 10, 20, bytes).is_none());
        assert!(relay.receive(&state, 10, 20, vec![REQUEST]).is_none());
        request[12] = 43;
        assert!(relay.receive(&state, 10, 20, request).is_none());
    }
}
