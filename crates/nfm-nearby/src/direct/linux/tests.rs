//! Private-bus lifecycle tests complement the real-radio guest. In particular,
//! cancellation must not abandon an in-flight native interface creation.
#![allow(
    clippy::unused_self,
    clippy::needless_pass_by_value,
    reason = "Native D-Bus methods own decoded arguments and require service receivers"
)]
use super::*;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
const DEVICE: &str = "/org/nfm/device";
const NATIVE: &str = "/fi/w1/wpa_supplicant1/Interfaces/0";
const GROUP_IFACE: &str = "/fi/w1/wpa_supplicant1/Interfaces/1";
const GROUP_PATH: &str = "/fi/w1/wpa_supplicant1/Groups/0";
fn path(value: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(value).unwrap()
}
struct Daemon(Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct State {
    name: std::sync::Mutex<String>,
    disconnected: AtomicBool,
    replaced: AtomicBool,
    no_group: AtomicBool,
    management_changed: AtomicBool,
    managed: AtomicBool,
    created: AtomicBool,
    arrived: async_channel::Sender<()>,
    restored: async_channel::Sender<()>,
    gate: Option<async_channel::Receiver<()>>,
}
struct Manager;
#[zbus::interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(DEVICE)]
    }
    fn get_device_by_ip_iface(&self, interface: &str) -> OwnedObjectPath {
        assert_eq!(interface, "wlan0");
        path(DEVICE)
    }
}
struct DeviceState(Arc<State>);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
impl DeviceState {
    #[zbus(property)]
    fn interface(&self) -> &'static str {
        "wlan0"
    }
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        2
    }
    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath {
        path("/")
    }
    #[zbus(property)]
    fn managed(&self) -> bool {
        self.0.managed.load(Ordering::Acquire)
    }
    #[zbus(property)]
    async fn set_managed(&mut self, value: bool) {
        self.0.management_changed.store(true, Ordering::Release);
        if value {
            assert!(
                !self.0.created.load(Ordering::Acquire),
                "NM restored before our interface was removed"
            );
        }
        self.0.managed.store(value, Ordering::Release);
        if value {
            self.0.restored.send(()).await.unwrap();
        }
    }
}
#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "fi.w1.wpa_supplicant1")]
enum NativeError {
    InterfaceUnknown(String),
}
struct Supplicant(Arc<State>);
#[zbus::interface(name = "fi.w1.wpa_supplicant1")]
impl Supplicant {
    fn get_interface(&self, interface: &str) -> Result<OwnedObjectPath, NativeError> {
        assert_eq!(interface, "wlan0");
        if self.0.created.load(Ordering::Acquire) {
            Ok(path(NATIVE))
        } else {
            Err(NativeError::InterfaceUnknown("not present".into()))
        }
    }
    async fn create_interface(&self, options: BTreeMap<String, OwnedVariant>) -> OwnedObjectPath {
        assert!(!self.0.managed.load(Ordering::Acquire));
        assert_eq!(<&str>::try_from(&options["Ifname"]).unwrap(), "wlan0");
        assert_eq!(<&str>::try_from(&options["Driver"]).unwrap(), "nl80211");
        self.0.arrived.send(()).await.unwrap();
        if let Some(gate) = &self.0.gate {
            gate.recv().await.unwrap();
        }
        self.0.created.store(true, Ordering::Release);
        path(NATIVE)
    }
    fn remove_interface(&self, interface: OwnedObjectPath) {
        assert_eq!(interface.as_str(), NATIVE);
        self.0.created.store(false, Ordering::Release);
    }
}
struct P2p(Arc<State>);
#[zbus::interface(name = "fi.w1.wpa_supplicant1.Interface.P2PDevice")]
impl P2p {
    #[zbus(property)]
    fn group(&self) -> OwnedObjectPath {
        path("/")
    }
    #[zbus(property, name = "P2PDeviceConfig")]
    fn configuration(&self) -> BTreeMap<String, OwnedVariant> {
        let name = self.0.name.lock().unwrap().clone();
        BTreeMap::from([
            ("DeviceName".into(), Variant::from(name).try_into().unwrap()),
            (
                "NoGroupIface".into(),
                self.0.no_group.load(Ordering::Acquire).into(),
            ),
        ])
    }
    #[zbus(property, name = "P2PDeviceConfig")]
    fn set_configuration(&mut self, values: BTreeMap<String, OwnedVariant>) {
        assert_eq!(values.len(), 1);
        *self.0.name.lock().unwrap() = <&str>::try_from(&values["DeviceName"]).unwrap().into();
    }
    #[zbus(property)]
    fn peers(&self) -> Vec<OwnedObjectPath> {
        vec![path("/org/nfm/peer")]
    }
    fn find(&self, options: BTreeMap<String, OwnedVariant>) {
        // Native wpa_supplicant requires INT32, despite its C unsigned timeout.
        assert_eq!(i32::try_from(&options["Timeout"]).unwrap(), 10);
    }
    fn cancel(&self) {}
    fn disconnect(&self) {
        assert!(
            !self.0.managed.load(Ordering::Acquire),
            "station disconnect"
        );
    }
    async fn connect(
        &self,
        options: BTreeMap<String, OwnedVariant>,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::fdo::Result<String> {
        assert!(
            bool::try_from(&options["join"]).unwrap(),
            "Joining an existing group must not renegotiate its owner"
        );
        assert!(!bool::try_from(&options["persistent"]).unwrap());
        assert_eq!(<&str>::try_from(&options["wps_method"]).unwrap(), "pbc");
        assert_eq!(
            OwnedObjectPath::try_from(options["peer"].try_clone().unwrap())
                .unwrap()
                .as_str(),
            "/org/nfm/peer"
        );
        Self::group_started(
            &emitter,
            [
                ("interface_object", Variant::from(path(GROUP_IFACE))),
                ("role", Variant::from("client")),
                ("persistent", Variant::from(false)),
                ("group_object", Variant::from(path(GROUP_PATH))),
            ]
            .into_iter()
            .collect(),
        )
        .await
        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(String::new())
    }
    async fn group_add(
        &self,
        options: BTreeMap<String, OwnedVariant>,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        assert!(!bool::try_from(&options["persistent"]).unwrap());
        Self::group_started(
            &emitter,
            [
                ("interface_object", Variant::from(path(GROUP_IFACE))),
                ("role", Variant::from("GO")),
                ("persistent", Variant::from(false)),
                ("group_object", Variant::from(path(GROUP_PATH))),
            ]
            .into_iter()
            .collect(),
        )
        .await
        .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
    }
    #[zbus(signal)]
    async fn group_started(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        properties: BTreeMap<&str, Variant<'_>>,
    ) -> zbus::Result<()>;
}
struct GroupDevice(Arc<State>);
#[zbus::interface(name = "fi.w1.wpa_supplicant1.Interface.P2PDevice")]
impl GroupDevice {
    #[zbus(property)]
    fn group(&self) -> OwnedObjectPath {
        path(if self.0.replaced.load(Ordering::Acquire) {
            "/replacement"
        } else {
            GROUP_PATH
        })
    }
    #[zbus(property, name = "PeerGO")]
    fn owner_peer(&self) -> OwnedObjectPath {
        path("/org/nfm/peer")
    }
    fn disconnect(&self) {
        self.0.disconnected.store(true, Ordering::Release);
    }
}
struct ObservedPeer;
#[zbus::interface(name = "fi.w1.wpa_supplicant1.Peer")]
impl ObservedPeer {
    #[zbus(property)]
    fn device_name(&self) -> String {
        desktop::tag(150, 123, 7000, 1, 8)
    }
    #[zbus(property)]
    fn device_address(&self) -> Vec<u8> {
        vec![2, 0, 0, 0, 0, 1]
    }
}
struct Interface;
#[zbus::interface(name = "fi.w1.wpa_supplicant1.Interface")]
impl Interface {
    #[zbus(property)]
    fn ifname(&self) -> &'static str {
        "p2p-wlan0-0"
    }
    #[zbus(signal)]
    async fn sta_authorized(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        station: &str,
    ) -> zbus::Result<()>;
}
struct Wps;
#[zbus::interface(name = "fi.w1.wpa_supplicant1.Interface.WPS")]
impl Wps {
    async fn start(
        &self,
        options: BTreeMap<String, OwnedVariant>,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::fdo::Result<BTreeMap<String, OwnedVariant>> {
        assert_eq!(<&str>::try_from(&options["Role"]).unwrap(), "registrar");
        assert_eq!(<&str>::try_from(&options["Type"]).unwrap(), "pbc");
        Interface::sta_authorized(&emitter, "02:00:00:00:00:01")
            .await
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(BTreeMap::new())
    }
}

struct Authority(Arc<AtomicBool>);
#[zbus::interface(name = "org.freedesktop.PolicyKit1.Authority")]
impl Authority {
    fn check_authorization(
        &self,
        subject: (String, BTreeMap<String, OwnedVariant>),
        action: &str,
        details: BTreeMap<String, String>,
        flags: u32,
        cancel: &str,
    ) -> ((bool, bool, BTreeMap<String, String>),) {
        assert_eq!(subject.0, "system-bus-name");
        assert!(
            <&str>::try_from(&subject.1["name"])
                .unwrap()
                .starts_with(':')
        );
        assert_eq!(action, "org.needformadness.wifi-direct.acquire");
        assert_eq!(flags, 1);
        assert!(details.is_empty() && cancel.is_empty());
        ((self.0.load(Ordering::Acquire), false, BTreeMap::new()),)
    }
}

struct Fixture {
    address: String,
    allow: Arc<AtomicBool>,
    _daemon: Daemon,
    _server: Connection,
    bus: Connection,
    state: Arc<State>,
    arriving: async_channel::Receiver<()>,
    restoring: async_channel::Receiver<()>,
    release: async_channel::Sender<()>,
}
impl Fixture {
    async fn new(cancel: bool) -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let (arrived, arriving) = async_channel::bounded(1);
        let (restored, restoring) = async_channel::bounded(1);
        let (release, gate) = async_channel::bounded(1);
        let state = Arc::new(State {
            name: std::sync::Mutex::new("Fedora".into()),
            no_group: AtomicBool::new(false),
            replaced: AtomicBool::new(false),
            management_changed: AtomicBool::new(false),
            disconnected: AtomicBool::new(false),
            managed: AtomicBool::new(true),
            created: AtomicBool::new(false),
            arrived,
            restored,
            gate: cancel.then_some(gate),
        });
        let allow = Arc::new(AtomicBool::new(false));
        let server = zbus::connection::Builder::address(address.trim())
            .name("org.freedesktop.NetworkManager")
            .name(SERVICE)
            .name("org.freedesktop.PolicyKit1")
            .serve_at(
                "/org/freedesktop/PolicyKit1/Authority",
                Authority(allow.clone()),
            )
            .serve_at("/org/freedesktop/NetworkManager", Manager)
            .serve_at(DEVICE, DeviceState(state.clone()))
            .serve_at(ROOT, Supplicant(state.clone()))
            .serve_at(NATIVE, P2p(state.clone()))
            .serve_at(GROUP_IFACE, GroupDevice(state.clone()))
            .serve_at(GROUP_IFACE, Interface)
            .serve_at(GROUP_IFACE, Wps)
            .serve_at("/org/nfm/peer", ObservedPeer)
            .build()
            .await
            .unwrap();
        let bus = zbus::connection::Builder::address(address.trim())
            .build()
            .await
            .unwrap();
        Self {
            address,
            allow,
            _daemon: Daemon(daemon),
            _server: server,
            bus,
            state,
            arriving,
            restoring,
            release,
        }
    }
}
#[test]
fn owned_native_group_is_removed_before_network_manager_is_restored() {
    nfm_runtime::block_on(async {
        let fixture = Fixture::new(false).await;
        let radio = Radio::on(fixture.bus.clone(), "wlan0").await.unwrap();
        radio.find().await.unwrap();
        let group = radio.host().await.unwrap();
        assert_eq!(group.interface(), "p2p-wlan0-0");
        let mut enrollment = group.enrollment().await.unwrap();
        group.admit().await.unwrap();
        enrollment.next().await.unwrap();
        group.close().await;
        assert!(fixture.state.managed.load(Ordering::Acquire));
        assert!(!fixture.state.created.load(Ordering::Acquire));
    })
    .unwrap();
}
#[test]
fn canceled_creation_finishes_native_rpc_and_restores_radio() {
    nfm_runtime::block_on(async {
        let fixture = Fixture::new(true).await;
        let bus = fixture.bus.clone();
        let operation = nfm_runtime::spawn(async move { Radio::on(bus, "wlan0").await }).unwrap();
        fixture.arriving.recv().await.unwrap();
        drop(operation);
        fixture.release.send(()).await.unwrap();
        bounded(async { fixture.restoring.recv().await.map_err(failure) })
            .await
            .unwrap();
        assert!(fixture.state.managed.load(Ordering::Acquire));
        assert!(!fixture.state.created.load(Ordering::Acquire));
    })
    .unwrap();
}

