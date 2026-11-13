//! `BlueZ` handles BLE discovery; Linux's credit-based L2CAP stream handles MTUs,
//! fragmentation and reliable delivery. Bluetooth input traffic shares that link.
mod beacon;
use super::{Command, Driver, Event, MAX_DISCOVERED, MAX_MESSAGE, MAX_PEERS};
use beacon::Beacon;
use bluer::{Adapter, AdapterEvent, Address, DiscoveryFilter, DiscoveryTransport, adv, l2cap};
use bytes::Bytes;
use futures::{FutureExt, SinkExt, StreamExt, future::BoxFuture, stream::FuturesUnordered};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    time::Duration,
};
use tokio_util::codec::{Framed, LengthDelimitedCodec};
type Wire = Framed<l2cap::Stream, LengthDelimitedCodec>;
type Opening = BoxFuture<'static, (Option<u64>, io::Result<Opened>)>;
struct Opened {
    id: u64,
    outbound: bool,
    wire: Wire,
}
struct Link {
    epoch: u64,
    preferred: bool,
    send: async_channel::Sender<Vec<u8>>,
    _task: nfm_runtime::Task<()>,
}
enum Internal {
    Data(u64, u64, Vec<u8>),
    Closed(u64, u64),
}
struct Remote {
    address: l2cap::SocketAddr,
    seen: std::time::Instant,
}
fn failed(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}
fn security() -> l2cap::Security {
    l2cap::Security {
        level: l2cap::SecurityLevel::Medium,
        key_size: 0,
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep the bounded native I/O transition table together; read futures retain partial frames"
)]
pub(super) async fn run(driver: &Driver, protocol: u8) -> io::Result<()> {
    let session = bluer::Session::new().await.map_err(failed)?;
    let adapter = session.default_adapter().await.map_err(failed)?;
    adapter.set_powered(true).await.map_err(failed)?;
    let local = l2cap::SocketAddr::new(
        adapter.address().await.map_err(failed)?,
        adapter.address_type().await.map_err(failed)?,
        0,
    );
    let socket = l2cap::Socket::new_stream()?;
    socket.set_security(security())?;
    socket.bind(local)?;
    let listener = socket.listen(u32::try_from(MAX_PEERS).unwrap())?;
    let psm = listener.as_ref().local_addr()?.psm;
    if !(0x80..=0xff).contains(&psm) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "The adapter did not allocate an LE credit-based PSM",
        ));
    }
    let mut advertisement = None;
    let mut discovery: Option<futures::stream::BoxStream<'static, AdapterEvent>> = None;
    let mut remotes = BTreeMap::<u64, Remote>::new();
    let mut links = BTreeMap::<u64, Link>::new();
    let mut pending_ids = BTreeSet::new();
    let mut openings = FuturesUnordered::<Opening>::new();
    let (closed, closures) = async_channel::bounded::<Internal>(256);
    let mut epoch = 0_u64;
    let mut expiration = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
    loop {
        enum Next {
            Command(Command),
            Accepted(l2cap::Stream),
            Device(Address, bool),
            Opened(Option<u64>, io::Result<Opened>),
            Closed(u64, u64),
            Data(u64, u64, Vec<u8>),
            Stop,
            Expire,
        }
        let next = {
            let scan = async {
                match &mut discovery {
                    Some(events) => match events.next().await {
                        Some(AdapterEvent::DeviceAdded(a)) => Next::Device(a, true),
                        Some(AdapterEvent::DeviceRemoved(a)) => Next::Device(a, false),
                        _ => Next::Stop,
                    },
                    None => futures::future::pending().await,
                }
            }
            .fuse();
            let opening = async {
                if openings.is_empty() {
                    futures::future::pending().await
                } else {
                    openings.next().await.unwrap()
                }
            }
            .fuse();
            futures::pin_mut!(scan, opening);
            futures::select! {
                command = driver.commands.recv().fuse() => command.map_or(Next::Stop, Next::Command),
                accepted = listener.accept().fuse() => Next::Accepted(accepted?.0),
                event = scan => event,
                () = expiration.as_mut().fuse() => Next::Expire,
                result = opening => { let (id, result) = result; Next::Opened(id, result) },
                close = closures.recv().fuse() => { match close.map_err(failed)? { Internal::Closed(id, epoch) => Next::Closed(id, epoch), Internal::Data(id, epoch, bytes) => Next::Data(id, epoch, bytes) } },
            }
        };
        match next {
            Next::Stop => return Ok(()),
            Next::Expire => {
                let expired: Vec<_> = remotes
                    .iter()
                    .filter(|(id, r)| {
                        !links.contains_key(id) && r.seen.elapsed() > Duration::from_secs(5)
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in expired {
                    remotes.remove(&id);
                    driver.publish(Event::Lost(id));
                }
                expiration = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
            }
            Next::Command(Command::Browse(true)) if discovery.is_none() => {
                adapter
                    .set_discovery_filter(DiscoveryFilter {
                        transport: DiscoveryTransport::Le,
                        duplicate_data: true,
                        ..Default::default()
                    })
                    .await
                    .map_err(failed)?;
                discovery = Some(
                    adapter
                        .discover_devices_with_changes()
                        .await
                        .map_err(failed)?
                        .boxed(),
                );
            }
            Next::Command(Command::Browse(false)) => {
                discovery = None;
            }
            Next::Command(Command::Advertise(props)) => {
                if let Some(previous) = advertisement.take() {
                    drop(previous);
                    let until = std::time::Instant::now() + Duration::from_secs(2);
                    while adapter
                        .active_advertising_instances()
                        .await
                        .map_err(failed)?
                        >= adapter
                            .supported_advertising_instances()
                            .await
                            .map_err(failed)?
                    {
                        if std::time::Instant::now() >= until {
                            return Err(io::Error::new(
                                io::ErrorKind::WouldBlock,
                                "Bluetooth advertising slots remain occupied",
                            ));
                        }
                        nfm_runtime::sleep(Duration::from_millis(10)).await;
                    }
                }
                let info = props
                    .as_ref()
                    .and_then(|p| crate::direct::Advertisement::from_properties(p, protocol).ok());
                let hotspot = props
                    .as_ref()
                    .is_some_and(|p| p.get("bootstrap").is_some_and(|v| v == "1"));
                let beacon = Beacon {
                    id: driver.id,
                    psm,
                    protocol,
                    listed: info.is_some(),
                    racing: info.as_ref().is_some_and(|i| i.racing),
                    players: info.as_ref().map_or(1, |i| i.players),
                    capacity: info.as_ref().map_or(8, |i| i.capacity),
                    bootstrap: hotspot,
                };
                let title = info.as_ref().map_or("Nearby player", |i| i.title.as_str());
                let mut name = String::from("NFM ");
                for ch in title.chars() {
                    if name.len() + ch.len_utf8() > 26 {
                        break;
                    }
                    name.push(ch);
                }
                advertisement = Some(
                    adapter
                        .advertise(adv::Advertisement {
                            advertisement_type: adv::Type::Peripheral,
                            discoverable: Some(true),
                            service_data: [(beacon::GAME, beacon.encode().to_vec())]
                                .into_iter()
                                .collect(),
                            local_name: Some(name),
                            ..Default::default()
                        })
                        .await
                        .map_err(failed)?,
                );
            }
            Next::Command(Command::Invite(id))
                if !links.contains_key(&id) && pending_ids.len() < MAX_PEERS =>
            {
                if let Some(remote) = remotes.get(&id)
                    && pending_ids.insert(id)
                {
                    let remote = remote.address;
                    let own = driver.id;
                    openings.push(
                        async move {
                            let opening = async {
                                let socket = l2cap::Socket::new_stream()?;
                                socket.set_security(security())?;
                                socket.bind(local)?;
                                let stream = socket.connect(remote).await?;
                                handshake(stream, own, protocol, Some(id), true).await
                            };
                            (Some(id), bounded(opening).await)
                        }
                        .boxed(),
                    );
                } else if !remotes.contains_key(&id) {
                    driver.publish(Event::Disconnected(id));
                }
            }
            Next::Command(Command::Invite(_) | Command::Browse(true)) => {}
            Next::Command(Command::Send {
                peer,
                bytes,
                reliable,
            }) => {
                if bytes.len() > MAX_MESSAGE {
                    return Err(io::ErrorKind::InvalidInput.into());
                }
                if let Some(link) = links.get(&peer)
                    && let Err(error) = link.send.try_send(bytes)
                    && (reliable || matches!(error, async_channel::TrySendError::Closed(_)))
                {
                    links.remove(&peer);
                    driver.publish(Event::Disconnected(peer));
                }
            }
            Next::Command(Command::Disconnect) => {
                for id in links.keys() {
                    driver.publish(Event::Disconnected(*id));
                }
                links.clear();
                openings.clear();
                pending_ids.clear();
            }
            Next::Accepted(stream) => {
                if links.len() + openings.len() < MAX_PEERS {
                    let own = driver.id;
                    openings.push(
                        async move {
                            (
                                None,
                                bounded(handshake(stream, own, protocol, None, false)).await,
                            )
                        }
                        .boxed(),
                    );
                }
            }
            Next::Device(address, added) => {
                if added {
                    discover(&adapter, address, driver, protocol, &mut remotes).await?;
                } else {
                    let ids: Vec<_> = remotes
                        .iter()
                        .filter(|(_, p)| p.address.addr == address)
                        .map(|(id, _)| *id)
                        .collect();
                    for id in ids {
                        remotes.remove(&id);
                        driver.publish(Event::Lost(id));
                    }
                }
            }
            Next::Opened(_, Ok(opened)) => {
                pending_ids.remove(&opened.id);
                let preferred = opened.outbound == (driver.id < opened.id);
                if links
                    .get(&opened.id)
                    .is_some_and(|l| l.preferred || !preferred)
                {
                    continue;
                }
                if !links.contains_key(&opened.id) && links.len() + 1 >= MAX_PEERS {
                    continue;
                }
                epoch = epoch.wrapping_add(1);
                let id = opened.id;
                let generation = epoch;
                let (send, outgoing) = async_channel::bounded(128);
                if links.remove(&id).is_some() {
                    driver.publish(Event::Disconnected(id));
                }
                let events = closed.clone();
                let closed = closed.clone();
                let task = nfm_runtime::spawn(async move {
                    let _ = messages(opened.wire, outgoing, events, id, generation).await;
                    let _ = closed.send(Internal::Closed(id, generation)).await;
                })?;
                let first = links
                    .insert(
                        id,
                        Link {
                            epoch,
                            preferred,
                            send,
                            _task: task,
                        },
                    )
                    .is_none();
                if first {
                    driver.publish(Event::Connected(id));
                }
            }
            Next::Opened(id, Err(_)) => {
                if let Some(id) = id {
                    pending_ids.remove(&id);
                    driver.publish(Event::Disconnected(id));
                }
            }
            Next::Data(id, generation, bytes) => {
                if links.get(&id).is_some_and(|p| p.epoch == generation) {
                    driver.publish(Event::Data { peer: id, bytes });
                }
            }
            Next::Closed(id, generation) => {
                if links.get(&id).is_some_and(|p| p.epoch == generation) {
                    links.remove(&id);
                    driver.publish(Event::Disconnected(id));
                }
            }
        }
    }
}
async fn bounded<T>(future: impl std::future::Future<Output = io::Result<T>>) -> io::Result<T> {
    futures::pin_mut!(future);
    match futures::future::select(
        future,
        Box::pin(nfm_runtime::sleep(Duration::from_secs(10))),
    )
    .await
    {
        futures::future::Either::Left((value, _)) => value,
        futures::future::Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
    }
}
async fn handshake(
    stream: l2cap::Stream,
    own: u64,
    protocol: u8,
    expected: Option<u64>,
    outbound: bool,
) -> io::Result<Opened> {
    let mut wire = Framed::new(stream, codec());
    let mut hello = [0; 13];
    hello[..4].copy_from_slice(b"NFMB");
    hello[4] = protocol;
    hello[5..].copy_from_slice(&own.to_le_bytes());
    wire.send(Bytes::copy_from_slice(&hello)).await?;
    let remote = wire.next().await.ok_or(io::ErrorKind::UnexpectedEof)??;
    if remote.len() != hello.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let id = u64::from_le_bytes(remote[5..].try_into().unwrap());
    if remote[..5] != hello[..5]
        || id == 0
        || id >= (1 << 48)
        || id == own
        || expected.is_some_and(|e| e != id)
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Opened { id, outbound, wire })
}
async fn discover(
    adapter: &Adapter,
    address: Address,
    driver: &Driver,
    protocol: u8,
    remotes: &mut BTreeMap<u64, Remote>,
) -> io::Result<()> {
    let device = adapter.device(address).map_err(failed)?;
    let Ok(Some(data)) = device.service_data().await else {
        return Ok(());
    };
    for (uuid, bytes) in data {
        let Ok(beacon) = Beacon::decode(&bytes, uuid, protocol) else {
            continue;
        };
        if beacon.id == driver.id
            || (!remotes.contains_key(&beacon.id) && remotes.len() >= MAX_DISCOVERED)
        {
            continue;
        }
        let Ok(kind) = device.address_type().await else {
            continue;
        };
        remotes.insert(
            beacon.id,
            Remote {
                address: l2cap::SocketAddr::new(address, kind, beacon.psm),
                seen: std::time::Instant::now(),
            },
        );
        if beacon.listed {
            driver.publish(Event::Found {
                peer: beacon.id,
                properties: beacon.properties(device.name().await.ok().flatten()),
            });
        } else {
            driver.publish(Event::Lost(beacon.id));
        }
    }
    Ok(())
}
async fn messages(
    wire: Wire,
    outgoing: async_channel::Receiver<Vec<u8>>,
    events: async_channel::Sender<Internal>,
    peer: u64,
    generation: u64,
) -> io::Result<()> {
    let (mut write, mut read) = wire.split();
    let receiving = async {
        loop {
            let bytes = read.next().await.ok_or(io::ErrorKind::UnexpectedEof)??;
            if bytes.is_empty() {
                return Err(io::ErrorKind::InvalidData.into());
            }
            events
                .send(Internal::Data(peer, generation, bytes.to_vec()))
                .await
                .map_err(failed)?;
        }
        #[allow(unreachable_code)]
        Ok::<(), io::Error>(())
    };
    let sending = async {
        while let Ok(bytes) = outgoing.recv().await {
            if bytes.is_empty() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            write.send(Bytes::from(bytes)).await?;
        }
        Ok::<_, io::Error>(())
    };
    futures::pin_mut!(receiving, sending);
    match futures::future::select(receiving, sending).await {
        futures::future::Either::Left((result, _))
        | futures::future::Either::Right((result, _)) => result,
    }
}
fn codec() -> LengthDelimitedCodec {
    LengthDelimitedCodec::builder()
        .length_field_length(2)
        .little_endian()
        .max_frame_length(MAX_MESSAGE)
        .new_codec()
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio_util::codec::{Decoder, Encoder};
    #[test]
    fn library_codec_preserves_partial_frames_and_bounds_peer_lengths() {
        let mut codec = codec();
        let mut bytes = bytes::BytesMut::new();
        codec
            .encode(Bytes::from_static(b"first"), &mut bytes)
            .unwrap();
        codec
            .encode(Bytes::from(vec![42; MAX_MESSAGE]), &mut bytes)
            .unwrap();
        let mut partial = bytes.split_to(1);
        assert!(codec.decode(&mut partial).unwrap().is_none());
        partial.extend_from_slice(&bytes);
        assert_eq!(
            codec.decode(&mut partial).unwrap().unwrap().as_ref(),
            b"first"
        );
        assert_eq!(
            codec.decode(&mut partial).unwrap().unwrap().len(),
            MAX_MESSAGE
        );
        assert!(
            codec
                .decode(&mut bytes::BytesMut::from(&[255, 255][..]))
                .is_err()
        );
    }
}
