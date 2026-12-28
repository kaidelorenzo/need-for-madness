//! One BLE GATT protocol on all platforms. Both directions use standard ATT write
//! responses, avoiding a second notification/retransmission protocol. Each node
//! provides a server and opens a client to its peer; the game sees one duplex stream.
mod discovery;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::Writer;
#[cfg(not(target_os = "linux"))]
type Writer = Characteristic;
pub(super) mod pairing;
mod server;
mod session;
#[cfg(target_os = "windows")]
mod windows_scan;
use super::{
    Command, Driver, Event, MAX_DISCOVERED, MAX_PEERS,
    beacon::{Beacon, GAME},
    streams::Links,
    wire,
};
use crate::direct::Advertisement;
#[cfg(target_os = "android")]
pub(super) mod android;
#[cfg(target_os = "android")]
use android::{Adapter, AdvertisingDevice, Characteristic, Device, Service};
#[cfg(not(target_os = "android"))]
use bluest::{Adapter, AdvertisingDevice, Characteristic, Device, Service};
use futures::{
    FutureExt, StreamExt,
    future::{AbortHandle, Abortable, LocalBoxFuture},
    stream::{FuturesUnordered, LocalBoxStream},
};
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};
use tokio_util::{codec::Framed, compat::FuturesAsyncReadCompatExt};
use uuid::Uuid;
const OPEN: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead2);
const STATUS: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead3);
const DATA: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead4);
const PRESENCE: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead5);
// Allow time for pairing consent before the remote receives OPEN. Incoming
// requests and the wire handshake still have the usual ten-second limit.
pub const INVITE_TIMEOUT: Duration = Duration::from_secs(60);
type Wire =
    Framed<tokio_util::compat::Compat<session::Pipe>, tokio_util::codec::LengthDelimitedCodec>;
struct Remote {
    device: Device,
    seen: Instant,
}
struct Connected {
    bond: Option<pairing::TemporaryBond>,
    device: Device,
    peer: u64,
    own: u32,
    remote: u32,
    data: Writer,
    limit: usize,
}
async fn ensure_connected(adapter: &Adapter, device: &Device) -> io::Result<()> {
    if !device.is_connected().await {
        adapter
            .connect_device(device)
            .await
            .map_err(io::Error::other)?;
    }
    Ok(())
}
async fn game_service(adapter: &Adapter, device: &Device) -> io::Result<Service> {
    ensure_connected(adapter, device).await?;
    device
        .discover_services_with_uuid(GAME)
        .await
        .map_err(io::Error::other)?
        .into_iter()
        .next()
        .ok_or_else(|| io::Error::other("Bluetooth game service missing"))
}
async fn connect(
    adapter: Adapter,
    device: Device,
    (peer, own): (u64, u32),
    hello: Vec<u8>,
    remote_epoch: futures::channel::oneshot::Receiver<u32>,
    prompts: Option<pairing::PairingOptions>,
    stage: &std::cell::Cell<&'static str>,
) -> io::Result<Connected> {
    stage.set("connecting to the game service");
    #[cfg(target_os = "linux")]
    let (open, data) = {
        ensure_connected(&adapter, &device).await?;
        stage.set("discovering game characteristics");
        linux::writers(&device).await?
    };
    #[cfg(not(target_os = "linux"))]
    let (open, data) = {
        let service = game_service(&adapter, &device).await?;
        stage.set("discovering game characteristics");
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
        (find(OPEN)?, find(DATA)?)
    };
    let bond = pairing::open(
        if cfg!(any(target_os = "linux", target_os = "windows")) {
            pairing::Timing::BeforeWrite
        } else {
            pairing::Timing::OnRejection
        },
        prompts,
        || {
            stage.set("sending encrypted OPEN");
            open.write(&hello)
        },
        |options| {
            stage.set("pairing with the selected host");
            pairing::pair(&device, options)
        },
    )
    .await?;
    // Both directions already send OPEN. A separate STATUS read can fail on
    // Windows even after the encrypted write was acknowledged.
    tracing::info!("Peer acknowledged encrypted Bluetooth OPEN");
    stage.set("waiting for the peer's encrypted OPEN");
    let remote = remote_epoch
        .await
        .map_err(|_| io::ErrorKind::ConnectionAborted)?;
    stage.set("reading the maximum write length");
    let limit = data
        .max_write_len_async()
        .await
        .unwrap_or(20)
        .clamp(20, 512);
    Ok(Connected {
        bond,
        device,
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

#[cfg_attr(
    target_os = "windows",
    allow(
        clippy::unused_async,
        reason = "WinRT starts synchronously while the other platforms await scan setup"
    )
)]
async fn start_scan(adapter: &Adapter) -> io::Result<LocalBoxStream<'_, AdvertisingDevice>> {
    #[cfg(target_os = "windows")]
    let stream = windows_scan::scan(adapter).map_err(io::Error::other)?;
    #[cfg(not(target_os = "windows"))]
    let stream = adapter
        .scan(&[])
        .await
        .map_err(|e| io::Error::other(format!("starting LE scan: {e}")))?;
    #[cfg(target_os = "linux")]
    let stream = futures::stream::select(stream, discovery::connected_games(adapter));
    Ok(stream.boxed_local())
}

