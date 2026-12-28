//! bluest 0.7 delegates Linux writes to bluer 0.17's default `WriteOp::Command`.
//! Both OPEN and DATA need an ATT response, so specify Request explicitly.
use super::{DATA, GAME, OPEN};
use bluer::gatt::{
    WriteOp,
    remote::{Characteristic, CharacteristicWriteRequest},
};
use std::io;

#[derive(Clone)]
pub(super) struct Writer(Characteristic);

fn request() -> CharacteristicWriteRequest {
    CharacteristicWriteRequest {
        op_type: WriteOp::Request,
        ..Default::default()
    }
}

impl Writer {
    pub async fn write(&self, bytes: &[u8]) -> bluer::Result<()> {
        self.0.write_ext(bytes, &request()).await
    }
    pub async fn max_write_len_async(&self) -> bluer::Result<usize> {
        Ok(self.0.mtu().await?.saturating_sub(3))
    }
}

pub(super) async fn writers(device: &bluest::Device) -> io::Result<(Writer, Writer)> {
    let address = device
        .id()
        .to_string()
        .parse::<bluer::Address>()
        .map_err(io::Error::other)?;
    let session = bluer::Session::new().await.map_err(io::Error::other)?;
    let adapter = session.default_adapter().await.map_err(io::Error::other)?;
    let peer = adapter.device(address).map_err(io::Error::other)?;
    for service in peer.services().await.map_err(io::Error::other)? {
        if service.uuid().await.map_err(io::Error::other)? != GAME {
            continue;
        }
        let (mut open, mut data) = (None, None);
        for attr in service.characteristics().await.map_err(io::Error::other)? {
            match attr.uuid().await.map_err(io::Error::other)? {
                OPEN => open = Some(Writer(attr)),
                DATA => data = Some(Writer(attr)),
                _ => {}
            }
        }
        return open
            .zip(data)
            .ok_or_else(|| io::Error::other("Bluetooth game write characteristics missing"));
    }
    Err(io::Error::other("Bluetooth game service missing"))
}

#[test]
fn game_writes_require_att_responses() {
    assert!(matches!(request().op_type, WriteOp::Request));
}
