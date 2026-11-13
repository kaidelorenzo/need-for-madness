//! Exercise native D-Bus method signatures and cancellation with a private bus.
//! This emulates `NetworkManager`'s service boundary, not Wi-Fi hardware.
#![allow(
    clippy::unused_self,
    clippy::needless_pass_by_value,
    reason = "D-Bus interface methods require service receivers and own decoded arguments"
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
const ACTIVE: &str = "/org/nfm/active";
const PREVIOUS: &str = "/org/nfm/previous";
fn path(s: &str) -> OwnedObjectPath {
    OwnedObjectPath::try_from(s.to_string()).unwrap()
}
struct Daemon(Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct State {
    p2p: bool,
    changed_peer: AtomicBool,
    finding: AtomicBool,
    active: AtomicBool,
    disconnected: AtomicBool,
    arrived: async_channel::Sender<()>,
    restored: async_channel::Sender<()>,
    gate: Option<async_channel::Receiver<()>>,
}
struct Manager(Arc<State>);
#[zbus::interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
    fn get_devices(&self) -> Vec<OwnedObjectPath> {
        vec![path(DEVICE)]
    }
    async fn add_and_activate_connection2(
        &self,
        profile: BTreeMap<String, BTreeMap<String, OwnedVariant>>,
        device: OwnedObjectPath,
        specific: OwnedObjectPath,
        options: BTreeMap<String, OwnedVariant>,
    ) -> zbus::fdo::Result<(
        OwnedObjectPath,
        OwnedObjectPath,
        BTreeMap<String, OwnedVariant>,
    )> {
        assert_eq!(device.as_str(), DEVICE);
        assert_eq!(specific.as_str(), "/");
        assert_eq!(<&str>::try_from(&options["persist"]).unwrap(), "volatile");
        assert_eq!(
            <&str>::try_from(&options["bind-activation"]).unwrap(),
            "dbus-client"
        );
        assert!(!bool::try_from(&profile["connection"]["autoconnect"]).unwrap());
        assert_eq!(
            <&str>::try_from(&profile["connection"]["type"]).unwrap(),
            if self.0.p2p {
                "wifi-p2p"
            } else {
                "802-11-wireless"
            }
        );
        if self.0.p2p {
            assert_eq!(
                <&str>::try_from(&profile["wifi-p2p"]["peer"]).unwrap(),
                "02:00:00:00:00:01"
            );
            assert_eq!(
                <&str>::try_from(&profile["ipv4"]["method"]).unwrap(),
                "auto"
            );
            assert_eq!(
                u32::try_from(&profile["wifi-p2p"]["wps-method"]).unwrap(),
                2
            );
        }
        let _ = self.0.arrived.send(()).await;
        if let Some(gate) = &self.0.gate {
            let _ = gate.recv().await;
        }
        self.0.disconnected.store(false, Ordering::Release);
        self.0.active.store(true, Ordering::Release);
        Ok((path("/org/nfm/profile"), path(ACTIVE), BTreeMap::new()))
    }
    fn deactivate_connection(&self, active: OwnedObjectPath) {
        assert_eq!(active.as_str(), ACTIVE);
        self.0.active.store(false, Ordering::Release);
        self.0.disconnected.store(true, Ordering::Release);
    }
    async fn activate_connection(
        &self,
        profile: OwnedObjectPath,
        device: OwnedObjectPath,
        specific: OwnedObjectPath,
    ) -> OwnedObjectPath {
        assert_eq!(device.as_str(), DEVICE);
        assert_eq!(specific.as_str(), "/");
        assert_eq!(profile.as_str(), "/org/nfm/previous_profile");
        self.0.active.store(false, Ordering::Release);
        self.0.disconnected.store(false, Ordering::Release);
        let _ = self.0.restored.send(()).await;
        path(PREVIOUS)
    }
}
struct Device(Arc<State>);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        if self.0.p2p { 30 } else { 2 }
    }
    #[zbus(property)]
    fn state(&self) -> u32 {
        if self.0.active.load(Ordering::Acquire) {
            100
        } else {
            30
        }
    }
    #[zbus(property)]
    fn active_connection(&self) -> OwnedObjectPath {
        path(if self.0.active.load(Ordering::Acquire) {
            ACTIVE
        } else if self.0.disconnected.load(Ordering::Acquire) {
            "/"
        } else {
            PREVIOUS
        })
    }
}
struct Wireless;
#[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
    #[zbus(property)]
    fn wireless_capabilities(&self) -> u32 {
        0x40
    }
}
struct Active {
    previous: bool,
}
#[zbus::interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
    #[zbus(property)]
    fn state(&self) -> u32 {
        2
    }
    #[zbus(property)]
    fn ip4_config(&self) -> OwnedObjectPath {
        path("/org/nfm/ip4")
    }
    #[zbus(property)]
    fn connection(&self) -> OwnedObjectPath {
        path(if self.previous {
            "/org/nfm/previous_profile"
        } else {
            "/org/nfm/profile"
        })
    }
}
struct Ip4;
#[zbus::interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl Ip4 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<BTreeMap<String, Variant<'static>>> {
        vec![
            ([
                ("address".into(), Variant::from("10.70.0.27")),
                ("prefix".into(), Variant::from(24_u32)),
            ])
            .into_iter()
            .collect(),
        ]
    }
}