fn discover(
    driver: &Driver,
    beacon: &Beacon,
    device: Device,
    name: Option<String>,
    remotes: &mut BTreeMap<u64, Remote>,
) {
    if beacon.id == driver.id
        || (!remotes.contains_key(&beacon.id) && remotes.len() >= MAX_DISCOVERED)
    {
        return;
    }
    if beacon.listed {
        driver.publish(Event::Found {
            peer: beacon.id,
            properties: beacon.properties(name),
        });
    } else {
        driver.publish(Event::Lost(beacon.id));
    }
    remotes.insert(
        beacon.id,
        Remote {
            device,
            seen: Instant::now(),
        },
    );
}
#[allow(
    clippy::too_many_lines,
    reason = "The native owner drives setup, ATT replies and byte streams concurrently in one bounded event loop"
)]
pub(super) async fn run(driver: &Driver, protocol: u8) -> io::Result<()> {
    let adapter = Adapter::default()
        .await
        .map_err(|e| io::Error::other(format!("opening adapter: {e}")))?;
    wire::bounded(async { adapter.wait_available().await.map_err(io::Error::other) })
        .await
        .map_err(|e| {
            io::Error::other(format!("waiting for adapter (check Bluetooth is on): {e}"))
        })?;
    let mut server = server::Server::new()
        .await
        .map_err(|e| io::Error::other(format!("starting GATT server: {e}")))?;
    #[cfg(target_os = "linux")]
    let mut pairing_window = None;
    // Service data and local-name scan responses need not carry a separate
    // service UUID list. Validate both formats in Beacon::from_scan.
    let mut scan: Option<LocalBoxStream<'_, AdvertisingDevice>> = None;
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let mut paused_for_host = false;
    let mut remotes = BTreeMap::<u64, Remote>::new();
    let mut probes = discovery::Probes::default();
    let mut sessions = session::Sessions::new(driver.id, protocol);
    let mut links = Links::default();
    let mut connecting = FuturesUnordered::<
        LocalBoxFuture<'static, Option<(u64, u32, io::Result<Connected>)>>,
    >::new();
    let mut handshakes = FuturesUnordered::<
        LocalBoxFuture<'static, (u64, u32, u32, io::Result<wire::Opened<Wire>>)>,
    >::new();
    let mut watches = BTreeMap::<u64, AbortHandle>::new();
    let mut losses =
        FuturesUnordered::<LocalBoxFuture<'static, (u64, u32, u32, io::Result<bool>)>>::new();
    let mut deadlines = BTreeMap::<u64, Instant>::new();
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let mut host_pairings = None;
    let mut pairing_ui = None;
    let mut timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
    loop {
        enum Next {
            Command(Command),
            Found(AdvertisingDevice),
            Presence(Option<(Beacon, Device)>),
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
                presence = probes.next().fuse() => Next::Presence(presence),
                request = server.next().fuse() => request.map_or(Next::Stop, Next::Request),
                c = connected => match c { Some((id, own, result)) => Next::Connected(id, own, result), None => continue },
                h = handshake => Next::Handshake(h.0,h.1,h.2,h.3),
                e = links.next().fuse() => Next::Event(e),
                l = lost => Next::Lost(l.0,l.1,l.2,l.3),
                () = timer.as_mut().fuse() => Next::Expire,
            }
        };
        match next {
            Next::Stop => return Ok(()),
            Next::Command(Command::Browse(true)) if scan.is_none() => {
                scan = Some(start_scan(&adapter).await?);
            }
            Next::Command(Command::Browse(false)) => {
                #[cfg(any(target_os = "linux", target_os = "windows"))]
                {
                    paused_for_host = false;
                }
                scan = None;
                probes = discovery::Probes::default();
            }
            Next::Command(Command::Browse(true)) | Next::Presence(None) => {}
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
                sessions.presence = announcement.as_ref().map(|(beacon, _)| beacon.encode());
                #[cfg(any(target_os = "linux", target_os = "windows"))]
                {
                    let listed = announcement.as_ref().is_some_and(|(b, _)| b.listed);
                    if !listed && paused_for_host {
                        server.advertise(None).await?;
                        scan = Some(start_scan(&adapter).await?);
                        paused_for_host = false;
                    }
                    let registration = server.advertise(announcement.clone()).await;
                    if let Err(error) = advertisement_result(listed, registration) {
                        if !can_retry_publication(error.kind()) || scan.take().is_none() {
                            return Err(error);
                        }
                        // Some controllers cannot scan and advertise together.
                        // Incoming OPENs identify guests by address or device ID.
                        tracing::warn!(%error, "Retrying Bluetooth advertising with scanning paused");
                        paused_for_host = true;
                        probes = discovery::Probes::default();
                        nfm_runtime::sleep(Duration::from_millis(150)).await;
                        server.advertise(announcement).await.map_err(|e| {
                            io::Error::other(format!(
                                "cannot advertise this game with scanning paused: {e}"
                            ))
                        })?;
                        tracing::info!("Bluetooth advertising started with scanning paused");
                    }
                    #[cfg(target_os = "linux")]
                    if !listed {
                        pairing_window = None;
                    } else if pairing_window.is_none() {
                        pairing_window = Some(server.host_pairing(driver.events.clone())?);
                    }
                }
                #[cfg(not(any(target_os = "linux", target_os = "windows")))]
                server
                    .advertise(announcement)
                    .await
                    .map_err(|e| io::Error::other(format!("updating LE advertisement: {e}")))?;
            }
            #[cfg(target_os = "linux")]
            Next::Command(Command::AllowPairing(allow)) => {
                if let Some(window) = &pairing_window
                    && let Err(error) = window.force_send(allow)
                    && error.into_inner().is_some_and(|tx| !tx.is_closed())
                {
                    return Err(io::Error::other("Bluetooth pairing monitor stopped"));
                }
            }
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Next::Command(Command::HostPairings { keep }) => {
                host_pairings = pairing::host_pairings(keep).await;
            }
            Next::Command(Command::PairOnJoin { peer, options }) => {
                pairing_ui = Some((peer, options));
            }
            Next::Command(Command::Invite(id)) => {
                if !links.contains(id) {
                    sessions.ensure(id)?;
                    deadlines
                        .entry(id)
                        .or_insert(Instant::now() + INVITE_TIMEOUT);
                }
            }
            Next::Command(Command::Send {
                peer,
                bytes,
                reliable,
            }) => links.send(driver, peer, bytes, reliable)?,
            Next::Command(Command::Disconnect) => {
                pairing_ui = None;
                links.clear(driver);
                sessions.clear();
                for (_, watch) in std::mem::take(&mut watches) {
                    watch.abort();
                }
                losses.clear();
                deadlines.clear();
                connecting.clear();
                handshakes.clear();
            }
            Next::Found(seen) => {
                if let Some(beacon) = Beacon::from_scan(&seen.adv_data, protocol) {
                    discover(
                        driver,
                        &beacon,
                        seen.device,
                        seen.adv_data.local_name,
                        &mut remotes,
                    );
                } else if discovery::needs_probe(&seen.adv_data) {
                    probes.start(&adapter, seen.device, protocol);
                }
            }
            Next::Presence(Some((beacon, device))) => {
                discover(driver, &beacon, device, None, &mut remotes);
            }
            Next::Request(request) => {
                if let Some((id, reset)) = request.handle(&mut sessions) {
                    tracing::info!(reset, "Received encrypted Bluetooth OPEN");
                    if reset {
                        links.remove(driver, id);
                        if let Some(watch) = watches.remove(&id) {
                            watch.abort();
                        }
                        deadlines.remove(&id);
                        #[cfg(any(target_os = "linux", target_os = "windows"))]
                        remotes.remove(&id);
                    }
                    if links.contains(id) {
                        continue;
                    }
                    deadlines
                        .entry(id)
                        .or_insert(Instant::now() + Duration::from_secs(10));
                }
            }
            Next::Connected(id, stamp, result) => {
                let Some(attempt) = sessions.peers.get_mut(&id).filter(|p| p.own == stamp) else {
                    continue;
                };
                attempt.pending = None;
                if let Ok(Connected {
                    bond,
                    device,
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
                    if remotes.contains_key(&peer) || remotes.len() < MAX_DISCOVERED {
                        remotes.insert(
                            peer,
                            Remote {
                                device,
                                seen: Instant::now(),
                            },
                        );
                    }
                    let io = sessions.pipe(
                        peer,
                        own,
                        remote,
                        limit,
                        Box::new(move |bytes| {
                            let _keep_paired = &bond;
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
                        Err(error) => {
                            sessions.remove(peer);
                            deadlines.remove(&peer);
                            failed(driver, peer, "stream setup", &error);
                        }
                    }
                } else if let Err(error) = result {
                    sessions.remove(id);
                    deadlines.remove(&id);
                    failed(driver, id, "connection", &error);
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
                    tracing::info!("Bluetooth stream handshake complete");
                    links.insert(driver, opened);
                } else if let Err(error) = result {
                    sessions.remove(id);
                    failed(driver, id, "handshake", &error);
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
                #[cfg(any(target_os = "linux", target_os = "windows"))]
                server.check_advertising(sessions.peers.is_empty()).await?;
                timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
                let expired: Vec<_> = deadlines
                    .iter()
                    .filter(|(id, t)| {
                        **t <= Instant::now()
                            && sessions.peers.get(*id).is_none_or(|p| p.pending.is_none())
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in expired {
                    sessions.remove(id);
                    deadlines.remove(&id);
                    failed(driver, id, "two-way setup", &io::ErrorKind::TimedOut.into());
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
        for (&id, peer) in &mut sessions.peers {
            if !links.contains(id)
                && peer.output_available()
                && peer.pending.is_none()
                && (remotes.contains_key(&id)
                    || (cfg!(any(
                        target_os = "linux",
                        target_os = "windows",
                        target_os = "android"
                    )) && peer.client.is_some()))
            {
                if connecting.len() >= MAX_PEERS * 2 {
                    break;
                }
                let adapter = adapter.clone();
                let device = remotes.get(&id).map(|remote| remote.device.clone());
                let client = peer.client.clone();
                // Time spent waiting for discovery counts toward the same deadline.
                let Some(deadline) = deadlines.get(&id).copied() else {
                    continue;
                };
                let own = peer.own;
                let hello = peer.opening(protocol, driver.id);
                let remote_epoch = peer.remote_epoch();
                let prompts = pairing_ui
                    .take_if(|(peer, _)| *peer == id && client.is_none())
                    .map(|(_, prompts)| prompts);
                #[cfg(any(target_os = "linux", target_os = "windows"))]
                let baseline = client.as_ref().and(host_pairings.clone());
                let (cancel, canceled) = futures::channel::oneshot::channel();
                peer.pending = Some(cancel);
                let setup = async move {
                    let stage = std::cell::Cell::new("resolving the Bluetooth peer");
                    (
                        id,
                        own,
                        wire::bounded_for(
                            deadline.saturating_duration_since(Instant::now()),
                            async {
                                let device =
                                    discovery::resolve(&adapter, device, client.as_deref()).await?;
                                // A validated encrypted OPEN identifies the guest even
                                // if our return connection later fails or times out.
                                #[cfg(any(target_os = "linux", target_os = "windows"))]
                                let guest = match baseline {
                                    Some(previous) => pairing::guest_bond(&previous, &device).await,
                                    None => None,
                                };
                                #[cfg(not(any(target_os = "linux", target_os = "windows")))]
                                let guest = None;
                                let mut connected = connect(
                                    adapter,
                                    device,
                                    (id, own),
                                    hello,
                                    remote_epoch,
                                    prompts,
                                    &stage,
                                )
                                .await?;
                                connected.bond = connected.bond.or(guest);
                                Ok(connected)
                            },
                        )
                        .await
                        .map_err(|error| {
                            io::Error::new(error.kind(), format!("{}: {error}", stage.get()))
                        }),
                    )
                };
                connecting.push(
                    async move {
                        futures::select_biased! {
                            _ = canceled.fuse() => None,
                            result = setup.fuse() => Some(result),
                        }
                    }
                    .boxed_local(),
                );
            }
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn can_retry_publication(kind: io::ErrorKind) -> bool {
    !matches!(
        kind,
        io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported | io::ErrorKind::NotConnected
    )
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn advertisement_result(listed: bool, result: io::Result<()>) -> io::Result<()> {
    if listed {
        return result;
    }
    // Linux and Windows hosts can open the return link from the incoming
    // writer. Preserve scanning and the GATT server even without a beacon.
    if let Err(error) = result {
        tracing::warn!(%error, "Browsing without a Bluetooth advertisement");
    }
    Ok(())
}

#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
#[test]
fn advertising_failure_only_blocks_publication_of_a_listed_game() {
    let rejected = || Err(io::Error::other("Failed to register advertisement"));
    assert!(advertisement_result(false, rejected()).is_ok());
    assert!(advertisement_result(true, rejected()).is_err());
    assert!(can_retry_publication(io::ErrorKind::ResourceBusy));
    assert!(!can_retry_publication(io::ErrorKind::PermissionDenied));
    assert!(!can_retry_publication(io::ErrorKind::Unsupported));
}

fn failed(driver: &Driver, peer: u64, stage: &str, error: &io::Error) {
    // An inbound invitation has no local join dialog to receive the error.
    tracing::warn!(stage, %error, "Bluetooth peer setup failed");
    driver.publish(Event::ConnectionFailed {
        peer,
        reason: format!("Bluetooth {stage} failed: {error}"),
    });
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a powered Bluetooth adapter and temporarily advertises an unlisted beacon"]
fn bluez_scans_while_updating_hidden_presence() {
    nfm_runtime::block_on(async {
        let adapter = Adapter::default().await.unwrap();
        let mut server = server::Server::new().await.unwrap();
        let _scan = adapter.scan(&[]).await.unwrap();
        let mut beacon = Beacon {
            id: 1,
            protocol: 0,
            listed: false,
            racing: false,
            players: 1,
            capacity: 8,
            bootstrap: false,
        };
        for players in [1, 2, 3] {
            beacon.players = players;
            server
                .advertise(Some((beacon.clone(), "Test game".into())))
                .await
                .unwrap();
        }
        server.advertise(None).await.unwrap();
    })
    .unwrap();
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a nearby listed Bluetooth host and NFM_TEST_PROTOCOL"]
fn bluez_finds_live_game() {
    let protocol = std::env::var("NFM_TEST_PROTOCOL").unwrap().parse().unwrap();
    let node = super::bluetooth(1, protocol).unwrap();
    node.commands.try_send(Command::Browse(true)).unwrap();
    nfm_runtime::block_on(wire::bounded_for(Duration::from_secs(18), async {
        loop {
            match node.events.recv().await.map_err(io::Error::other)? {
                Event::Found { properties, .. } => {
                    let room = Advertisement::from_properties(&properties, protocol)?;
                    assert!(room.players > 0);
                    return Ok(());
                }
                Event::Failed(error) => return Err(io::Error::other(error)),
                _ => {}
            }
        }
    }))
    .unwrap()
    .unwrap();
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires a nearby unpaired Bluetooth game. Declines before pairing"]
fn bluez_live_join_reaches_consent() {
    let protocol = std::env::var("NFM_TEST_PROTOCOL").unwrap().parse().unwrap();
    nfm_runtime::block_on(wire::bounded_for(Duration::from_secs(20), async {
        let adapter = Adapter::default().await.map_err(io::Error::other)?;
        let mut scan = start_scan(&adapter).await?;
        while let Some(seen) = scan.next().await {
            if !seen.adv_data.services.contains(&GAME) {
                continue;
            }
            let device = seen.device;
            let service = game_service(&adapter, &device).await?;
            let attrs = service
                .discover_characteristics()
                .await
                .map_err(io::Error::other)?;
            let presence = attrs
                .iter()
                .find(|c| c.uuid() == PRESENCE)
                .ok_or(io::ErrorKind::NotFound)?;
            let value = presence.read().await.map_err(io::Error::other)?;
            let beacon = Beacon::decode(&value, GAME, protocol)?;
            if !beacon.listed || device.is_paired().await.map_err(io::Error::other)? {
                continue;
            }
            let (prompts, requests) = async_channel::bounded(1);
            let stage = std::cell::Cell::new("test");
            let setup = connect(
                adapter.clone(),
                device,
                (beacon.id, 1),
                vec![],
                futures::channel::oneshot::channel().1,
                Some(pairing::PairingOptions {
                    prompts,
                    keep: true,
                }),
                &stage,
            );
            let decline = async {
                let request = requests.recv().await.unwrap();
                assert!(matches!(request.prompt, pairing::PairingPrompt::Confirm));
                drop(request);
            };
            let (result, ()) = futures::join!(setup, decline);
            assert!(result.err().unwrap().to_string().contains("canceled"));
            return Ok(());
        }
        Err(io::ErrorKind::NotFound.into())
    }))
    .unwrap()
    .unwrap();
}
