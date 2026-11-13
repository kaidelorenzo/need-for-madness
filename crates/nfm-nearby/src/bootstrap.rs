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
}
