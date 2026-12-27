//! Small, versioned hotspot join details, sent only over a connected Bluetooth link.
use serde::{Deserialize, Serialize};
use std::{io, net::SocketAddr};
pub const PORT: u16 = 7001;
pub const MAX_BYTES: usize = 1024;
#[derive(Clone, Serialize, Deserialize)]
pub struct Credentials {
    pub ssid: String,
    pub password: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Details {
    pub protocol: u8,
    pub credentials: Credentials,
    pub endpoint: SocketAddr,
}
impl Details {
    /// # Errors
    /// Rejects malformed Wi-Fi credentials, invalid endpoints or oversized data.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let bytes = postcard::to_allocvec(self).map_err(io::Error::other)?;
        if bytes.len() > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
    /// # Errors
    /// Rejects unsupported protocols, malformed or trailing data before Wi-Fi setup.
    pub fn decode(bytes: &[u8], protocol: u8) -> io::Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (details, tail): (Self, _) =
            postcard::take_from_bytes(bytes).map_err(io::Error::other)?;
        if details.protocol != protocol || !tail.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        details.validate()?;
        Ok(details)
    }
    fn validate(&self) -> io::Result<()> {
        self.credentials.validate()?;
        if self.endpoint.port() == 0
            || self.endpoint.ip().is_unspecified()
            || self.endpoint.ip().is_multicast()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
impl Credentials {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub(crate) fn generate(id: u64) -> io::Result<Self> {
        let mut entropy = [0; 16];
        getrandom::fill(&mut entropy).map_err(io::Error::other)?;
        Ok(Self {
            ssid: format!("NFM-{id:012x}"),
            password: hex::encode(entropy),
        })
    }

    /// # Errors
    /// Requires a valid SSID and an ASCII WPA2 passphrase.
    pub fn validate(&self) -> io::Result<()> {
        if self.ssid.is_empty()
            || self.ssid.len() > 32
            || self.ssid.chars().any(char::is_control)
            || !(8..=63).contains(&self.password.len())
            || !self.password.is_ascii()
            || self.password.chars().any(char::is_control)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
#[cfg(any(target_os = "windows", target_os = "macos"))]
mod client;

#[cfg(any(target_os = "windows", all(test, target_os = "linux")))]
mod publisher;

/// Start a temporary hotspot. Poll the returned future while serving the
/// details over Bluetooth. Dropping it releases the native hotspot.
/// # Errors
/// Reports unavailable hardware, denied activation or missing IP configuration.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub async fn host(
    id: u64,
    port: u16,
    protocol: u8,
) -> io::Result<(
    Details,
    impl Future<Output = io::Result<()>> + Send + 'static,
)> {
    #[cfg(target_os = "linux")]
    let (lease, credentials, endpoint) = crate::wifi::Lease::host(id, port).await?;
    #[cfg(target_os = "windows")]
    let (lease, credentials, endpoint) = publisher::start(id, port).await?;
    let details = Details {
        protocol,
        credentials,
        endpoint,
    };
    details.validate()?;
    Ok((details, async move {
        #[cfg(target_os = "linux")]
        {
            let _lease = lease;
            futures::future::pending().await
        }
        #[cfg(target_os = "windows")]
        lease.monitor().await
    }))
}

/// Return the lease and the selected adapter’s local address. Retain the lease through the race.
/// # Errors
/// Reports invalid setup data, permission, association or IP configuration errors.
pub async fn join(details: &Details) -> io::Result<(impl Send + 'static, std::net::IpAddr)> {
    details.validate()?;
    #[cfg(target_os = "linux")]
    {
        let lease = crate::wifi::Lease::join(&details.credentials).await?;
        let local = lease.local_address().await?;
        Ok((lease, local))
    }
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    return client::join(details).await;
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    Err::<((), std::net::IpAddr), _>(io::ErrorKind::Unsupported.into())
}

#[cfg(any(test, target_os = "windows", target_os = "macos"))]
fn on_subnet(local: std::net::Ipv4Addr, prefix: u8, host: std::net::Ipv4Addr) -> bool {
    // Use the address's own prefix. Windows also enumerates host routes.
    if !(1..=32).contains(&prefix) {
        return false;
    }
    let mask = std::net::Ipv4Addr::from(u32::MAX << (32 - prefix));
    !local.is_unspecified()
        && !local.is_link_local()
        && local != host
        && local & mask == host & mask
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn join_details_are_bounded_versioned_and_credentials_never_appear_in_errors() {
        let details = Details {
            protocol: 144,
            credentials: Credentials {
                ssid: "NFM nearby".into(),
                password: "a-random-passphrase".into(),
            },
            endpoint: "10.42.0.1:7000".parse().unwrap(),
        };
        let bytes = details.encode().unwrap();
        assert_eq!(
            Details::decode(&bytes, 144).unwrap().endpoint,
            details.endpoint
        );
        assert!(Details::decode(&bytes, 143).is_err());
        assert!(Details::decode(&[bytes, vec![0]].concat(), 144).is_err());
        assert!(Details::decode(&vec![0; MAX_BYTES + 1], 144).is_err());
        let bad = Credentials {
            password: "secret".into(),
            ..details.credentials
        };
        let error = bad.validate().unwrap_err().to_string();
        assert!(!error.contains("secret"));
    }

    #[test]
    fn wait_for_an_address_on_the_hotspot_subnet() {
        let host = "10.42.0.1".parse().unwrap();
        let prefix = 24;
        for invalid in [0, 33] {
            assert!(!on_subnet("10.42.0.8".parse().unwrap(), invalid, host));
        }
        for address in ["0.0.0.0", "169.254.1.1", "10.42.1.2", "10.42.0.1"] {
            assert!(!on_subnet(address.parse().unwrap(), prefix, host));
        }
        assert!(on_subnet("10.42.0.8".parse().unwrap(), prefix, host));
    }
}