#[test]
fn existing_group_uses_native_join_without_replacing_the_group_owner() {
    nfm_runtime::block_on(async {
        let fixture = Fixture::new(false).await;
        let radio = Radio::on(fixture.bus.clone(), "wlan0").await.unwrap();
        let group = radio
            .connect(
                Peer {
                    path: path("/org/nfm/peer"),
                    name: "Host".into(),
                    address: "02:00:00:00:00:01".into(),
                },
                ConnectMode::JoinExisting,
            )
            .await
            .unwrap();
        group.close().await;
        assert!(fixture.state.managed.load(Ordering::Acquire));
    })
    .unwrap();
}

#[test]
fn externally_reclaimed_radio_is_not_removed_by_old_owner() {
    nfm_runtime::block_on(async {
        let fixture = Fixture::new(false).await;
        let radio = Radio::on(fixture.bus.clone(), "wlan0").await.unwrap();
        fixture.state.managed.store(true, Ordering::Release);
        radio.close().await;
        assert!(fixture.state.created.load(Ordering::Acquire));
        assert!(fixture.restoring.try_recv().is_err());
    })
    .unwrap();
}

#[test]
fn helper_authorizes_once_isolates_callers_and_restores_after_client_death() {
    nfm_runtime::block_on(async {
        let f = Fixture::new(false).await;
        f.state.created.store(true, Ordering::Release);
        let _broker = zbus::connection::Builder::address(f.address.trim())
            .name(desktop::NAME)
            .serve_at(desktop::PATH, broker::Broker::default())
            .build()
            .await
            .unwrap();
        let client = zbus::connection::Builder::address(f.address.trim())
            .build()
            .await
            .unwrap();
        let api = proxy(&client, desktop::NAME, desktop::PATH, desktop::NAME)
            .await
            .unwrap();
        let args = (150u8, 0u64);
        let denied: zbus::Result<()> = api.call("AcquireShared", &args).await;
        assert!(denied.is_err());
        assert!(f.state.managed.load(Ordering::Acquire));
        f.allow.store(true, Ordering::Release);
        let _: () = api.call("AcquireShared", &args).await.unwrap();
        assert!(f.state.managed.load(Ordering::Acquire));
        let other = proxy(&f.bus, desktop::NAME, desktop::PATH, desktop::NAME)
            .await
            .unwrap();
        assert!(
            other
                .call::<_, _, Vec<(String, String)>>("Games", &())
                .await
                .is_err()
        );
        assert!(
            other
                .call::<_, _, ()>("AcquireShared", &args)
                .await
                .is_err()
        );
        let games: Vec<(String, String)> = api.call("Games", &()).await.unwrap();
        assert_eq!(
            games,
            vec![(
                "02:00:00:00:00:01".into(),
                desktop::tag(150, 123, 7000, 1, 8)
            )]
        );
        drop(api);
        drop(client);
        bounded(async {
            while other
                .call::<_, _, ()>("AcquireShared", &args)
                .await
                .is_err()
            {
                nfm_runtime::sleep(Duration::from_millis(10)).await;
            }
            Ok(())
        })
        .await
        .unwrap();
        assert_station_preserved(&f);
    })
    .unwrap();
}

