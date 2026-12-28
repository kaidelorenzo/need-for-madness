//! User-entered endpoints: syntax checks are synchronous, DNS is not.
use crate::{Error, Result};
use futures::FutureExt;
use std::net::{IpAddr, SocketAddr};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Address {
    Socket(SocketAddr),
    Host { name: String, port: u16 },
}
impl Address {
    /// IPv6 ports use brackets; bare IPv6 always uses the supplied default port.
    /// # Errors
    /// Rejects malformed endpoint syntax, unspecified IPs, and zero ports.
    /// Hostname validity is left to the resolver.
    pub fn parse(value: &str, default_port: u16) -> Result<Self> {
        let value = value.trim();
        if let Ok(address) = value.parse::<SocketAddr>() {
            return Self::socket(address);
        }
        let bare = value
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(value);
        if let Ok(ip) = bare.parse::<IpAddr>() {
            return Self::socket(SocketAddr::new(ip, default_port));
        }
        let (host, port) = match value.split_once(':') {
            Some((host, port)) => (
                host,
                port.parse::<u16>()
                    .map_err(|_| Error::Setup("port must be 1..65535"))?,
            ),
            None => (value, default_port),
        };
        // Validate only the endpoint envelope here. DNS naming and lookup belong
        // to the operating system through Tokio, including local naming schemes.
        if port == 0
            || host.is_empty()
            || host.contains([':', '/', '[', ']'])
            || host.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(Error::Setup(
                "enter a host and optional port; use [IPv6]:port",
            ));
        }
        Ok(Self::Host {
            name: host.to_owned(),
            port,
        })
    }
    fn socket(address: SocketAddr) -> Result<Self> {
        if !crate::config::reachable(address) {
            return Err(Error::Setup("enter a reachable address and nonzero port"));
        }
        Ok(Self::Socket(address))
    }
    /// Connect using Tokio's resolver and address fallback.
    /// # Errors
    /// Reports runtime initialization failure.
    pub fn connect(self) -> Result<Connecting> {
        Ok(Connecting(nfm_runtime::spawn(async move {
            let stream = match self {
                Self::Socket(address) => nfm_runtime::connect(address, false).await,
                Self::Host { name, port } => nfm_runtime::connect_host(name, port).await,
            }?;
            Ok(stream.into())
        })?))
    }
}

fn connection_timeout(address: crate::link::Route) -> std::time::Duration {
    let service = std::time::Duration::from_secs(10);
    // An explicit join can spend the full radio invitation waiting for
    // pairing before the host gets a chance to accept the lobby stream.
    #[cfg(feature = "nearby")]
    if address.native() {
        return nfm_nearby::radio::INVITE_TIMEOUT + service;
    }
    #[cfg(not(feature = "nearby"))]
    let _ = address;
    service
}

