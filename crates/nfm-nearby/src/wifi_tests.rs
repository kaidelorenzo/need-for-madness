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
        2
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
    fn connection(&self) -> OwnedObjectPath {
        path(if self.previous {
            "/org/nfm/previous_profile"
        } else {
            "/org/nfm/profile"
        })
    }
}
async fn exercise(cancel_during_rpc: bool, user_changed_network: bool) {
    let mut child = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon is required for Linux adapter lifecycle tests");
    let mut address = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let _daemon = Daemon(child);
    let (arrived, arriving) = async_channel::bounded(1);
    let (restored, restoring) = async_channel::bounded(1);
    let (release, gate) = async_channel::bounded(1);
    let state = Arc::new(State {
        active: AtomicBool::new(false),
        disconnected: AtomicBool::new(false),
        arrived,
        restored,
        gate: cancel_during_rpc.then_some(gate),
    });
    let _server = zbus::connection::Builder::address(address.trim())
        .name(SERVICE)
        .serve_at(ROOT, Manager(state.clone()))
        .serve_at(DEVICE, Device(state.clone()))
        .serve_at(DEVICE, Wireless)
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
    let operation =
        nfm_runtime::spawn(async move { Lease::activate_on(bus, &credentials, true).await })
            .unwrap();
    arriving.recv().await.unwrap();
    if cancel_during_rpc {
        drop(operation);
        release.send(()).await.unwrap();
    } else {
        let lease = operation.await.unwrap();
        if user_changed_network {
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
            return;
        }
        drop(lease);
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
}
#[test]
fn dropping_an_active_lease_restores_the_previous_connection() {
    nfm_runtime::block_on(exercise(false, false)).unwrap();
}
#[test]
fn canceling_during_activation_still_restores_after_the_native_rpc_replies() {
    nfm_runtime::block_on(exercise(true, false)).unwrap();
}

#[test]
fn cleanup_does_not_override_a_connection_changed_outside_the_game() {
    nfm_runtime::block_on(exercise(false, true)).unwrap();
}