fn assert_station_preserved(f: &Fixture) {
    assert!(f.state.managed.load(Ordering::Acquire));
    assert!(!f.state.management_changed.load(Ordering::Acquire));
    assert!(f.state.created.load(Ordering::Acquire));
    assert!(f.restoring.try_recv().is_err());
}

const DUAL: &str =
    "phy#0\n Unnamed/non-netdev interface\n type P2P-device\n Interface wlan0\n type managed\n";
#[test]
fn desktop_group_lifetime_never_reconfigures_the_station() {
    nfm_runtime::block_on(async {
        for (hosting, replaced) in [(true, false), (false, false), (true, true)] {
            let f = Fixture::new(false).await;
            f.state.created.store(true, Ordering::Release);
            let radio = Radio::shared(f.bus.clone(), "wlan0").await.unwrap();
            let peer = if hosting {
                None
            } else {
                radio.find().await.unwrap();
                radio.peers().await.unwrap().pop()
            };
            let group = radio
                .form_inner(
                    peer,
                    ConnectMode::JoinExisting,
                    DUAL,
                    hosting.then(|| "game".into()),
                )
                .await
                .unwrap();
            assert_station_preserved(&f);
            if hosting {
                assert_eq!(&*f.state.name.lock().unwrap(), "game");
            }
            if replaced {
                *f.state.name.lock().unwrap() = "external".into();
                f.state.replaced.store(true, Ordering::Release);
            }
            group.close().await;
            assert_eq!(f.state.disconnected.load(Ordering::Acquire), !replaced);
            assert_eq!(
                &*f.state.name.lock().unwrap(),
                if replaced { "external" } else { "Fedora" }
            );
            assert_station_preserved(&f);
        }
    })
    .unwrap();
}

#[test]
fn disabled_group_interfaces_fail_without_exclusive_fallback() {
    nfm_runtime::block_on(async {
        let f = Fixture::new(false).await;
        f.state.created.store(true, Ordering::Release);
        f.state.no_group.store(true, Ordering::Release);
        let radio = Radio::shared(f.bus.clone(), "wlan0").await.unwrap();
        let result = radio
            .form_inner(None, ConnectMode::Negotiate, DUAL, Some("game".into()))
            .await;
        assert!(matches!(result,Err(e) if e.kind()==io::ErrorKind::Unsupported));
        assert_eq!(&*f.state.name.lock().unwrap(), "Fedora");
        assert_station_preserved(&f);
    })
    .unwrap();
}
