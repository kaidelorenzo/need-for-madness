use super::{Context, MAX_PACKET, Out, State, closed, mux};
use crate::NativeAddress;
use futures::{
    future::{BoxFuture, FutureExt},
    select,
};
use nfm_nearby::{
    direct::Advertisement,
    radio::{self, Event},
};
use std::{
    collections::BTreeMap,
    io,
    sync::{Arc, Mutex, Weak},
};

enum Input {
    Out(Out),
    Event(Event),
    Sent(io::Result<()>),
    Closed,
}
#[allow(
    clippy::too_many_lines,
    reason = "Keep the bounded native-driver transition table in one place"
)]
pub(super) async fn run(
    node: radio::Node,
    protocol: u8,
    state: Arc<Mutex<State>>,
    context: Weak<Context>,
    outgoing: flume::Receiver<Out>,
) -> io::Result<()> {
    let mut peers = BTreeMap::<u64, mux::Peer>::new();
    let mut waiting = BTreeMap::<u64, Vec<mux::Open>>::new();
    let mut sending: Option<BoxFuture<'static, io::Result<()>>> = None;
    loop {
        let input = {
            let accept_out = sending.is_none();
            let next = async {
                if accept_out {
                    outgoing.recv_async().await.ok()
                } else {
                    futures::future::pending().await
                }
            }
            .fuse();
            let sent = async {
                if let Some(future) = &mut sending {
                    future.await
                } else {
                    futures::future::pending().await
                }
            }
            .fuse();
            futures::pin_mut!(next, sent);
            select! {
                out = next => out.map_or(Input::Closed, Input::Out),
                event = node.events.recv().fuse() => event.map_or(Input::Closed, Input::Event),
                result = sent => Input::Sent(result),
            }
        };
        let command = match input {
            Input::Closed => return Ok(()),
            Input::Sent(result) => {
                result?;
                sending = None;
                None
            }
            Input::Out(Out::Command(command)) => Some(command),

            Input::Out(Out::Packet {
                peer,
                reliable,
                bytes,
            }) => {
                if !peers.contains_key(&peer) && !reliable {
                    if state.lock().unwrap().relay.is_some() {
                        // Losing a Bluetooth route must never initiate a new pairing.
                        continue;
                    }
                    if let std::collections::btree_map::Entry::Vacant(entry) = waiting.entry(peer) {
                        entry.insert(Vec::new());
                        Some(radio::Command::Invite(peer))
                    } else {
                        None
                    }
                } else {
                    Some(radio::Command::Send {
                        peer,
                        reliable,
                        bytes,
                    })
                }
            }
            Input::Out(Out::Open { peer, port, reply }) => {
                if let Some(link) = peers.get_mut(&peer) {
                    forward(link, mux::Open { port, reply });
                    None
                } else {
                    waiting.retain(|_, opens| {
                        opens.retain(|o| !o.reply.is_canceled());
                        !opens.is_empty()
                    });
                    if waiting.len() >= radio::MAX_PEERS {
                        let _ = reply.send(Err(io::Error::other("Too many pending nearby peers")));
                        None
                    } else {
                        let opens = waiting.entry(peer).or_default();
                        let first = opens.is_empty();
                        if opens.len() >= 32 {
                            let _ = reply.send(Err(io::ErrorKind::WouldBlock.into()));
                        } else {
                            opens.push(mux::Open { port, reply });
                        }
                        first.then_some(radio::Command::Invite(peer))
                    }
                }
            }
            Input::Event(Event::Failed(error)) => return Err(io::Error::other(error)),
            #[cfg(target_os = "linux")]
            Input::Event(Event::HostPairing(policy)) => {
                state.lock().unwrap().host_pairing = Some(policy);
                None
            }
            Input::Event(Event::Found { peer, properties }) => {
                if let Ok(info) = Advertisement::from_properties(&properties, protocol) {
                    let mut state = state.lock().unwrap();
                    if state.discovered.contains_key(&peer)
                        || state.discovered.len() < radio::MAX_DISCOVERED
                    {
                        if properties.get("bootstrap").is_some_and(|v| v == "1") {
                            state.hotspots.insert(peer);
                        } else {
                            state.hotspots.remove(&peer);
                        }
                        state.discovered.insert(peer, info);
                    }
                } else {
                    // Empty presence metadata withdraws a room without severing its mesh.
                    let mut shared = state.lock().unwrap();
                    shared.discovered.remove(&peer);
                    shared.hotspots.remove(&peer);
                }
                None
            }
            Input::Event(Event::Lost(peer)) => {
                let mut shared = state.lock().unwrap();
                shared.discovered.remove(&peer);
                shared.hotspots.remove(&peer);
                None
            }
            Input::Event(Event::Connected(peer)) => {
                if !peers.contains_key(&peer)
                    && let Some(context) = context.upgrade()
                {
                    let mut link = mux::peer(
                        node.id,
                        peer,
                        state.clone(),
                        Arc::downgrade(&context),
                        context.outgoing.clone(),
                    )?;
                    for open in waiting.remove(&peer).unwrap_or_default() {
                        forward(&mut link, open);
                    }
                    peers.insert(peer, link);
                }
                None
            }
            Input::Event(Event::ConnectionFailed { peer, reason }) => {
                for open in waiting.remove(&peer).unwrap_or_default() {
                    let _ = open.reply.send(Err(io::Error::other(reason.clone())));
                }
                None
            }
            Input::Event(Event::Disconnected(peer)) | Input::Out(Out::Disconnected(peer)) => {
                peers.remove(&peer);
                waiting.remove(&peer);
                None
            }
            Input::Event(Event::Data { peer, bytes }) => {
                match bytes.split_first() {
                    Some((0, body)) => {
                        if !peers.contains_key(&peer)
                            && let Some(context) = context.upgrade()
                        {
                            let mut link = mux::peer(
                                node.id,
                                peer,
                                state.clone(),
                                Arc::downgrade(&context),
                                context.outgoing.clone(),
                            )?;
                            for open in waiting.remove(&peer).unwrap_or_default() {
                                forward(&mut link, open);
                            }
                            peers.insert(peer, link);
                        }
                        if let Some(link) = peers.get_mut(&peer) {
                            link.bytes.try_send(body.to_vec()).map_err(|_| {
                                io::Error::other("Nearby reliable receive window overflow")
                            })?;
                        }
                    }
                    Some((1, body)) if body.len() >= 4 && body.len() <= MAX_PACKET + 4 => {
                        let from = u16::from_be_bytes(body[..2].try_into().unwrap());
                        let to = u16::from_be_bytes(body[2..4].try_into().unwrap());
                        if from != 0
                            && let Some(socket) = state
                                .lock()
                                .unwrap()
                                .datagrams
                                .get(&to)
                                .and_then(Weak::upgrade)
                        {
                            socket.push(
                                body[4..].to_vec(),
                                NativeAddress {
                                    node: peer,
                                    port: from,
                                },
                            );
                        }
                    }
                    Some((&super::relay::REQUEST | &super::relay::DELIVERY, _))
                        if peers.contains_key(&peer) =>
                    {
                        let shared = state.lock().unwrap();
                        if let Some(relay) = &shared.relay
                            && let Some(command) = relay.receive(&shared, node.id, peer, bytes)
                        {
                            // A full radio queue drops best-effort inputs just like UDP.
                            if node
                                .commands
                                .try_send(command)
                                .is_err_and(|e| e.is_closed())
                            {
                                return Err(closed());
                            }
                        }
                    }
                    _ => {}
                }
                None
            }
        };
        if let Some(command) = command {
            let sender = node.commands.clone();
            sending = Some(async move { sender.send(command).await.map_err(|_| closed()) }.boxed());
        }
    }
}
fn forward(peer: &mut mux::Peer, open: mux::Open) {
    if let Err(error) = peer.open.try_send(open) {
        let _ = error
            .into_inner()
            .reply
            .send(Err(io::ErrorKind::WouldBlock.into()));
    }
}
