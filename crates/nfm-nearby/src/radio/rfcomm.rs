//! Bounded, UTF-8 SDP text for the classic Bluetooth service.
use crate::direct::Advertisement;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::io;
pub(super) const MAX_SDP: usize = 1024;
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Presence {
    pub id: u64,
    pub protocol: u8,
    pub room: Option<Advertisement>,
}
impl Presence {
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate(self.protocol)?;
        let text = format!(
            "nfm-bt:{}",
            URL_SAFE_NO_PAD.encode(postcard::to_allocvec(self).map_err(io::Error::other)?)
        );
        if text.len() + 3 > MAX_SDP {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut bytes = vec![0x26]; // SDP text string with a two-byte length.
        bytes.extend(u16::try_from(text.len()).unwrap().to_be_bytes());
        bytes.extend(text.bytes());
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8], protocol: u8) -> io::Result<Self> {
        if !(3..=MAX_SDP).contains(&bytes.len())
            || bytes[0] != 0x26
            || usize::from(u16::from_be_bytes([bytes[1], bytes[2]])) != bytes.len() - 3
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let text = bytes[3..]
            .strip_prefix(b"nfm-bt:")
            .ok_or(io::ErrorKind::InvalidData)?;
        let decoded = URL_SAFE_NO_PAD
            .decode(text)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let (presence, rest): (Self, _) =
            postcard::take_from_bytes(&decoded).map_err(io::Error::other)?;
        if !rest.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        presence.validate(protocol)?;
        Ok(presence)
    }
    fn validate(&self, protocol: u8) -> io::Result<()> {
        if self.id == 0 || self.id >= (1 << 48) || self.protocol != protocol {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(room) = &self.room {
            // A lobby has its own nonce; it is not the physical radio identity.
            if room.protocol != protocol {
                return Err(io::ErrorKind::InvalidData.into());
            }
            room.encode()?;
        }
        Ok(())
    }
}
/// Oldest requests first, with stable tie-breaking. Busy devices cannot starve
/// discovery of later devices when only a few SDP queries may run concurrently.
pub(super) fn due(
    devices: &std::collections::BTreeMap<String, std::time::Instant>,
    pending: &std::collections::BTreeSet<String>,
    slots: usize,
) -> Vec<String> {
    let mut due: Vec<_> = devices
        .iter()
        .filter(|(id, at)| {
            !pending.contains(*id) && at.elapsed() >= std::time::Duration::from_secs(2)
        })
        .collect();
    due.sort_by_key(|(id, at)| (**at, *id));
    due.into_iter()
        .take(slots)
        .map(|(id, _)| id.clone())
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sdp_discovery_preserves_presence_and_rejects_malformed_or_incompatible_records() {
        let room = Advertisement {
            id: 123,
            protocol: 17,
            title: "Local game".into(),
            port: 7000,
            players: 2,
            capacity: 8,
            racing: true,
        };
        let p = Presence {
            id: 42,
            protocol: 17,
            room: Some(room.clone()),
        };
        let bytes = p.encode().unwrap();
        assert!(std::str::from_utf8(&bytes[3..]).is_ok());
        assert_eq!(Presence::decode(&bytes, 17).unwrap().room.unwrap(), room);
        assert!(Presence::decode(&bytes, 18).is_err());
        assert!(Presence::decode(&bytes[..bytes.len() - 1], 17).is_err());
        let mut wrong_type = bytes.clone();
        wrong_type[0] = 0x25;
        assert!(Presence::decode(&wrong_type, 17).is_err());
        assert!(
            Presence {
                id: 0,
                protocol: 17,
                room: None
            }
            .encode()
            .is_err()
        );
        let mut incompatible_room = p.room.unwrap();
        incompatible_room.protocol = 18;
        assert!(
            Presence {
                id: 42,
                protocol: 17,
                room: Some(incompatible_room)
            }
            .encode()
            .is_err()
        );
        let hidden = Presence {
            id: 123,
            protocol: 17,
            room: None,
        };
        assert!(
            Presence::decode(&hidden.encode().unwrap(), 17)
                .unwrap()
                .room
                .is_none()
        );
    }
    #[test]
    fn bounded_sdp_queries_rotate_through_all_devices() {
        use std::{
            collections::{BTreeMap, BTreeSet},
            time::{Duration, Instant},
        };
        let old = Instant::now().checked_sub(Duration::from_secs(3)).unwrap();
        let mut devices = (0..12)
            .map(|i| (format!("device-{i:02}"), old))
            .collect::<BTreeMap<_, _>>();
        let mut seen = BTreeSet::new();
        for _ in 0..3 {
            for id in due(&devices, &BTreeSet::new(), 4) {
                devices.insert(id.clone(), Instant::now());
                seen.insert(id);
            }
        }
        assert_eq!(seen.len(), 12);
        assert_eq!(due(&devices, &BTreeSet::new(), 4), [] as [String; 0]);
    }
}
