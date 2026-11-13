//! A 10-byte payload plus a 128-bit Service Data AD and flags fits legacy BLE.
use crate::direct::Advertisement;
use std::{collections::BTreeMap, io};
use uuid::Uuid;
pub(super) const GAME: Uuid = Uuid::from_u128(0x883291e3_f316_48df_921e_7b67118fead1);
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Beacon {
    pub id: u64,
    pub psm: u16,
    pub protocol: u8,
    pub listed: bool,
    pub racing: bool,
    pub players: u8,
    pub capacity: u8,
    pub bootstrap: bool,
}
impl Beacon {
    pub fn encode(&self) -> [u8; 10] {
        let mut bytes = [0; 10];
        bytes[..6].copy_from_slice(&self.id.to_le_bytes()[..6]);
        bytes[6] = u8::try_from(self.psm).expect("LE dynamic PSM");
        bytes[7] = self.protocol;
        let flags = u16::from(self.listed)
            | (u16::from(self.racing) << 1)
            | (u16::from(self.bootstrap) << 2)
            | (u16::from(self.players.saturating_sub(1) & 7) << 3)
            | (u16::from(self.capacity.saturating_sub(1) & 7) << 6);
        bytes[8..10].copy_from_slice(&flags.to_le_bytes());
        bytes
    }
    pub fn decode(bytes: &[u8], uuid: Uuid, protocol: u8) -> io::Result<Self> {
        if bytes.len() != 10 || bytes[7] != protocol || uuid != GAME {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut id = [0; 8];
        id[..6].copy_from_slice(&bytes[..6]);
        let flags = u16::from_le_bytes([bytes[8], bytes[9]]);
        if flags & !0x1ff != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let value = Self {
            id: u64::from_le_bytes(id),
            psm: u16::from(bytes[6]),
            protocol,
            listed: flags & 1 != 0,
            racing: flags & 2 != 0,
            players: u8::try_from((flags >> 3) & 7).unwrap() + 1,
            capacity: u8::try_from((flags >> 6) & 7).unwrap() + 1,
            bootstrap: flags & 4 != 0,
        };
        if value.id == 0 || !(0x80..=0xff).contains(&value.psm) || value.players > value.capacity {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(value)
    }
    pub fn properties(&self, name: Option<String>) -> BTreeMap<String, String> {
        let info = Advertisement {
            id: self.id,
            protocol: self.protocol,
            title: name.filter(|s| s.starts_with("NFM ")).map_or_else(
                || format!("Bluetooth game {:012x}", self.id),
                |s| s[4..].chars().take(64).collect(),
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
    fn beacon_fits_legacy_advertising_and_preserves_room_status() {
        for players in 1..=8 {
            let b = Beacon {
                id: (1 << 48) - 1,
                psm: 129,
                protocol: 144,
                listed: true,
                racing: true,
                players,
                capacity: 8,
                bootstrap: false,
            };
            assert_eq!(b.encode().len() + 18 + 3, 31);
            assert_eq!(Beacon::decode(&b.encode(), GAME, 144).unwrap(), b);
            assert!(Beacon::decode(&b.encode(), GAME, 143).is_err());
            assert!(Beacon::decode(&b.encode()[..9], GAME, 144).is_err());
            let props = b.properties(Some("NFM Local race".into()));
            assert_eq!(
                Advertisement::from_properties(&props, 144).unwrap().players,
                players
            );
        }
    }
}
