//! Only an explicit search or host action may take over the Wi-Fi adapter.
//! Transfer the same private helper connection from discovery to the game.
use super::connection::Established;
use nfm_nearby::direct::{Advertisement, Peer, linux::Session};
use std::{
    io,
    net::{SocketAddr, SocketAddrV6, UdpSocket},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Default)]
struct Snapshot {
    games: Vec<Peer>,
    session: Option<Arc<Session>>,
    error: Option<String>,
    admitting: bool,
}
#[derive(Default)]
pub(in crate::menu) struct Controller {
    state: Arc<Mutex<Snapshot>>,
    scan: Option<nfm_runtime::Task<()>>,
    host: Option<nfm_runtime::Task<()>>,
    admission: Option<nfm_runtime::Task<()>>,
    link: Option<nfm_net::link::Wifi>,
    info: Arc<Mutex<Option<Advertisement>>>,
}
fn worker(
    state: &Arc<Mutex<Snapshot>>,
    admission: bool,
    run: impl Future<Output = io::Result<()>> + Send + 'static,
) -> io::Result<nfm_runtime::Task<()>> {
    let state = state.clone();
    nfm_runtime::spawn(async move {
        let result = run.await;
        let mut snapshot = state.lock().unwrap();
        if admission {
            snapshot.admitting = false;
        }
        if let Err(error) = result {
            if !admission {
                snapshot.games.clear();
                snapshot.session = None;
            }
            bevy::log::warn!(%error,"Wi-Fi Direct setup failed");
            snapshot.error = Some(format!("Wi-Fi Direct: {error}"));
        }
    })
}
impl Controller {
    pub fn searching(&self) -> bool {
        self.scan.is_some()
    }
    pub fn games(&self) -> Vec<Peer> {
        self.state.lock().unwrap().games.clone()
    }
    pub fn search(&mut self) -> io::Result<()> {
        *self = Self::default();
        let state = self.state.clone();
        self.scan = Some(worker(&self.state, false, async move {
            let session = Arc::new(Session::open(nfm_net::protocol::VERSION, None).await?);
            loop {
                let games = session.games().await?;
                {
                    let mut snapshot = state.lock().unwrap();
                    snapshot.games = games;
                    snapshot.session = Some(session.clone());
                }
                nfm_runtime::sleep(Duration::from_secs(1)).await;
            }
        })?);
        Ok(())
    }
    pub fn stop_search(&mut self) {
        if self.searching() {
            *self = Self::default();
        }
    }
    pub fn take_session(&mut self) -> io::Result<Arc<Session>> {
        let session = self.state.lock().unwrap().session.take();
        self.stop_search();
        session.ok_or_else(|| io::Error::other("Search for Wi-Fi Direct games again"))
    }
    pub fn host(&mut self, link: nfm_net::link::Wifi) {
        *self = Self {
            link: Some(link),
            ..Self::default()
        };
    }
    pub fn stop_host(&mut self) {
        if self.link.is_some() {
            *self = Self::default();
        }
    }
    pub fn notice(&self) -> Option<String> {
        let state = self.state.lock().unwrap();
        if let Some(error) = &state.error {
            return Some(error.clone());
        }
        if self.searching() && state.session.is_none() {
            return Some(
                "Starting Wi-Fi Direct search. Check for a system authorization prompt.".into(),
            );
        }
        if self.searching() {
            return Some(
                "Searching Linux Wi-Fi Direct games. Stop searching to restore Wi-Fi.".into(),
            );
        }
        self.link.as_ref()?;
        Some(if state.session.is_none() {
            "Starting Wi-Fi Direct. Check for a system authorization prompt.".into()
        } else if state.admitting {
            "Wi-Fi Direct enrollment open for one guest. Have them press Join now.".into()
        } else {
            format!(
                "Linux game {:04X}. Allow one guest when they are ready to join.",
                self.info.lock().unwrap().as_ref()?.id & 0xffff
            )
        })
    }
    pub fn can_admit(&self) -> bool {
        let state = self.state.lock().unwrap();
        self.link.is_some()
            && state.session.is_some()
            && !state.admitting
            && self
                .info
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|a| !a.racing)
    }
    pub fn admit(&mut self) -> io::Result<()> {
        if !self.can_admit() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let mut state = self.state.lock().unwrap();
        let session = state.session.clone().ok_or(io::ErrorKind::NotConnected)?;
        self.admission = Some(worker(
            &self.state,
            true,
            async move { session.admit().await },
        )?);
        state.error = None;
        state.admitting = true;
        Ok(())
    }
    pub fn update(&mut self, advertisement: Option<Advertisement>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        self.info.lock().unwrap().clone_from(&advertisement);
        let Some(initial) = advertisement else { return };
        if self.host.is_some() {
            return;
        }
        let state = self.state.clone();
        let info = self.info.clone();
        match worker(&self.state, false, async move {
            let session =
                Arc::new(Session::open(nfm_net::protocol::VERSION, Some(initial.id)).await?);
            let local = session.host(&initial).await?;
            link.activate(local)?;
            let target = multicast(local)?;
            let socket = UdpSocket::bind(local)?;
            socket.set_nonblocking(true)?;
            state.lock().unwrap().session = Some(session);
            loop {
                let current = info.lock().unwrap().clone();
                if let Some(ad) = current {
                    let bytes = ad.encode()?;
                    if let Err(e) = socket.send_to(&bytes, target)
                        && e.kind() != io::ErrorKind::WouldBlock
                    {
                        return Err(e);
                    }
                }
                nfm_runtime::sleep(Duration::from_millis(500)).await;
            }
        }) {
            Ok(task) => self.host = Some(task),
            Err(error) => {
                self.link = None;
                self.state.lock().unwrap().error = Some(error.to_string());
            }
        }
    }
}

