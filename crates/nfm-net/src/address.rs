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
    /// Rejects malformed hosts, unspecified addresses, and zero ports.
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
        let name = host.strip_suffix('.').unwrap_or(host);
        if port == 0
            || name.is_empty()
            || name.len() > 253
            || name.split('.').any(|label| {
                label.is_empty()
                    || label.len() > 63
                    || !label.starts_with(|c: char| c.is_ascii_alphanumeric())
                    || !label.ends_with(|c: char| c.is_ascii_alphanumeric())
                    || !label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            || name.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        {
            return Err(Error::Setup(
                "enter a hostname or IP address; use [IPv6]:port for an IPv6 port",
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
    /// Start resolving on the shared I/O runtime.
    /// # Errors
    /// Reports runtime initialization failure.
    pub fn resolve(self) -> Result<Resolution> {
        Ok(Resolution(nfm_runtime::spawn(async move {
            let addresses = match self {
                Self::Socket(address) => vec![address],
                Self::Host { name, port } => nfm_runtime::resolve(name, port).await?,
            };
            // Prefer IPv4 for dual-stack names: the default dedicated listener is IPv4.
            let mut addresses: Vec<_> = addresses
                .into_iter()
                .filter(|a| crate::config::reachable(*a))
                .collect();
            addresses.sort_by_key(SocketAddr::is_ipv6);
            addresses.dedup();
            addresses
                .into_iter()
                .next()
                .ok_or_else(|| std::io::Error::other("hostname resolved to no reachable addresses"))
        })?))
    }
}

pub struct Resolution(nfm_runtime::Task<std::io::Result<SocketAddr>>);
impl Resolution {
    /// Poll once without blocking the game loop. Consume the result only once.
    pub fn poll(&mut self) -> Option<Result<SocketAddr>> {
        (&mut self.0)
            .now_or_never()
            .map(|result| result.map_err(Error::from))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            "-host",
            "host-",
            "a..b",
            "256.300.1.1",
            "[::oops]",
            "foo:12:34",
        ] {
            assert!(Address::parse(value, 7000).is_err(), "{value}");
        }
    }
    #[test]
    fn localhost_resolves_without_external_dns() {
        let mut lookup = Address::parse("localhost:3456", 7000)
            .unwrap()
            .resolve()
            .unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            if let Some(result) = lookup.poll() {
                let address = result.unwrap();
                assert!(address.ip().is_loopback());
                assert_eq!(address.port(), 3456);
                break;
            }
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
    }
}
