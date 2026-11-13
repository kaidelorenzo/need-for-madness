//! Classic Bluetooth RFCOMM using the supported `WinRT` client/server APIs.
//! This is a different bearer from Linux/Apple's LE credit-based L2CAP.
mod io;
use self::io::{Socket, SocketOwner};
use super::{
    Command, Driver, Event, MAX_DISCOVERED, MAX_PEERS,
    rfcomm::{self, MAX_SDP, Presence},
    streams::{self, Links, Opened},
};
use crate::direct::Advertisement;
use futures::{FutureExt, StreamExt, future::LocalBoxFuture, stream::FuturesUnordered};
use std::{
    collections::{BTreeMap, BTreeSet},
    io as stdio,
    time::{Duration, Instant},
};
use tokio_util::{
    codec::Framed,
    compat::{Compat, FuturesAsyncReadCompatExt},
};
use windows::{
    Devices::{
        Bluetooth::{
            BluetoothCacheMode, BluetoothDevice,
            Rfcomm::{RfcommDeviceService, RfcommServiceId, RfcommServiceProvider},
        },
        Enumeration::{
            DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
        },
    },
    Foundation::TypedEventHandler,
    Networking::Sockets::{
        SocketProtectionLevel, StreamSocket, StreamSocketListener,
        StreamSocketListenerConnectionReceivedEventArgs,
    },
    Storage::Streams::{DataReader, DataWriter},
    core::{GUID, HSTRING},
};
const SERVICE: GUID = GUID::from_u128(0x8dcc4080_dcee_4d2a_a84a_124e76dc602f);
const METADATA: u32 = 0xf001;
type Wire = Framed<Compat<Socket>, tokio_util::codec::LengthDelimitedCodec>;
enum Scan {
    Found(String),
    Lost(String),
    Overflow,
}
struct Browser {
    watcher: DeviceWatcher,
    added: i64,
    updated: i64,
    removed: i64,
}
impl Browser {
    fn new(sender: &async_channel::Sender<Scan>) -> stdio::Result<Self> {
        let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
            &HSTRING::from(
                "System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\"",
            ),
            None,
            DeviceInformationKind::AssociationEndpoint,
        )
        .map_err(stdio::Error::other)?;
        let added_events = sender.clone();
        let added = watcher
            .Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(
                move |_, device| {
                    if let Some(device) = device.as_ref() {
                        enqueue(&added_events, Scan::Found(device.Id()?.to_string()));
                    }
                    Ok(())
                },
            ))
            .map_err(stdio::Error::other)?;
        let updated_events = sender.clone();
        let updated = match watcher.Updated(&TypedEventHandler::<
            DeviceWatcher,
            DeviceInformationUpdate,
        >::new(move |_, device| {
            if let Some(device) = device.as_ref() {
                enqueue(&updated_events, Scan::Found(device.Id()?.to_string()));
            }
            Ok(())
        })) {
            Ok(t) => t,
            Err(e) => {
                let _ = watcher.RemoveAdded(added);
                return Err(stdio::Error::other(e));
            }
        };
        let removed_events = sender.clone();
        let removed = match watcher.Removed(&TypedEventHandler::<
            DeviceWatcher,
            DeviceInformationUpdate,
        >::new(move |_, device| {
            if let Some(device) = device.as_ref() {
                enqueue(&removed_events, Scan::Lost(device.Id()?.to_string()));
            }
            Ok(())
        })) {
            Ok(t) => t,
            Err(e) => {
                let _ = watcher.RemoveAdded(added);
                let _ = watcher.RemoveUpdated(updated);
                return Err(stdio::Error::other(e));
            }
        };
        let browser = Self {
            watcher,
            added,
            updated,
            removed,
        };
        browser.watcher.Start().map_err(stdio::Error::other)?;
        Ok(browser)
    }
}
fn enqueue(sender: &async_channel::Sender<Scan>, event: Scan) {
    if sender.try_send(event).is_err() {
        let _ = sender.force_send(Scan::Overflow);
    }
}
impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
        let _ = self.watcher.RemoveAdded(self.added);
        let _ = self.watcher.RemoveUpdated(self.updated);
        let _ = self.watcher.RemoveRemoved(self.removed);
    }
}
struct Advertiser {
    provider: RfcommServiceProvider,
    listener: StreamSocketListener,
    token: i64,
}
impl Advertiser {
    async fn new(sockets: async_channel::Sender<SocketOwner>) -> stdio::Result<Self> {
        let provider = RfcommServiceProvider::CreateAsync(
            &RfcommServiceId::FromUuid(SERVICE).map_err(stdio::Error::other)?,
        )
        .map_err(stdio::Error::other)?
        .await
        .map_err(stdio::Error::other)?;
        let listener = StreamSocketListener::new().map_err(stdio::Error::other)?;
        let token = listener
            .ConnectionReceived(&TypedEventHandler::<
                StreamSocketListener,
                StreamSocketListenerConnectionReceivedEventArgs,
            >::new(move |_, args| {
                if let Some(args) = args.as_ref() {
                    let socket = args.Socket()?;
                    if let Err(error) = sockets.try_send(SocketOwner(socket)) {
                        drop(error);
                    }
                }
                Ok(())
            }))
            .map_err(stdio::Error::other)?;
        let owner = Self {
            provider,
            listener,
            token,
        };
        owner
            .listener
            .BindServiceNameWithProtectionLevelAsync(
                &owner
                    .provider
                    .ServiceId()
                    .map_err(stdio::Error::other)?
                    .AsString()
                    .map_err(stdio::Error::other)?,
                SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication,
            )
            .map_err(stdio::Error::other)?
            .await
            .map_err(stdio::Error::other)?;
        Ok(owner)
    }
    fn advertise(&self, presence: Option<&Presence>) -> stdio::Result<()> {
        self.provider
            .StopAdvertising()
            .map_err(stdio::Error::other)?;
        if let Some(presence) = presence {
            let writer = DataWriter::new().map_err(stdio::Error::other)?;
            writer
                .WriteBytes(&presence.encode()?)
                .map_err(stdio::Error::other)?;
            self.provider
                .SdpRawAttributes()
                .map_err(stdio::Error::other)?
                .Insert(
                    METADATA,
                    &writer.DetachBuffer().map_err(stdio::Error::other)?,
                )
                .map_err(stdio::Error::other)?;
            self.provider
                .StartAdvertisingWithRadioDiscoverability(&self.listener, true)
                .map_err(stdio::Error::other)?;
        }
        Ok(())
    }
}
impl Drop for Advertiser {
    fn drop(&mut self) {
        let _ = self.provider.StopAdvertising();
        let _ = self.listener.RemoveConnectionReceived(self.token);
        let _ = self.listener.Close();
    }
}
struct Remote {
    service: RfcommDeviceService,
    device: String,
}
async fn inspect(
    device: String,
    protocol: u8,
) -> stdio::Result<(String, Presence, RfcommDeviceService)> {
    let native = BluetoothDevice::FromIdAsync(&HSTRING::from(&device))
        .map_err(stdio::Error::other)?
        .await
        .map_err(stdio::Error::other)?;
    let result = native
        .GetRfcommServicesForIdWithCacheModeAsync(
            &RfcommServiceId::FromUuid(SERVICE).map_err(stdio::Error::other)?,
            BluetoothCacheMode::Uncached,
        )
        .map_err(stdio::Error::other)?
        .await
        .map_err(stdio::Error::other)?;
    for service in result.Services().map_err(stdio::Error::other)? {
        let attributes = service
            .GetSdpRawAttributesWithCacheModeAsync(BluetoothCacheMode::Uncached)
            .map_err(stdio::Error::other)?
            .await
            .map_err(stdio::Error::other)?;
        let Ok(value) = attributes.Lookup(METADATA) else {
            continue;
        };
        let len = value.Length().map_err(stdio::Error::other)? as usize;
        if !(3..=MAX_SDP).contains(&len) {
            continue;
        }
        let reader = DataReader::FromBuffer(&value).map_err(stdio::Error::other)?;
        let mut bytes = vec![0; len];
        reader.ReadBytes(&mut bytes).map_err(stdio::Error::other)?;
        let Ok(presence) = Presence::decode(&bytes, protocol) else {
            continue;
        };
        return Ok((device, presence, service));
    }
    Err(stdio::ErrorKind::NotFound.into())
}
async fn open(
    service: RfcommDeviceService,
    id: u64,
    own: u64,
    protocol: u8,
) -> stdio::Result<Opened<Wire>> {
    let socket = SocketOwner(StreamSocket::new().map_err(stdio::Error::other)?);
    socket
        .0
        .ConnectWithProtectionLevelAsync(
            &service.ConnectionHostName().map_err(stdio::Error::other)?,
            &service
                .ConnectionServiceName()
                .map_err(stdio::Error::other)?,
            SocketProtectionLevel::BluetoothEncryptionAllowNullAuthentication,
        )
        .map_err(stdio::Error::other)?
        .await
        .map_err(stdio::Error::other)?;
    let io = Socket::new(socket)?;
    streams::handshake(
        Framed::new(io.compat(), streams::codec()),
        own,
        protocol,
        Some(id),
        true,
    )
    .await
}
#[allow(
    clippy::too_many_lines,
    reason = "One bounded native-owner event loop keeps cancellation and ownership explicit"
)]
pub(super) async fn run(driver: &Driver, protocol: u8) -> stdio::Result<()> {
    let (accepted, sockets) = async_channel::bounded(MAX_PEERS);
    let advertiser = streams::bounded(Advertiser::new(accepted)).await?;
    let (scans, found) = async_channel::bounded(128);
    let mut browser = None;
    let mut devices = BTreeMap::<String, Instant>::new();
    let mut pending_devices = BTreeSet::new();
    let mut remotes = BTreeMap::<u64, Remote>::new();
    let mut inspections = FuturesUnordered::<
        LocalBoxFuture<
            'static,
            (
                String,
                stdio::Result<(String, Presence, RfcommDeviceService)>,
            ),
        >,
    >::new();
    let mut openings = FuturesUnordered::<
        LocalBoxFuture<'static, (Option<u64>, stdio::Result<Opened<Wire>>)>,
    >::new();
    let mut pending = BTreeSet::new();
    let mut links = Links::default();
    let mut timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(2)));
    loop {
        enum Next {
            Command(Command),
            Scan(Scan),
            Socket(SocketOwner),
            Inspected(
                String,
                stdio::Result<(String, Presence, RfcommDeviceService)>,
            ),
            Opened(Option<u64>, stdio::Result<Opened<Wire>>),
            Event(Event),
            Refresh,
            Stop,
        }
        let next = {
            let inspected = async {
                if inspections.is_empty() {
                    futures::future::pending().await
                } else {
                    inspections.next().await.unwrap()
                }
            }
            .fuse();
            let opened = async {
                if openings.is_empty() {
                    futures::future::pending().await
                } else {
                    openings.next().await.unwrap()
                }
            }
            .fuse();
            futures::pin_mut!(inspected, opened);
            futures::select! {
                c = driver.commands.recv().fuse() => c.map_or(Next::Stop, Next::Command),
                s = sockets.recv().fuse() => s.map_or(Next::Stop, Next::Socket),
                s = found.recv().fuse() => s.map_or(Next::Stop, Next::Scan),
                i = inspected => Next::Inspected(i.0, i.1),
                o = opened => Next::Opened(o.0, o.1),
                e = links.next().fuse() => Next::Event(e),
                () = timer.as_mut().fuse() => Next::Refresh,
            }
        };
        match next {
            Next::Stop => return Ok(()),
            Next::Command(Command::Browse(true)) if browser.is_none() => {
                browser = Some(Browser::new(&scans)?);
            }
            Next::Command(Command::Browse(false)) => {
                browser = None;
                inspections.clear();
                pending_devices.clear();
            }
            Next::Command(Command::Advertise(props)) => advertiser.advertise(
                props
                    .as_ref()
                    .map(|props| Presence {
                        id: driver.id,
                        protocol,
                        room: Advertisement::from_properties(props, protocol).ok(),
                    })
                    .as_ref(),
            )?,
            Next::Command(Command::Invite(id))
                if !links.contains(id) && pending.len() + links.len() + 1 < MAX_PEERS =>
            {
                if let Some(remote) = remotes.get(&id)
                    && pending.insert(id)
                {
                    let service = remote.service.clone();
                    let own = driver.id;
                    openings.push(
                        async move {
                            (
                                Some(id),
                                streams::bounded(open(service, id, own, protocol)).await,
                            )
                        }
                        .boxed_local(),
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
            }) => links.send(driver, peer, bytes, reliable)?,
            Next::Command(Command::Disconnect) => {
                links.clear(driver);
                openings.clear();
                pending.clear();
            }
            Next::Socket(socket) => {
                if openings.len() >= MAX_PEERS * 2 {
                    drop(socket);
                    continue;
                }
                let own = driver.id;
                openings.push(
                    async move {
                        (
                            None,
                            streams::bounded(async {
                                streams::handshake(
                                    Framed::new(Socket::new(socket)?.compat(), streams::codec()),
                                    own,
                                    protocol,
                                    None,
                                    false,
                                )
                                .await
                            })
                            .await,
                        )
                    }
                    .boxed_local(),
                );
            }
            Next::Opened(id, result) => {
                if let Some(id) = id {
                    pending.remove(&id);
                }
                match result {
                    Ok(opened) => links.insert(driver, opened),
                    Err(_) => {
                        if let Some(id) = id {
                            driver.publish(Event::Disconnected(id));
                        }
                    }
                }
            }
            Next::Event(event) => {
                if !driver.publish(event) {
                    return Ok(());
                }
            }
            Next::Scan(Scan::Overflow) => {
                return Err(stdio::Error::other("Bluetooth discovery queue overflow"));
            }
            Next::Scan(Scan::Found(device)) => {
                if devices.len() < MAX_DISCOVERED {
                    devices.entry(device).or_insert(Instant::now());
                }
            }
            Next::Scan(Scan::Lost(device)) => {
                devices.remove(&device);
                let ids: Vec<_> = remotes
                    .iter()
                    .filter(|(_, r)| r.device == device)
                    .map(|(id, _)| *id)
                    .collect();
                for id in ids {
                    remotes.remove(&id);
                    driver.publish(Event::Lost(id));
                }
            }
            Next::Refresh => {
                timer = Box::pin(nfm_runtime::sleep(Duration::from_secs(2)));
                if browser.is_some() {
                    for device in rfcomm::due(
                        &devices,
                        &pending_devices,
                        4_usize.saturating_sub(inspections.len()),
                    ) {
                        devices.insert(device.clone(), Instant::now());
                        pending_devices.insert(device.clone());
                        inspections.push(
                            async move {
                                (
                                    device.clone(),
                                    streams::bounded(inspect(device, protocol)).await,
                                )
                            }
                            .boxed_local(),
                        );
                    }
                }
            }
            Next::Inspected(device, result) => {
                pending_devices.remove(&device);
                if !devices.contains_key(&device) {
                    continue;
                }
                if result.is_err() {
                    let ids: Vec<_> = remotes
                        .iter()
                        .filter(|(_, r)| r.device == device)
                        .map(|(id, _)| *id)
                        .collect();
                    for id in ids {
                        remotes.remove(&id);
                        driver.publish(Event::Lost(id));
                    }
                }
                if let Ok((device, presence, service)) = result {
                    if presence.id == driver.id
                        || (!remotes.contains_key(&presence.id) && remotes.len() >= MAX_DISCOVERED)
                    {
                        continue;
                    }
                    if let Some(room) = presence.room {
                        driver.publish(Event::Found {
                            peer: presence.id,
                            properties: room.properties(),
                        });
                    } else {
                        driver.publish(Event::Lost(presence.id));
                    }
                    remotes.insert(presence.id, Remote { service, device });
                }
            }
        }
    }
}
