//! Android's GATT callbacks run on Binder threads. Poll bounded, per-operation
//! results on the radio owner, never on the render thread or inside a callback.
use super::{DATA, GAME, OPEN, PRESENCE, server::ATTRIBUTES, session::Request};
use crate::radio::beacon::Beacon;
use bluest::{
    AdvertisementData, ConnectionEvent,
    error::{AttError, ErrorKind},
};
use futures::{
    FutureExt, Stream, StreamExt, channel::oneshot, future::LocalBoxFuture,
    stream::FuturesUnordered,
};
use jni::{
    Env, JValue, JavaVM, jni_sig, jni_str,
    objects::{JByteArray, JObject},
    refs::Global,
};
use std::{
    io,
    sync::{
        OnceLock,
        atomic::{AtomicI64, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

static BRIDGE: OnceLock<(JavaVM, Global<JObject<'static>>)> = OnceLock::new();

#[allow(
    deprecated,
    reason = "jni 0.22 native_method still uses AtomicBool::fetch_update"
)]
const _: jni::NativeMethod = jni::native_method! {
    java_type = "org.needformadness.NearbyBluetooth",
    extern fn native_install() -> bool,
};

fn native_install(env: &mut Env<'_>, bridge: JObject<'_>) -> jni::errors::Result<bool> {
    Ok(install_android_bluetooth(env, &bridge).is_ok())
}

/// Install the application-scoped `NearbyBluetooth` object once, before opening Nearby.
/// # Errors
/// Returns an error if the JVM is unavailable or the bridge was already installed.
pub fn install_android_bluetooth(env: &Env<'_>, bridge: &JObject<'_>) -> io::Result<()> {
    if bridge.is_null() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let vm = env.get_java_vm().map_err(io::Error::other)?;
    let object = env.new_global_ref(bridge).map_err(io::Error::other)?;
    BRIDGE
        .set((vm, object))
        .map_err(|_| io::ErrorKind::AlreadyExists.into())
}

fn call(op: &str, address: &str, ticket: i64, value: &[u8]) -> io::Result<Option<Vec<u8>>> {
    let (vm, bridge) = BRIDGE
        .get()
        .ok_or_else(|| io::Error::other("Android Bluetooth bridge not installed"))?;
    vm.attach_current_thread(|env| -> jni::errors::Result<_> {
        let op = env.new_string(op)?;
        let address = env.new_string(address)?;
        let bytes = env.byte_array_from_slice(value)?;
        let result = env
            .call_method(
                bridge.as_obj(),
                jni_str!("exchange"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;J[B)[B"),
                &[
                    JValue::Object(&op),
                    JValue::Object(&address),
                    JValue::Long(ticket),
                    JValue::Object(&bytes),
                ],
            )?
            .l()?;
        if result.is_null() {
            return Ok(None);
        }
        let data = JByteArray::cast_local(env, result)?;
        env.convert_byte_array(data).map(Some)
    })
    .map_err(io::Error::other)
}

async fn pause(ms: u64) {
    nfm_runtime::sleep(Duration::from_millis(ms)).await;
}

struct Pending<'a>(&'a str, i64);
impl Drop for Pending<'_> {
    fn drop(&mut self) {
        if self.1 != 0 {
            let _ = call("cancel", self.0, self.1, &[]);
        }
    }
}

#[derive(Clone)]
pub(super) struct Device(pub String);
impl Device {
    pub fn id(&self) -> String {
        self.0.clone()
    }
    async fn operation(&self, op: &str, value: &[u8]) -> bluest::Result<Vec<u8>> {
        static NEXT: AtomicI64 = AtomicI64::new(1);
        let mut pending = Pending(&self.0, NEXT.fetch_add(1, Ordering::Relaxed));
        loop {
            if let Some(packet) =
                call(op, &self.0, pending.1, value).map_err(|_| ErrorKind::ConnectionFailed)?
            {
                pending.1 = 0;
                return match packet.split_first() {
                    Some((&0, bytes)) => Ok(bytes.to_vec()),
                    Some((&code @ (5 | 15), _)) => {
                        Err(ErrorKind::Protocol(AttError::from(code)).into())
                    }
                    _ => Err(ErrorKind::ConnectionFailed.into()),
                };
            }
            pause(if op == "bond" { 100 } else { 2 }).await;
        }
    }
    pub async fn bond(&self) -> io::Result<()> {
        self.operation("bond", &[]).await.map(|_| ()).map_err(|_| {
            io::Error::other("Android pairing declined or unavailable. Check Bluetooth settings.")
        })
    }
    pub async fn is_connected(&self) -> bool {
        matches!(call("connected",&self.0,0,&[]), Ok(Some(v)) if v == [1])
    }
    pub async fn discover_services_with_uuid(&self, uuid: Uuid) -> io::Result<Vec<Service>> {
        // The connect operation waits for onServicesDiscovered and checks the UUID.
        Ok((uuid == GAME)
            .then(|| Service(self.clone()))
            .into_iter()
            .collect())
    }
}

pub(super) struct Service(Device);
impl Service {
    pub async fn discover_characteristics(&self) -> io::Result<Vec<Characteristic>> {
        Ok(ATTRIBUTES
            .iter()
            .map(|(uuid, _)| Characteristic(self.0.clone(), *uuid))
            .collect())
    }
    pub async fn discover_characteristics_with_uuid(
        &self,
        uuid: Uuid,
    ) -> io::Result<Vec<Characteristic>> {
        Ok(self
            .discover_characteristics()
            .await?
            .into_iter()
            .filter(|c| c.1 == uuid)
            .collect())
    }
}

#[derive(Clone)]
pub(super) struct Characteristic(Device, Uuid);
impl Characteristic {
    pub fn uuid(&self) -> Uuid {
        self.1
    }
    pub async fn write(&self, bytes: &[u8]) -> bluest::Result<()> {
        let op = match self.1 {
            OPEN => "open",
            DATA => "data",
            _ => return Err(ErrorKind::InvalidParameter.into()),
        };
        self.0.operation(op, bytes).await.map(|_| ())
    }
    pub async fn read(&self) -> bluest::Result<Vec<u8>> {
        if self.1 != PRESENCE {
            return Err(ErrorKind::InvalidParameter.into());
        }
        self.0.operation("presence", &[]).await
    }
    pub async fn max_write_len_async(&self) -> io::Result<usize> {
        // Stay within the default ATT MTU even when no MTU callback arrives.
        Ok(20)
    }
}

pub(super) struct AdvertisingDevice {
    pub device: Device,
    pub adv_data: AdvertisementData,
}
struct Scan;
impl Drop for Scan {
    fn drop(&mut self) {
        let _ = call("stopScan", "", 0, &[]);
    }
}
#[derive(Clone)]
pub(super) struct Adapter;
impl Adapter {
    pub async fn default() -> io::Result<Self> {
        Ok(Self)
    }
    pub async fn wait_available(&self) -> io::Result<()> {
        if call("available", "", 0, &[])?.as_deref() == Some(&[1]) {
            Ok(())
        } else {
            Err(io::Error::other(
                "Enable Bluetooth and grant Nearby devices access",
            ))
        }
    }
    pub async fn connect_device(&self, device: &Device) -> bluest::Result<()> {
        device.operation("connect", &[]).await.map(|_| ())
    }
    pub async fn device_connection_events(
        &self,
        device: &Device,
    ) -> io::Result<impl Stream<Item = ConnectionEvent> + Unpin> {
        let device = device.clone();
        Ok(futures::stream::once(async move {
            while device.is_connected().await {
                pause(500).await;
            }
            ConnectionEvent::Disconnected
        })
        .boxed_local())
    }
    pub async fn scan(&self, _: &[Uuid]) -> io::Result<impl Stream<Item = AdvertisingDevice>> {
        call("startScan", "", 0, &[])?;
        Ok(futures::stream::unfold(Scan, |guard| async move {
            loop {
                let Some(packet) = call("scan", "", 0, &[]).ok()? else {
                    pause(100).await;
                    continue;
                };
                let (address, rest) = packet.split_at_checked(17)?;
                let (&kind, payload) = rest.split_first()?;
                let mut data = AdvertisementData {
                    services: vec![],
                    service_data: Default::default(),
                    local_name: None,
                    manufacturer_data: None,
                    tx_power_level: None,
                    is_connectable: true,
                };
                match kind {
                    0 => data.services.push(GAME),
                    1 => {
                        data.service_data.insert(GAME, payload.to_vec());
                    }
                    2 => data.local_name = Some(String::from_utf8_lossy(payload).into_owned()),
                    _ => continue,
                }
                return Some((
                    AdvertisingDevice {
                        device: Device(String::from_utf8_lossy(address).into_owned()),
                        adv_data: data,
                    },
                    guard,
                ));
            }
        }))
    }
}

pub(in crate::radio::gatt) struct Server {
    replies: FuturesUnordered<LocalBoxFuture<'static, ()>>,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = call("close", "", 0, &[]);
    }
}
impl Server {
    pub async fn new() -> io::Result<Self> {
        let server = Self {
            replies: FuturesUnordered::new(),
        };
        super::wire::bounded(async {
            loop {
                match call("start", "", 0, &[])?.as_deref() {
                    None => pause(20).await,
                    Some([0]) => return Ok(()),
                    _ => return Err(io::Error::other("Cannot publish Android GATT service")),
                }
            }
        })
        .await?;
        Ok(server)
    }
    pub async fn advertise(&mut self, announcement: Option<(Beacon, String)>) -> io::Result<()> {
        let Some((beacon, _)) = announcement else {
            call("stopAd", "", 0, &[])?;
            return Ok(());
        };
        let bytes = beacon.encode();
        super::wire::bounded(async {
            loop {
                match call("advertise", "", 0, &bytes)?.as_deref() {
                    None => pause(20).await,
                    Some([0]) => return Ok(()),
                    _ if !beacon.listed => return Ok(()),
                    _ => {
                        return Err(io::Error::other(
                            "Android Bluetooth advertising unavailable",
                        ));
                    }
                }
            }
        })
        .await
    }
    pub async fn next(&mut self) -> Option<Request> {
        loop {
            while self.replies.next().now_or_never().flatten().is_some() {}
            let Some(packet) = call("request", "", 0, &[]).ok()? else {
                pause(3).await;
                continue;
            };
            let (id, packet) = packet.split_at_checked(4)?;
            let token = i64::from(i32::from_be_bytes(id.try_into().ok()?));
            let (address, rest) = packet.split_at_checked(17)?;
            let client = String::from_utf8_lossy(address).into_owned();
            let (&index, value) = rest.split_first()?;
            let &(characteristic, read) = ATTRIBUTES.get(usize::from(index))?;
            let sender = client.clone();
            let respond = move |result: io::Result<Vec<u8>>| {
                let _ = match result {
                    Ok(value) => call("reply", &sender, token, &value),
                    Err(_) => call("reject", &sender, token, &[]),
                };
            };
            return Some(if read {
                let (reply, response) = oneshot::channel();
                self.replies.push(
                    async move {
                        respond(
                            response
                                .await
                                .unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into())),
                        );
                    }
                    .boxed_local(),
                );
                Request::Read {
                    characteristic,
                    client,
                    offset: 0,
                    reply,
                }
            } else {
                let (reply, response) = oneshot::channel();
                self.replies.push(
                    async move {
                        respond(
                            response
                                .await
                                .unwrap_or_else(|_| Err(io::ErrorKind::BrokenPipe.into()))
                                .map(|()| vec![]),
                        );
                    }
                    .boxed_local(),
                );
                Request::Write {
                    characteristic,
                    client,
                    offset: 0,
                    value: value.to_vec(),
                    reply,
                }
            });
        }
    }
}
