//! One BLE GATT protocol on all desktops. Both directions use standard ATT write
//! responses, avoiding a second notification/retransmission protocol. Each node
//! provides a server and opens a client to its peer; the game sees one duplex stream.
mod server;
mod session;
use super::{
    Command, Driver, Event, MAX_DISCOVERED, MAX_PEERS,
    beacon::{Beacon, GAME},
    streams::Links,
    wire,
};
use crate::direct::Advertisement;
use bluest::{Adapter, AdvertisingDevice, Device};
use futures::{
    FutureExt, StreamExt,
    future::{AbortHandle, Abortable, LocalBoxFuture},
    stream::{FuturesUnordered, LocalBoxStream},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    time::{Duration, Instant},
};
use tokio_util::{codec::Framed, compat::FuturesAsyncReadCompatExt};
use uuid::Uuid;
const OPEN: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead2);
const STATUS: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead3);
const DATA: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead4);
type Wire =
    Framed<tokio_util::compat::Compat<session::Pipe>, tokio_util::codec::LengthDelimitedCodec>;
struct Remote {
    device: Device,
    seen: Instant,
}
struct Connected {
    peer: u64,
    own: u32,
    remote: u32,
    data: bluest::Characteristic,
    limit: usize,
}
async fn connect(
    adapter: Adapter,
    device: Device,
    peer: u64,
    own: u32,
    hello: Vec<u8>,
) -> io::Result<Connected> {
    adapter
        .connect_device(&device)
        .await
        .map_err(io::Error::other)?;
    let service = device
        .discover_services_with_uuid(GAME)
        .await
        .map_err(io::Error::other)?
        .into_iter()
        .next()
        .ok_or(io::ErrorKind::NotFound)?;
    let attributes = service
        .discover_characteristics()
        .await
        .map_err(io::Error::other)?;
    let find = |uuid| {
        attributes
            .iter()
            .find(|c| c.uuid() == uuid)
            .cloned()
            .ok_or(io::ErrorKind::NotFound)
    };
    find(OPEN)?.write(&hello).await.map_err(io::Error::other)?;
    let status = find(STATUS)?.read().await.map_err(io::Error::other)?;
    let remote = u32::from_le_bytes(status.try_into().map_err(|_| io::ErrorKind::InvalidData)?);
    let data = find(DATA)?;
    let limit = data
        .max_write_len_async()
        .await
        .unwrap_or(20)
        .clamp(20, 512);
    Ok(Connected {
        peer,
        own,
        remote,
        data,
        limit,
    })
}
async fn disconnected(adapter: Adapter, device: Device) -> io::Result<bool> {
    let mut events = adapter
        .device_connection_events(&device)
        .await
        .map_err(io::Error::other)?;
    if !device.is_connected().await {
        return Ok(true);
    }
    while let Some(event) = events.next().await {
        if event == bluest::ConnectionEvent::Disconnected {
            return Ok(true);
        }
    }
    Ok(true)
}
fn discover(
    driver: &Driver,
    protocol: u8,
    seen: AdvertisingDevice,
    remotes: &mut BTreeMap<u64, Remote>,
) {
    let beacon = seen
        .adv_data
        .service_data
        .get(&GAME)
        .and_then(|b| Beacon::decode(b, GAME, protocol).ok())
        .or_else(|| {
            seen.adv_data
                .local_name
                .as_deref()
                .and_then(|n| Beacon::from_name(n, protocol).ok())
        });
    let Some(beacon) = beacon else {
        return;
    };
    if beacon.id == driver.id
        || (!remotes.contains_key(&beacon.id) && remotes.len() >= MAX_DISCOVERED)
    {
        return;
    }
    if beacon.listed {
        driver.publish(Event::Found {
            peer: beacon.id,
            properties: beacon.properties(seen.adv_data.local_name),
        });
    } else {
        driver.publish(Event::Lost(beacon.id));
    }
    remotes.insert(
        beacon.id,
        Remote {
            device: seen.device,
            seen: Instant::now(),
        },
    );
}
#[allow(
    clippy::too_many_lines,
    reason = "The native owner drives setup, ATT replies and byte streams concurrently in one bounded event loop"
)]
pub(super) async fn run(driver: &Driver, protocol: u8) -> io::Result<()> {
    let adapter = Adapter::default().await.map_err(io::Error::other)?;
    wire::bounded(async { adapter.wait_available().await.map_err(io::Error::other) }).await?;
    let mut server = server::Server::new().await?;
    // Windows delivers the scan response separately. Filtering by UUID
    // can discard the Linux host's name packet carrying the hotspot flag.
    // discover() still validates the game beacon and protocol.
    #[cfg(target_os = "windows")]
    let services = [];
    #[cfg(not(target_os = "windows"))]
    let services = [GAME];
    let mut scan: Option<LocalBoxStream<'_, AdvertisingDevice>> = None;
    let mut remotes = BTreeMap::<u64, Remote>::new();
    let mut sessions = session::Sessions::new(driver.id, protocol);
    let mut links = Links::default();
    let mut pending = BTreeSet::new();
    let mut connecting =
        FuturesUnordered::<LocalBoxFuture<'static, (u64, u32, io::Result<Connected>)>>::new();
    let mut handshakes = FuturesUnordered::<
        LocalBoxFuture<'static, (u64, u32, u32, io::Result<wire::Opened<Wire>>)>,
    >::new();
    let mut watches = BTreeMap::<u64, AbortHandle>::new();
    let mut losses =
        FuturesUnordered::<LocalBoxFuture<'static, (u64, u32, u32, io::Result<bool>)>>::new();
    let mut deadlines = BTreeMap::<u64, Instant>::new();
    let mut timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
    loop {
        enum Next {
            Command(Command),
            Found(AdvertisingDevice),
            Request(session::Request),
            Connected(u64, u32, io::Result<Connected>),
            Handshake(u64, u32, u32, io::Result<wire::Opened<Wire>>),
            Event(Event),
            Lost(u64, u32, u32, io::Result<bool>),
            Expire,
            Stop,
        }
        let next = {
            let sighting = async {
                if let Some(scan) = &mut scan {
                    scan.next().await
                } else {
                    futures::future::pending().await
                }
            }
            .fuse();
            let connected = async {
                if connecting.is_empty() {
                    futures::future::pending().await
                } else {
                    connecting.next().await.unwrap()
                }
            }
            .fuse();
            let handshake = async {
                if handshakes.is_empty() {
                    futures::future::pending().await
                } else {
                    handshakes.next().await.unwrap()
                }
            }
            .fuse();
            let lost = async {
                if losses.is_empty() {
                    futures::future::pending().await
                } else {
                    losses.next().await.unwrap()
                }
            }
            .fuse();
            futures::pin_mut!(sighting, connected, handshake, lost);
            futures::select! {
                c = driver.commands.recv().fuse() => c.map_or(Next::Stop, Next::Command),
                seen = sighting => seen.map_or(Next::Stop, Next::Found),
                request = server.next().fuse() => request.map_or(Next::Stop, Next::Request),
                c = connected => Next::Connected(c.0, c.1,c.2),
                h = handshake => Next::Handshake(h.0,h.1,h.2,h.3),
                e = links.next().fuse() => Next::Event(e),
                l = lost => Next::Lost(l.0,l.1,l.2,l.3),
                () = timer.as_mut().fuse() => Next::Expire,
            }
        };
        match next {
            Next::Stop => return Ok(()),
            Next::Command(Command::Browse(true)) if scan.is_none() => {
                scan = Some(
                    adapter
                        .scan(&services)
                        .await
                        .map_err(io::Error::other)?
                        .boxed_local(),
                );
            }
            Next::Command(Command::Browse(false)) => scan = None,
            Next::Command(Command::Browse(true)) => {}
            Next::Command(Command::Advertise(props)) => {
                let announcement = props.map(|props| {
                    let room = Advertisement::from_properties(&props, protocol).ok();
                    (
                        Beacon {
                            id: driver.id,
                            protocol,
                            listed: room.is_some(),
                            racing: room.as_ref().is_some_and(|r| r.racing),
                            players: room.as_ref().map_or(1, |r| r.players),
                            capacity: room.as_ref().map_or(8, |r| r.capacity),
                            bootstrap: props.get("bootstrap").is_some_and(|b| b == "1"),
                        },
                        room.map_or_else(String::new, |r| r.title),
                    )
                });
                server.advertise(announcement).await?;
            }
            Next::Command(Command::Invite(id)) => {
                if !links.contains(id) {
                    sessions.ensure(id)?;
                    deadlines
                        .entry(id)
                        .or_insert(Instant::now() + Duration::from_secs(10));
                }
            }
            Next::Command(Command::Send {
                peer,
                bytes,
                reliable,
            }) => links.send(driver, peer, bytes, reliable)?,
            Next::Command(Command::Disconnect) => {
                links.clear(driver);
                sessions.clear();
                for (_, watch) in std::mem::take(&mut watches) {
                    watch.abort();
                }
                losses.clear();
                pending.clear();
                deadlines.clear();
                connecting.clear();
                handshakes.clear();
            }
            Next::Found(seen) => discover(driver, protocol, seen, &mut remotes),
            Next::Request(request) => {
                if let Some((id, reset)) = request.handle(&mut sessions) {
                    if reset {
                        links.remove(driver, id);
                    }
                    deadlines
                        .entry(id)
                        .or_insert(Instant::now() + Duration::from_secs(10));
                }
            }
            Next::Connected(id, stamp, result) => {
                if sessions.peers.get(&id).is_none_or(|p| p.own != stamp) {
                    continue;
                }
                pending.remove(&id);
                if let Ok(Connected {
                    peer,
                    own,
                    remote,
                    data,
                    limit,
                }) = result
                {
                    if sessions
                        .peers
                        .get(&peer)
                        .is_none_or(|p| p.own != own || p.remote.is_some_and(|r| r != remote))
                    {
                        continue;
                    }
                    let io = sessions.pipe(
                        peer,
                        own,
                        remote,
                        limit,
                        Box::new(move |bytes| {
                            let data = data.clone();
                            async move { data.write(&bytes).await.map_err(io::Error::other) }
                                .boxed_local()
                        }),
                    );
                    match io {
                        Ok(Some(io)) => {
                            let own_id = driver.id;
                            handshakes.push(
                                async move {
                                    (
                                        peer,
                                        own,
                                        remote,
                                        wire::bounded(wire::handshake(
                                            Framed::new(io.compat(), wire::codec()),
                                            own_id,
                                            protocol,
                                            Some(peer),
                                            own_id < peer,
                                        ))
                                        .await,
                                    )
                                }
                                .boxed_local(),
                            );
                        }
                        Ok(None) => {}
                        Err(_) => {
                            sessions.remove(peer);
                            driver.publish(Event::Disconnected(peer));
                        }
                    }
                } else {
                    sessions.remove(id);
                    deadlines.remove(&id);
                    driver.publish(Event::Disconnected(id));
                }
            }
            Next::Handshake(id, own, remote, result) => {
                if sessions
                    .peers
                    .get(&id)
                    .is_none_or(|p| p.own != own || p.remote.is_some_and(|r| r != remote))
                {
                    continue;
                }
                deadlines.remove(&id);
                if let Ok(opened) = result {
                    if let Some(old) = watches.remove(&id) {
                        old.abort();
                    }
                    if let Some(found) = remotes.get(&id) {
                        let (abort, registration) = AbortHandle::new_pair();
                        watches.insert(id, abort);
                        let adapter = adapter.clone();
                        let device = found.device.clone();
                        losses.push(
                            async move {
                                (
                                    id,
                                    own,
                                    remote,
                                    Abortable::new(disconnected(adapter, device), registration)
                                        .await
                                        .unwrap_or(Ok(false)),
                                )
                            }
                            .boxed_local(),
                        );
                    }
                    links.insert(driver, opened);
                } else {
                    sessions.remove(id);
                    driver.publish(Event::Disconnected(id));
                }
            }
            Next::Lost(id, own, remote, result) => {
                if matches!(result, Ok(true))
                    && sessions
                        .peers
                        .get(&id)
                        .is_some_and(|p| p.own == own && p.remote == Some(remote))
                {
                    links.remove(driver, id);
                    sessions.remove(id);
                    deadlines.remove(&id);
                    if let Some(watch) = watches.remove(&id) {
                        watch.abort();
                    }
                }
                if let Err(error) = result {
                    tracing::debug!(%error,"Bluetooth connection observation unavailable; acknowledged writes still detect failure");
                }
            }
            Next::Event(event) => {
                if let Event::Disconnected(id) = &event {
                    sessions.remove(*id);
                    deadlines.remove(id);
                    if let Some(watch) = watches.remove(id) {
                        watch.abort();
                    }
                }
                if !driver.publish(event) {
                    return Ok(());
                }
            }
            Next::Expire => {
                timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
                let expired: Vec<_> = deadlines
                    .iter()
                    .filter(|(_, t)| **t <= Instant::now())
                    .map(|(id, _)| *id)
                    .collect();
                for id in expired {
                    sessions.remove(id);
                    deadlines.remove(&id);
                    pending.remove(&id);
                    driver.publish(Event::Disconnected(id));
                }
                let lost: Vec<_> = remotes
                    .iter()
                    .filter(|(id, r)| {
                        !sessions.peers.contains_key(id)
                            && r.seen.elapsed() > Duration::from_secs(7)
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in lost {
                    remotes.remove(&id);
                    driver.publish(Event::Lost(id));
                }
            }
        }
        for (&id, peer) in &sessions.peers {
            if !links.contains(id)
                && peer.output_available()
                && !pending.contains(&id)
                && let Some(remote) = remotes.get(&id)
            {
                if connecting.len() >= MAX_PEERS * 2 {
                    break;
                }
                let adapter = adapter.clone();
                let device = remote.device.clone();
                let own = peer.own;
                let hello = sessions.opening(id)?;
                pending.insert(id);
                connecting.push(
                    async move {
                        (
                            id,
                            own,
                            wire::bounded(connect(adapter, device, id, own, hello)).await,
                        )
                    }
                    .boxed_local(),
                );
            }
        }
    }
}
