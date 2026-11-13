//! `CoreBluetooth` BLE discovery and encrypted LE credit-based L2CAP streams.
//! Shares the beacon, handshake and message format with Linux, without Wi-Fi.
mod io;
use self::io::Socket;
use super::{
    Command, Driver, Event, MAX_DISCOVERED, MAX_PEERS,
    beacon::{Beacon, GAME},
    streams::{self, Links, Opened},
};
use crate::direct::Advertisement;
use corebluetooth::{
    AdvertisementData, BluetoothUuid, CentralManager, CentralManagerState, Peripheral,
    PeripheralManager, PeripheralManagerState, ScanOptions,
    async_api::{
        CentralManagerEvent, CentralManagerEventStream, PeripheralEvent, PeripheralEventStream,
        PeripheralManagerEvent, PeripheralManagerEventStream,
    },
};
use futures::{FutureExt, StreamExt, future::LocalBoxFuture, stream::FuturesUnordered};
use std::{
    collections::BTreeMap,
    io as stdio,
    time::{Duration, Instant},
};
use tokio_util::{
    codec::Framed,
    compat::{Compat, FuturesAsyncReadCompatExt},
};
type Wire = Framed<Compat<Socket>, tokio_util::codec::LengthDelimitedCodec>;
struct Remote {
    device: Peripheral,
    beacon: Beacon,
    seen: Instant,
}
struct Pending {
    device: Peripheral,
    events: PeripheralEventStream,
    deadline: Instant,
}
struct Owner {
    central: CentralManager,
    peripheral: PeripheralManager,
    remotes: BTreeMap<u64, Remote>,
    pending: BTreeMap<u64, Pending>,
    psm: Option<u16>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.central.stop_scan();
        self.peripheral.stop_advertising();
        if let Some(psm) = self.psm {
            let _ = self.peripheral.unpublish_l2cap_channel(psm);
        }
        for remote in self.remotes.values() {
            self.central.cancel_peripheral_connection(&remote.device);
        }
    }
}
async fn ready(
    owner: &Owner,
    central: &CentralManagerEventStream,
    peripheral: &PeripheralManagerEventStream,
) -> stdio::Result<()> {
    loop {
        let c = owner.central.state();
        let p = owner.peripheral.state();
        if c == CentralManagerState::PoweredOn && p == PeripheralManagerState::PoweredOn {
            return Ok(());
        }
        if matches!(
            c,
            CentralManagerState::Unsupported
                | CentralManagerState::Unauthorized
                | CentralManagerState::PoweredOff
        ) || matches!(
            p,
            PeripheralManagerState::Unsupported
                | PeripheralManagerState::Unauthorized
                | PeripheralManagerState::PoweredOff
        ) {
            return Err(stdio::Error::other(format!(
                "Bluetooth is unavailable or permission was denied ({c:?}, {p:?})"
            )));
        }
        futures::select! { _ = central.next().fuse() => {}, _ = peripheral.next().fuse() => {} }
    }
}
fn discovered(
    owner: &mut Owner,
    driver: &Driver,
    protocol: u8,
    device: Peripheral,
    data: &AdvertisementData,
) {
    let beacon = data
        .local_name()
        .and_then(|name| Beacon::from_name(name, protocol).ok());
    let Some(beacon) = beacon else {
        return;
    };
    if beacon.bootstrap
        || beacon.id == driver.id
        || (!owner.remotes.contains_key(&beacon.id) && owner.remotes.len() >= MAX_DISCOVERED)
    {
        return;
    }
    let id = beacon.id;
    if beacon.listed {
        driver.publish(Event::Found {
            peer: id,
            properties: beacon.properties(data.local_name().map(str::to_owned)),
        });
    } else {
        driver.publish(Event::Lost(id));
    }
    owner.remotes.insert(
        id,
        Remote {
            device,
            beacon,
            seen: Instant::now(),
        },
    );
}
#[allow(
    clippy::too_many_lines,
    reason = "One native owner keeps all non-Send framework objects and cancellation together"
)]
pub(super) async fn run(driver: &Driver, protocol: u8) -> stdio::Result<()> {
    let mut owner = Owner {
        central: CentralManager::new().map_err(stdio::Error::other)?,
        peripheral: PeripheralManager::new().map_err(stdio::Error::other)?,
        remotes: BTreeMap::new(),
        pending: BTreeMap::new(),
        psm: None,
    };
    let central = CentralManagerEventStream::subscribe(&owner.central, 128);
    let peripheral = PeripheralManagerEventStream::subscribe(&owner.peripheral, 32);
    streams::bounded(ready(&owner, &central, &peripheral)).await?;
    owner
        .peripheral
        .publish_l2cap_channel(true)
        .map_err(stdio::Error::other)?;
    let psm = streams::bounded(async {
        loop {
            if let Some(PeripheralManagerEvent::DidPublishL2capChannel { psm, error }) =
                peripheral.next().await
            {
                if let Some(error) = error {
                    return Err(stdio::Error::other(format!(
                        "Cannot publish Bluetooth channel: {error:?}"
                    )));
                }
                return Ok(psm);
            }
        }
    })
    .await?;
    owner.psm = Some(psm);
    if !(0x80..=0xff).contains(&psm) {
        return Err(stdio::Error::other(
            "CoreBluetooth allocated an unsupported LE PSM",
        ));
    }
    let mut links = Links::default();
    let mut openings = FuturesUnordered::<
        LocalBoxFuture<'static, (Option<u64>, stdio::Result<Opened<Wire>>)>,
    >::new();
    let mut timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
    loop {
        enum Next {
            Command(Command),
            Central(CentralManagerEvent),
            Peripheral(PeripheralManagerEvent),
            Peer(u64, PeripheralEvent),
            Opened(Option<u64>, stdio::Result<Opened<Wire>>),
            Event(Event),
            Expire,
            Stop,
        }
        let next = {
            let peer = async {
                let mut events = owner
                    .pending
                    .iter()
                    .map(|(id, p)| async move { (*id, p.events.next().await) }.boxed_local())
                    .collect::<FuturesUnordered<_>>();
                loop {
                    if events.is_empty() {
                        futures::future::pending::<()>().await;
                    }
                    if let Some((id, Some(event))) = events.next().await {
                        return (id, event);
                    }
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
            futures::pin_mut!(peer, opening);
            futures::select! {
                c = driver.commands.recv().fuse() => c.map_or(Next::Stop, Next::Command),
                c = central.next().fuse() => c.map_or(Next::Stop, Next::Central),
                p = peripheral.next().fuse() => p.map_or(Next::Stop, Next::Peripheral),
                p = peer => Next::Peer(p.0, p.1),
                o = opening => Next::Opened(o.0, o.1),
                e = links.next().fuse() => Next::Event(e),
                () = timer.as_mut().fuse() => Next::Expire,
            }
        };
        match next {
            Next::Stop => return Ok(()),
            Next::Command(Command::Browse(true)) => owner
                .central
                .scan_for_peripherals(
                    Some(&[&GAME.to_string()]),
                    ScanOptions::new().with_allow_duplicates(true),
                )
                .map_err(stdio::Error::other)?,
            Next::Command(Command::Browse(false)) => owner.central.stop_scan(),
            Next::Command(Command::Advertise(props)) => {
                owner.peripheral.stop_advertising();
                if let Some(props) = props {
                    let info = Advertisement::from_properties(&props, protocol).ok();
                    let beacon = Beacon {
                        id: driver.id,
                        psm,
                        protocol,
                        listed: info.is_some(),
                        racing: info.as_ref().is_some_and(|i| i.racing),
                        players: info.as_ref().map_or(1, |i| i.players),
                        capacity: info.as_ref().map_or(8, |i| i.capacity),
                        bootstrap: false,
                    };
                    owner
                        .peripheral
                        .start_advertising(
                            &AdvertisementData::new()
                                .with_service_uuid(
                                    BluetoothUuid::from_string(&GAME.to_string())
                                        .map_err(stdio::Error::other)?,
                                )
                                .with_local_name(
                                    beacon
                                        .local_name(info.as_ref().map_or("", |i| i.title.as_str())),
                                ),
                        )
                        .map_err(stdio::Error::other)?;
                }
            }
            Next::Command(Command::Invite(id))
                if !links.contains(id)
                    && !owner.pending.contains_key(&id)
                    && links.len() + owner.pending.len() + openings.len() + 1 < MAX_PEERS =>
            {
                if let Some(remote) = owner.remotes.get(&id) {
                    let events = PeripheralEventStream::subscribe(&remote.device, 16);
                    owner
                        .central
                        .connect(&remote.device)
                        .map_err(stdio::Error::other)?;
                    owner.pending.insert(
                        id,
                        Pending {
                            device: remote.device.clone(),
                            events,
                            deadline: Instant::now() + Duration::from_secs(10),
                        },
                    );
                } else {
                    driver.publish(Event::Disconnected(id));
                }
            }
            Next::Command(Command::Send {
                peer,
                bytes,
                reliable,
            }) => links.send(driver, peer, bytes, reliable)?,
            Next::Command(Command::Disconnect) => {
                links.clear(driver);
                openings.clear();
                owner.pending.clear();
                for remote in owner.remotes.values() {
                    owner.central.cancel_peripheral_connection(&remote.device);
                }
            }
            Next::Central(CentralManagerEvent::PeripheralDiscovered {
                peripheral,
                advertisement_data,
                ..
            }) => discovered(
                &mut owner,
                driver,
                protocol,
                peripheral,
                &advertisement_data,
            ),
            Next::Central(CentralManagerEvent::PeripheralConnected { peripheral }) => {
                if let Some((id, pending)) = owner
                    .pending
                    .iter()
                    .find(|(_, p)| p.device.identifier() == peripheral.identifier())
                    && let Some(remote) = owner.remotes.get(id)
                {
                    pending
                        .device
                        .open_l2cap_channel(remote.beacon.psm)
                        .map_err(stdio::Error::other)?;
                }
            }
            Next::Central(
                CentralManagerEvent::PeripheralFailedToConnect { peripheral, .. }
                | CentralManagerEvent::PeripheralDisconnected { peripheral, .. },
            ) => {
                let ids: Vec<_> = owner
                    .remotes
                    .iter()
                    .filter(|(_, r)| r.device.identifier() == peripheral.identifier())
                    .map(|(id, _)| *id)
                    .collect();
                for id in ids {
                    owner.pending.remove(&id);
                    links.remove(driver, id);
                }
            }
            Next::Central(CentralManagerEvent::StateChanged { state, .. })
                if state != CentralManagerState::PoweredOn =>
            {
                return Err(stdio::Error::other("Bluetooth radio became unavailable"));
            }
            Next::Peer(id, PeripheralEvent::DidOpenL2capChannel { channel, error }) => {
                owner.pending.remove(&id);
                if error.is_some() || channel.is_none() {
                    driver.publish(Event::Disconnected(id));
                    continue;
                }
                let channel = channel.unwrap();
                let own = driver.id;
                openings.push(
                    async move {
                        (
                            Some(id),
                            streams::bounded(streams::handshake(
                                Framed::new(Socket::new(channel).compat(), streams::codec()),
                                own,
                                protocol,
                                Some(id),
                                true,
                            ))
                            .await,
                        )
                    }
                    .boxed_local(),
                );
            }
            Next::Peripheral(PeripheralManagerEvent::DidOpenL2capChannel {
                channel: Some(channel),
                error: None,
            }) => {
                if openings.len() + owner.pending.len() >= MAX_PEERS * 2 {
                    continue;
                }
                let own = driver.id;
                openings.push(
                    async move {
                        (
                            None,
                            streams::bounded(streams::handshake(
                                Framed::new(Socket::new(channel).compat(), streams::codec()),
                                own,
                                protocol,
                                None,
                                false,
                            ))
                            .await,
                        )
                    }
                    .boxed_local(),
                );
            }
            Next::Peripheral(PeripheralManagerEvent::DidStartAdvertising {
                error: Some(error),
            }) => {
                return Err(stdio::Error::other(format!(
                    "Bluetooth advertising failed: {error:?}"
                )));
            }
            Next::Peripheral(PeripheralManagerEvent::StateChanged { state, .. })
                if state != PeripheralManagerState::PoweredOn =>
            {
                return Err(stdio::Error::other("Bluetooth radio became unavailable"));
            }
            Next::Opened(id, result) => match result {
                Ok(opened) => links.insert(driver, opened),
                Err(_) => {
                    if let Some(id) = id {
                        driver.publish(Event::Disconnected(id));
                    }
                }
            },
            Next::Event(event) => {
                if !driver.publish(event) {
                    return Ok(());
                }
            }
            Next::Expire => {
                timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(1)));
                let expired: Vec<_> = owner
                    .pending
                    .iter()
                    .filter(|(_, p)| p.deadline <= Instant::now())
                    .map(|(id, _)| *id)
                    .collect();
                for id in expired {
                    if let Some(p) = owner.pending.remove(&id) {
                        owner.central.cancel_peripheral_connection(&p.device);
                    }
                    driver.publish(Event::Disconnected(id));
                }
                let stale: Vec<_> = owner
                    .remotes
                    .iter()
                    .filter(|(id, r)| {
                        !links.contains(**id)
                            && !owner.pending.contains_key(id)
                            && r.seen.elapsed() > Duration::from_secs(7)
                    })
                    .map(|(id, _)| *id)
                    .collect();
                for id in stale {
                    owner.remotes.remove(&id);
                    driver.publish(Event::Lost(id));
                }
            }
            Next::Command(Command::Invite(_))
            | Next::Central(_)
            | Next::Peripheral(_)
            | Next::Peer(_, _) => {}
        }
    }
}