struct P2p(Arc<State>);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Device.WifiP2P")]
impl P2p {
    fn start_find(&self, options: BTreeMap<String, OwnedVariant>) {
        assert!(
            !self.0.active.load(Ordering::Acquire),
            "discovery interfered with an active connection"
        );
        assert_eq!(i32::try_from(&options["timeout"]).unwrap(), 10);
        self.0.finding.store(true, Ordering::Release);
    }
    fn stop_find(&self) {
        panic!("a shared NetworkManager scan must not be stopped by this reader");
    }
    #[zbus(property)]
    fn peers(&self) -> Vec<OwnedObjectPath> {
        vec![path("/org/nfm/peer")]
    }
}
struct Remote(Arc<State>);
#[zbus::interface(name = "org.freedesktop.NetworkManager.WifiP2PPeer")]
impl Remote {
    #[zbus(property)]
    fn hw_address(&self) -> String {
        if self.0.changed_peer.load(Ordering::Acquire) {
            "02:00:00:00:00:02"
        } else {
            "02:00:00:00:00:01"
        }
        .into()
    }
    #[zbus(property)]
    fn name(&self) -> String {
        "Nearby desktop".into()
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    Drop,
    Cancel,
    ExternalChange,
    StalePeer,
    BusyScan,
    Close,
}
fn private_bus() -> (Daemon, String) {
    let mut child = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon is required for Linux adapter lifecycle tests");
    let mut address = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    (Daemon(child), address)
}
async fn start(
    bus: Connection,
    credentials: Credentials,
    state: &Arc<State>,
    case: Case,
    p2p: bool,
) -> Option<nfm_runtime::Task<io::Result<Lease>>> {
    if p2p {
        let discovery = p2p::Discovery::on(bus.clone()).await.unwrap();
        if case == Case::BusyScan {
            state.active.store(true, Ordering::Release);
            state.finding.store(false, Ordering::Release);
            assert!(
                matches!(discovery.refresh().await, Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
            );
            assert!(!state.finding.load(Ordering::Acquire));
            return None;
        }
        let peer = discovery.peers().await.unwrap().pop().unwrap();
        assert_eq!(peer.name(), "Nearby desktop");
        assert_eq!(peer.address(), "02:00:00:00:00:01");
        assert!(state.finding.load(Ordering::Acquire));
        if case == Case::StalePeer {
            state.changed_peer.store(true, Ordering::Release);
            assert!(
                matches!(peer.connect_on(bus, p2p::ConnectMode::Negotiate).await, Err(e) if e.kind() == std::io::ErrorKind::NotFound)
            );
            return None;
        }
        Some(
            nfm_runtime::spawn(
                async move { peer.connect_on(bus, p2p::ConnectMode::Negotiate).await },
            )
            .unwrap(),
        )
    } else {
        Some(
            nfm_runtime::spawn(async move { Lease::activate_on(bus, &credentials, true).await })
                .unwrap(),
        )
    }
}
async fn exercise(case: Case, p2p: bool) {
    static FIXTURE: futures::lock::Mutex<()> = futures::lock::Mutex::new(());
    let _fixture = FIXTURE.lock().await;
    let (_daemon, address) = private_bus();
    let (arrived, arriving) = async_channel::bounded(1);
    let (restored, restoring) = async_channel::bounded(1);
    let (release, gate) = async_channel::bounded(1);
    let state = Arc::new(State {
        p2p,
        changed_peer: AtomicBool::new(false),
        finding: AtomicBool::new(false),
        active: AtomicBool::new(false),
        disconnected: AtomicBool::new(false),
        arrived,
        restored,
        gate: (case == Case::Cancel).then_some(gate),
    });
    let _server = zbus::connection::Builder::address(address.trim())
        .name(SERVICE)
        .serve_at(ROOT, Manager(state.clone()))
        .serve_at(DEVICE, Device(state.clone()))
        .serve_at(DEVICE, Wireless)
        .serve_at("/org/nfm/ip4", Ip4)
        .serve_at(DEVICE, P2p(state.clone()))
        .serve_at("/org/nfm/peer", Remote(state.clone()))
        .serve_at(ACTIVE, Active { previous: false })
        .serve_at(PREVIOUS, Active { previous: true })
        .build()
        .await
        .unwrap();
    let bus = zbus::connection::Builder::address(address.trim())
        .build()
        .await
        .unwrap();
    let credentials = Credentials {
        ssid: "NFM test".into(),
        password: "temporary-passphrase".into(),
    };
    let Some(operation) = start(bus, credentials, &state, case, p2p).await else {
        assert!(arriving.try_recv().is_err());
        return;
    };
    arriving.recv().await.unwrap();
    if case == Case::Cancel {
        drop(operation);
        release.send(()).await.unwrap();
    } else {
        let lease = operation.await.unwrap();
        assert_eq!(
            lease.local_address().await.unwrap(),
            "10.70.0.27".parse::<IpAddr>().unwrap()
        );
        if case == Case::ExternalChange {
            let observer = lease.owner.as_ref().unwrap().bus.clone();
            state.active.store(false, Ordering::Release);
            drop(lease);
            let closed = observer.closed();
            futures::pin_mut!(closed);
            assert!(matches!(
                futures::future::select(
                    closed,
                    Box::pin(nfm_runtime::sleep(Duration::from_secs(3)))
                )
                .await,
                futures::future::Either::Left(_)
            ));
            assert!(
                restoring.try_recv().is_err(),
                "a user-selected connection was overwritten"
            );
            let _settled = super::ownership().lock_owned().await;
            return;
        }
        if case == Case::Close {
            lease.close().await;
        } else {
            drop(lease);
        }
    }
    let ready = restoring.recv();
    futures::pin_mut!(ready);
    assert!(
        matches!(
            futures::future::select(ready, Box::pin(nfm_runtime::sleep(Duration::from_secs(3))))
                .await,
            futures::future::Either::Left((Ok(()), _))
        ),
        "owned Wi-Fi activation was not restored"
    );
    assert!(!state.active.load(Ordering::Acquire));
    let _settled = super::ownership().lock_owned().await;
}
#[test]
fn dropping_an_active_lease_restores_the_previous_connection() {
    nfm_runtime::block_on(exercise(Case::Drop, false)).unwrap();
}
#[test]
fn canceling_during_activation_still_restores_after_the_native_rpc_replies() {
    nfm_runtime::block_on(exercise(Case::Cancel, false)).unwrap();
}

#[test]
fn cleanup_does_not_override_a_connection_changed_outside_the_game() {
    nfm_runtime::block_on(exercise(Case::ExternalChange, false)).unwrap();
}

#[test]
fn p2p_negotiation_uses_native_discovery_and_restores_its_connection() {
    nfm_runtime::block_on(exercise(Case::Drop, true)).unwrap();
}
#[test]
fn canceled_p2p_activation_is_cleaned_after_its_rpc_finishes() {
    nfm_runtime::block_on(exercise(Case::Cancel, true)).unwrap();
}
#[test]
fn a_stale_p2p_peer_never_starts_activation() {
    nfm_runtime::block_on(exercise(Case::StalePeer, true)).unwrap();
}
#[test]
fn p2p_cleanup_leaves_an_externally_changed_connection_alone() {
    nfm_runtime::block_on(exercise(Case::ExternalChange, true)).unwrap();
}

#[test]
fn p2p_refresh_does_not_replace_a_known_active_connection_search() {
    nfm_runtime::block_on(exercise(Case::BusyScan, true)).unwrap();
}

#[test]
fn explicit_p2p_close_waits_for_native_cleanup() {
    nfm_runtime::block_on(exercise(Case::Close, true)).unwrap();
}
