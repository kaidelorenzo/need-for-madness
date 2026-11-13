//! Wi-Fi Direct establishes an IP link; race traffic keeps using TCP/UDP.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use std::io;

pub mod asp;

/// Shared native service name on Windows and Linux, including the game protocol.
#[must_use]
pub fn service_name(protocol: u8) -> String {
    format!("org.needformadness.casual.v{protocol}")
}

pub const MAX_SERVICE_INFO: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advertisement {
    pub id: u64,
    pub protocol: u8,
    pub title: String,
    pub port: u16,
    pub players: u8,
    pub capacity: u8,
    pub racing: bool,
}
impl Advertisement {
    /// ASP service information must survive both `WinRT` buffers and Linux's
    /// quoted UTF-8 control interface. Raw postcard can contain NUL and quotes.
    /// # Errors
    /// Rejects invalid advertisements and oversized service information.
    pub fn service_info(&self) -> io::Result<String> {
        let info = format!("nfm:{}", URL_SAFE_NO_PAD.encode(self.encode()?));
        if info.len() > MAX_SERVICE_INFO {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(info)
    }

    /// # Errors
    /// Rejects malformed, oversized or incompatible native service information.
    pub fn from_service_info(bytes: &[u8], protocol: u8) -> io::Result<Self> {
        if bytes.len() > MAX_SERVICE_INFO {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let encoded = bytes
            .strip_prefix(b"nfm:")
            .ok_or(io::ErrorKind::InvalidData)?;
        let decoded = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
        Self::decode(&decoded, protocol)
    }

    /// # Errors
    /// Rejects oversized or malformed native discovery metadata.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        postcard::to_allocvec(self).map_err(io::Error::other)
    }
    /// # Errors
    /// Rejects unsupported protocols and untrusted/oversized discovery metadata.
    pub fn decode(bytes: &[u8], protocol: u8) -> io::Result<Self> {
        if bytes.len() > 512 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let (value, rest): (Self, _) =
            postcard::take_from_bytes(bytes).map_err(io::Error::other)?;
        if !rest.is_empty() || value.protocol != protocol {
            return Err(io::ErrorKind::InvalidData.into());
        }
        value.validate()?;
        Ok(value)
    }
    #[must_use]
    pub fn properties(&self) -> std::collections::BTreeMap<String, String> {
        [
            ("id", self.id.to_string()),
            ("version", self.protocol.to_string()),
            ("title", self.title.clone()),
            ("port", self.port.to_string()),
            ("players", self.players.to_string()),
            ("capacity", self.capacity.to_string()),
            ("racing", u8::from(self.racing).to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v))
        .collect()
    }
    /// # Errors
    /// Rejects malformed native service descriptions and unsupported game versions.
    pub fn from_properties(
        props: &std::collections::BTreeMap<String, String>,
        protocol: u8,
    ) -> io::Result<Self> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidData);
        if props.len() > 8 || props.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>() > 512 {
            return Err(invalid());
        }
        let value = Self {
            id: props
                .get("id")
                .ok_or_else(invalid)?
                .parse()
                .map_err(|_| invalid())?,
            protocol: props
                .get("version")
                .ok_or_else(invalid)?
                .parse()
                .map_err(|_| invalid())?,
            title: props.get("title").ok_or_else(invalid)?.clone(),
            port: props
                .get("port")
                .ok_or_else(invalid)?
                .parse()
                .map_err(|_| invalid())?,
            players: props
                .get("players")
                .ok_or_else(invalid)?
                .parse()
                .map_err(|_| invalid())?,
            capacity: props
                .get("capacity")
                .ok_or_else(invalid)?
                .parse()
                .map_err(|_| invalid())?,
            racing: match props.get("racing").map(String::as_str) {
                Some("0") => false,
                Some("1") => true,
                _ => return Err(invalid()),
            },
        };
        if value.protocol != protocol {
            return Err(invalid());
        }
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> io::Result<()> {
        if self.id == 0
            || self.port == 0
            || !(2..=8).contains(&self.capacity)
            || self.players > self.capacity
            || self.title.trim().is_empty()
            || self.title.len() > 192
            || self.title.chars().count() > 64
            || self.title.chars().any(char::is_control)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub struct Peer {
    pub device: String,
    pub advertisement: Advertisement,
}
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::{Host, Lease, connect, discover};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_discovery_metadata_is_bounded_and_protocol_checked() {
        let a = Advertisement {
            id: 4,
            protocol: 42,
            title: "Local race".into(),
            port: 7000,
            players: 2,
            capacity: 7,
            racing: false,
        };
        let bytes = a.encode().unwrap();
        assert_eq!(
            Advertisement::from_properties(&a.properties(), 42).unwrap(),
            a
        );
        assert!(Advertisement::from_properties(&a.properties(), 43).is_err());
        assert!(Advertisement::from_properties(&std::collections::BTreeMap::new(), 42).is_err());
        assert_eq!(Advertisement::decode(&bytes, 42).unwrap(), a);
        assert!(Advertisement::decode(&bytes, 43).is_err());
        assert!(Advertisement::decode(&vec![0; 513], 42).is_err());
        assert!(Advertisement::decode(&[bytes, vec![0]].concat(), 42).is_err());
        for title in [String::new(), "a".repeat(65), "a\nb".into()] {
            assert!(Advertisement { title, ..a.clone() }.encode().is_err());
        }
    }
}