// Never assume that the host and guest use the same interface index.
fn multicast(local: SocketAddr) -> io::Result<SocketAddrV6> {
    let SocketAddr::V6(local) = local else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    if local.scope_id() == 0 || !local.ip().is_unicast_link_local() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(SocketAddrV6::new(
        std::net::Ipv6Addr::new(0xff12, 0, 0, 0, 0, 0, 0x4e46, 0x4d31),
        47001,
        0,
        local.scope_id(),
    ))
}
fn endpoint(peer: &Peer, scope: u32, source: SocketAddr, bytes: &[u8]) -> Option<SocketAddr> {
    let SocketAddr::V6(mut source) = source else {
        return None;
    };
    if source.scope_id() != scope || !source.ip().is_unicast_link_local() {
        return None;
    }
    let ad = Advertisement::decode(bytes, peer.advertisement.protocol).ok()?;
    if ad.id != peer.advertisement.id {
        return None;
    }
    source.set_port(ad.port);
    Some(source.into())
}
pub(super) async fn connect(session: Arc<Session>, peer: Peer) -> io::Result<Established> {
    let local = session.join(&peer).await?;
    let target = multicast(local)?;
    let socket = UdpSocket::bind(SocketAddrV6::new(
        *target.ip(),
        target.port(),
        0,
        target.scope_id(),
    ))?;
    socket.join_multicast_v6(target.ip(), target.scope_id())?;
    socket.set_nonblocking(true)?;
    let mut bytes = [0u8; 513];
    for _ in 0..200 {
        match socket.recv_from(&mut bytes) {
            Ok((n, source)) => {
                if let Some(host) = endpoint(&peer, target.scope_id(), source, &bytes[..n]) {
                    return Established::new(session, vec![host], local);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        nfm_runtime::sleep(Duration::from_millis(50)).await;
    }
    Err(io::Error::other(
        "Joined Wi-Fi Direct but the game did not announce its address",
    ))
}

#[test]
fn scoped_announcement_must_match_the_selected_linux_game() {
    let peer = Peer {
        device: "test".into(),
        advertisement: Advertisement {
            id: 42,
            protocol: 150,
            title: "test".into(),
            port: 7000,
            players: 1,
            capacity: 8,
            racing: false,
        },
    };
    let bytes = peer.advertisement.encode().unwrap();
    let source = "[fe80::1%3]:12345".parse().unwrap();
    assert_eq!(
        endpoint(&peer, 3, source, &bytes),
        Some("[fe80::1%3]:7000".parse().unwrap())
    );
    assert!(endpoint(&peer, 4, source, &bytes).is_none());
    assert!(endpoint(&peer, 3, source, &[]).is_none());
    let mut other = peer.advertisement.clone();
    other.id = 43;
    assert!(endpoint(&peer, 3, source, &other.encode().unwrap()).is_none());
    assert!(multicast("[::1]:0".parse().unwrap()).is_err());
}