pub struct Connecting(nfm_runtime::Task<std::io::Result<crate::link::Stream>>);
impl Connecting {
    /// Native invitations and reliable service opening have a bounded lifetime.
    /// # Errors
    /// Reports failure to start the I/O task.
    pub fn on_network(network: crate::link::Network, address: crate::link::Route) -> Result<Self> {
        Ok(Self(nfm_runtime::spawn(async move {
            let timeout = connection_timeout(address);
            let opening = network.connect(address, false);
            futures::pin_mut!(opening);
            match futures::future::select(opening, Box::pin(nfm_runtime::sleep(timeout))).await {
                futures::future::Either::Left((result, _)) => result,
                futures::future::Either::Right(_) if address.native() => Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "Timed out opening the nearby lobby. Check that the host is still in the lobby, then go back and retry.",
                )),
                futures::future::Either::Right(_) => Err(std::io::ErrorKind::TimedOut.into()),
            }
        })?))
    }

    /// Connect discovered addresses in order; each attempt uses the ordinary
    /// bounded runtime connection policy. Preserve IPv6 interface scopes.
    /// # Errors
    /// Rejects empty/oversized lists, invalid endpoints or executor failure.
    pub fn candidates(addresses: Vec<SocketAddr>) -> Result<Self> {
        Self::candidates_from(addresses, None)
    }
    /// # Errors
    /// Rejects invalid endpoints or failure to start the connection task.
    pub fn candidates_from(addresses: Vec<SocketAddr>, local: Option<SocketAddr>) -> Result<Self> {
        if addresses.is_empty()
            || addresses.len() > 16
            || addresses.iter().any(|a| !crate::config::reachable(*a))
        {
            return Err(Error::Setup("invalid discovered endpoints"));
        }
        Ok(Self(nfm_runtime::spawn(async move {
            let network = match local {
                Some(ip) => crate::link::Network::Wifi(crate::link::Wifi::client(ip)?),
                None => crate::link::Network::Ip,
            };
            let mut last = std::io::ErrorKind::NotFound.into();
            for address in addresses {
                match network.connect(address.into(), local.is_some()).await {
                    Ok(stream) => return Ok(stream),
                    Err(error) => last = error,
                }
            }
            Err(last)
        })?))
    }
    /// Poll once without blocking the game loop. Consume the result only once.
    pub fn poll(&mut self) -> Option<Result<crate::link::Stream>> {
        (&mut self.0)
            .now_or_never()
            .map(|result| result.map_err(Error::from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "nearby")]
    #[test]
    fn native_join_allows_pairing_before_the_service_timeout() {
        let native = crate::NativeAddress {
            node: 42,
            port: 7000,
        };
        let ip = SocketAddr::from(([127, 0, 0, 1], 7000));
        assert_eq!(
            connection_timeout(ip.into()),
            std::time::Duration::from_secs(10)
        );
        assert_eq!(
            connection_timeout(native.into()),
            nfm_nearby::radio::INVITE_TIMEOUT + connection_timeout(ip.into())
        );
    }

    #[test]
    fn literals_and_domains_use_the_selected_modes_default_port() {
        for port in [3456, 7000] {
            for value in ["127.0.0.1", "::1", "[::1]"] {
                let Address::Socket(address) = Address::parse(value, port).unwrap() else {
                    panic!("literal");
                };
                assert_eq!(address.port(), port);
            }
            assert_eq!(
                Address::parse("localhost", port).unwrap(),
                Address::Host {
                    name: "localhost".into(),
                    port
                }
            );
        }
        assert_eq!(
            Address::parse(" [::1]:4567 ", 7000).unwrap(),
            Address::Socket("[::1]:4567".parse().unwrap())
        );
        assert_eq!(
            Address::parse("race.example.org:4567", 7000).unwrap(),
            Address::Host {
                name: "race.example.org".into(),
                port: 4567
            }
        );
        assert!(Address::parse("race.example.org.", 7000).is_ok());
    }
    #[test]
    fn invalid_syntax_does_not_need_dns() {
        for value in [
            "",
            "0.0.0.0",
            "::",
            "[::]:7000",
            "[::1]:0",
            "localhost:0",
            "host:65536",
            "https://host",
            "foo bar",
            "[::oops]",
            "foo:12:34",
        ] {
            assert!(Address::parse(value, 7000).is_err(), "{value}");
        }
    }
    #[test]
    fn localhost_connects_using_tokios_address_fallback() {
        let listener = nfm_runtime::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut lookup = Address::parse(&format!("localhost:{port}"), 7000)
            .unwrap()
            .connect()
            .unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(result) = lookup.poll() {
                let address = result.unwrap().peer_addr().unwrap();
                assert!(address.socket().unwrap().ip().is_loopback());
                assert_eq!(address.port(), port);
                break;
            }
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
    }
    #[test]
    fn discovered_addresses_fall_back_to_the_reachable_listener() {
        let listener = nfm_runtime::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let unavailable = closed.local_addr().unwrap();
        drop(closed);
        let expected = listener.local_addr().unwrap();
        let mut connecting = Connecting::candidates(vec![unavailable, expected]).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(result) = connecting.poll() {
                assert_eq!(result.unwrap().peer_addr().unwrap(), expected);
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
    #[test]
    fn invalid_candidate_lists_are_rejected_before_starting_io() {
        let endpoint = "127.0.0.1:3456".parse().unwrap();
        for addresses in [
            vec![],
            vec![endpoint; 17],
            vec!["0.0.0.0:3456".parse().unwrap()],
            vec!["127.0.0.1:0".parse().unwrap()],
        ] {
            assert!(Connecting::candidates(addresses).is_err());
        }
    }
}
