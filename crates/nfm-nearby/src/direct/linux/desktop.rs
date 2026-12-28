//! A private bus connection is the lease. No other menu or application shares it.
use super::{failure, proxy};
use crate::direct::{Advertisement, Peer};
use std::{io, net::SocketAddr, time::Duration};
use zbus::Connection;
pub(super) const NAME: &str = "org.needformadness.WifiDirect1";
pub(super) const PATH: &str = "/org/needformadness/WifiDirect1";

// Device names are limited to 32 bytes. Only the initial lobby snapshot
// travels here. The scoped group delivers the current announcement.
pub(super) fn tag(protocol: u8, id: u64, port: u16, players: u8, capacity: u8) -> String {
    format!("NFM-{protocol:02X}-{id:016X}-{port:04X}{players:X}{capacity:X}")
}
pub(super) fn parse(name: &str, protocol: u8) -> Option<Advertisement> {
    if name.len() != 30 || !name.is_ascii() {
        return None;
    }
    let id = u64::from_str_radix(&name[7..23], 16).ok()?;
    let port = u16::from_str_radix(&name[24..28], 16).ok()?;
    let players = u8::from_str_radix(&name[28..29], 16).ok()?;
    let capacity = u8::from_str_radix(&name[29..], 16).ok()?;
    if name != tag(protocol, id, port, players, capacity) {
        return None;
    }
    let info = Advertisement {
        id,
        protocol,
        title: format!("Linux game {:04X}", id & 0xffff),
        port,
        players,
        capacity,
        racing: false,
    };
    info.validate().ok()?;
    Some(info)
}
fn setup_error(err: zbus::Error) -> io::Error {
    match &err {
        zbus::Error::MethodError(name, _, _)
            if matches!(
                name.as_str(),
                "org.freedesktop.DBus.Error.ServiceUnknown"
                    | "org.freedesktop.DBus.Error.UnknownMethod"
            ) =>
        {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Install or update nfm-wifi-direct to use Wi-Fi Direct alongside Wi-Fi.",
            )
        }
        zbus::Error::MethodError(name, _, _)
            if name.as_str() == "org.freedesktop.DBus.Error.AccessDenied" =>
        {
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Wi-Fi Direct authorization was denied.",
            )
        }
        _ => failure(err),
    }
}

pub struct Session {
    bus: Connection,
    protocol: u8,
}
impl Session {
    /// Claim the only managed wireless adapter after explicit user interaction.
    /// # Errors
    /// Reports a missing helper, denied permission, busy adapter or failed setup.
    pub async fn open(protocol: u8, host: Option<u64>) -> io::Result<Self> {
        let bus = zbus::connection::Builder::system()
            .method_timeout(Duration::from_secs(100))
            .build()
            .await
            .map_err(failure)?;
        let session = Self { bus, protocol };
        let _: () = session
            .proxy()
            .await?
            .call("AcquireShared", &(protocol, host.unwrap_or_default()))
            .await
            .map_err(setup_error)?;
        Ok(session)
    }
    async fn proxy(&self) -> io::Result<zbus::Proxy<'_>> {
        proxy(&self.bus, NAME, PATH, NAME).await
    }
    /// # Errors
    /// Reports a failed native search or a lost lease.
    pub async fn games(&self) -> io::Result<Vec<Peer>> {
        let peers: Vec<(String, String)> = self
            .proxy()
            .await?
            .call("Games", &())
            .await
            .map_err(failure)?;
        Ok(peers
            .into_iter()
            .filter_map(|(device, name)| {
                Some(Peer {
                    device,
                    advertisement: parse(&name, self.protocol)?,
                })
            })
            .collect())
    }
    /// # Errors
    /// Reports an expired listing, denied admission or missing group address.
    pub async fn join(&self, peer: &Peer) -> io::Result<SocketAddr> {
        let address: String = self
            .proxy()
            .await?
            .call("Join", &(&peer.device, peer.advertisement.id))
            .await
            .map_err(failure)?;
        address.parse().map_err(failure)
    }
    /// # Errors
    /// Reports native formation failure or missing group address.
    pub async fn host(&self, info: &Advertisement) -> io::Result<SocketAddr> {
        let address: String = self
            .proxy()
            .await?
            .call("Host", &(info.port, info.players, info.capacity))
            .await
            .map_err(failure)?;
        address.parse().map_err(failure)
    }
    /// Open one bounded, user-requested push-button enrollment.
    /// # Errors
    /// Reports rejected or expired enrollment.
    pub async fn admit(&self) -> io::Result<()> {
        self.proxy()
            .await?
            .call("Admit", &())
            .await
            .map_err(failure)
    }
}
#[test]
fn discovery_requires_an_exact_nonzero_compatible_tag() {
    let name = tag(150, u64::MAX, 7000, 2, 6);
    let game = parse(&name, 150).unwrap();
    assert_eq!(
        (game.id, game.port, game.players, game.capacity),
        (u64::MAX, 7000, 2, 6)
    );
    assert!(parse(&name, 149).is_none());
    for name in [
        tag(150, 0, 7000, 1, 8),
        tag(150, 1, 0, 1, 8),
        tag(150, 1, 7000, 7, 6),
        "device-1".into(),
        "NFM-96-1".into(),
    ] {
        assert!(parse(&name, 150).is_none());
    }
}
