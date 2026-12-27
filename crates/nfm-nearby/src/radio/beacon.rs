//! A shared 128-bit service advertisement and compact local-name scan response.
use crate::direct::Advertisement;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use std::{collections::BTreeMap, io};
use uuid::Uuid;
pub(super) const GAME: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead1);
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Beacon {
    pub id: u64,
    pub protocol: u8,
    pub listed: bool,
    pub racing: bool,
    pub players: u8,
    pub capacity: u8,
    pub bootstrap: bool,
}
impl Beacon {
    pub fn from_scan(data: &bluest::AdvertisementData, protocol: u8) -> Option<Self> {
        // bluest 0.7 on Windows reads 128-bit service data UUIDs as raw
        // packet bytes, in reverse order from the canonical UUID.
        let bytes = data.service_data.get(&GAME).or_else(|| {
            data.service_data
                .get(&Uuid::from_u128(GAME.as_u128().swap_bytes()))
        });
        // BlueZ may cache an old local name or substitute a device alias.
        // Never let a stale name override a current (even incompatible) beacon.
        match bytes {
            Some(bytes) => Self::decode(bytes, GAME, protocol).ok(),
            None => Self::from_name(data.local_name.as_deref()?, protocol).ok(),
        }
    }
    /// `CoreBluetooth` permits local names and service UUIDs, but not arbitrary
    /// service-data advertisements. The same bounded beacon fits its scan response.
    #[cfg(any(target_os = "linux", target_vendor = "apple", test))]
    pub fn local_name(&self, title: &str) -> String {
        let mut name = format!("NFMB-{}", URL_SAFE_NO_PAD.encode(self.encode()));
        for ch in std::iter::once(' ').chain(title.chars()) {
            if name.len() + ch.len_utf8() > 26 {
                break;
            }
            name.push(ch);
        }
        name
    }
    pub fn from_name(name: &str, protocol: u8) -> io::Result<Self> {
        let encoded = name
            .strip_prefix("NFMB-")
            .ok_or(io::ErrorKind::InvalidData)?
            .split(' ')
            .next()
            .unwrap();
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| io::ErrorKind::InvalidData)?;
        Self::decode(&bytes, GAME, protocol)
    }
    pub fn encode(&self) -> [u8; 9] {
        let mut bytes = [0; 9];
        bytes[..6].copy_from_slice(&self.id.to_le_bytes()[..6]);
        bytes[6] = self.protocol;
        let flags = u16::from(self.listed)
            | (u16::from(self.racing) << 1)
            | (u16::from(self.bootstrap) << 2)
            | (u16::from(self.players.saturating_sub(1) & 7) << 3)
            | (u16::from(self.capacity.saturating_sub(1) & 7) << 6);
        bytes[7..9].copy_from_slice(&flags.to_le_bytes());
        bytes
    }
    pub fn decode(bytes: &[u8], uuid: Uuid, protocol: u8) -> io::Result<Self> {
        if bytes.len() != 9 || bytes[6] != protocol || uuid != GAME {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut id = [0; 8];
        id[..6].copy_from_slice(&bytes[..6]);
        let flags = u16::from_le_bytes([bytes[7], bytes[8]]);
        if flags & !0x1ff != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let value = Self {
            id: u64::from_le_bytes(id),
            protocol,
            listed: flags & 1 != 0,
            racing: flags & 2 != 0,
            players: u8::try_from((flags >> 3) & 7).unwrap() + 1,
            capacity: u8::try_from((flags >> 6) & 7).unwrap() + 1,
            bootstrap: flags & 4 != 0,
        };
        if value.id == 0 || value.players > value.capacity {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(value)
    }
    pub fn properties(&self, name: Option<String>) -> BTreeMap<String, String> {
        let info = Advertisement {
            id: self.id,
            protocol: self.protocol,
            title: name
                .and_then(|s| {
                    s.strip_prefix("NFMB-")
                        .and_then(|s| s.split_once(' '))
                        .map(|(_, title)| title.to_owned())
                })
                .filter(|s| !s.trim().is_empty())
                .map_or_else(
                    || format!("Bluetooth game {:012x}", self.id),
                    |s| s.chars().take(64).collect(),
                ),
            port: if self.bootstrap {
                crate::bootstrap::PORT
            } else {
                7000
            },
            players: self.players,
            capacity: self.capacity,
            racing: self.racing,
        };
        let mut properties = info.properties();
        if self.bootstrap {
            properties.insert("bootstrap".into(), "1".into());
        }
        properties
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_data_needs_no_uuid_list_or_fresh_device_name() {
        let room = Beacon {
            id: 12,
            protocol: 3,
            listed: true,
            players: 2,
            capacity: 8,
            racing: false,
            bootstrap: false,
        };
        let hidden = Beacon {
            listed: false,
            ..room.clone()
        };
        let mut scan = bluest::AdvertisementData {
            services: vec![],
            service_data: std::collections::HashMap::new(),
            local_name: None,
            manufacturer_data: None,
            tx_power_level: None,
            is_connectable: true,
        };
        for uuid in [GAME, Uuid::from_bytes(GAME.as_u128().to_le_bytes())] {
            scan.service_data = [(uuid, room.encode().to_vec())].into();
            assert_eq!(Beacon::from_scan(&scan, 3), Some(room.clone()));
            scan.local_name = Some(room.local_name("Old name"));
            scan.service_data.insert(uuid, hidden.encode().to_vec());
            assert_eq!(Beacon::from_scan(&scan, 3), Some(hidden.clone()));
            scan.service_data.insert(uuid, vec![0]);
            assert_eq!(Beacon::from_scan(&scan, 3), None);
        }
        scan.service_data.clear();
        assert_eq!(Beacon::from_scan(&scan, 3), Some(room));
        assert_eq!(Beacon::from_scan(&scan, 4), None);
    }
    #[test]
    fn beacon_fits_legacy_advertising_and_preserves_room_status() {
        for players in 1..=8 {
            let b = Beacon {
                id: (1 << 48) - 1,
                protocol: 144,
                listed: true,
                racing: true,
                players,
                capacity: 8,
                bootstrap: players % 2 == 0,
            };
            let name = b.local_name("Local race ééé");
            assert!(name.len() <= 26);
            assert_eq!(Beacon::from_name(&name, 144).unwrap(), b);
            assert!(Beacon::from_name(&name, 143).is_err());
            assert!(Beacon::from_name(&name[..16], 144).is_err());
            assert!(name.len() + 2 <= 31); // Local name in scan response.
            assert_eq!(Beacon::decode(&b.encode(), GAME, 144).unwrap(), b);
            assert!(Beacon::decode(&b.encode(), GAME, 143).is_err());
            assert!(Beacon::decode(&b.encode()[..8], GAME, 144).is_err());
            let decoded = Beacon::from_name(&name, 144).unwrap();
            let props = decoded.properties(Some(name));
            assert_eq!(props.contains_key("bootstrap"), b.bootstrap);
            if b.bootstrap {
                assert_eq!(
                    Advertisement::from_properties(&props, 144).unwrap().port,
                    crate::bootstrap::PORT
                );
            }
            assert_eq!(
                Advertisement::from_properties(&props, 144).unwrap().players,
                players
            );
        }
    }
}
