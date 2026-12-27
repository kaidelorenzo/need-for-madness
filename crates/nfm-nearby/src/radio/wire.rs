//! Bluetooth stream framing and identity handshake shared by all native adapters.
use super::MAX_MESSAGE;
use bytes::{Bytes, BytesMut};
use futures::{Sink, SinkExt, Stream, StreamExt};
use std::{io, time::Duration};
use tokio_util::codec::LengthDelimitedCodec;
pub(super) fn codec() -> LengthDelimitedCodec {
    LengthDelimitedCodec::builder()
        .length_field_length(2)
        .little_endian()
        .max_frame_length(MAX_MESSAGE)
        .new_codec()
}
pub(super) struct Opened<W> {
    pub id: u64,
    pub outbound: bool,
    pub wire: W,
}
pub(super) async fn bounded<T>(future: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    bounded_for(Duration::from_secs(10), future).await
}
pub(super) async fn bounded_for<T>(
    timeout: Duration,
    future: impl Future<Output = io::Result<T>>,
) -> io::Result<T> {
    futures::pin_mut!(future);
    match futures::future::select(future, Box::pin(nfm_runtime::sleep(timeout))).await {
        futures::future::Either::Left((result, _)) => result,
        futures::future::Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
    }
}
pub(super) async fn handshake<W>(
    mut wire: W,
    own: u64,
    protocol: u8,
    expected: Option<u64>,
    outbound: bool,
) -> io::Result<Opened<W>>
where
    W: Sink<Bytes, Error = io::Error> + Stream<Item = io::Result<BytesMut>> + Unpin,
{
    let mut hello = [0; 13];
    hello[..4].copy_from_slice(b"NFMB");
    hello[4] = protocol;
    hello[5..].copy_from_slice(&own.to_le_bytes());
    wire.send(Bytes::copy_from_slice(&hello)).await?;
    let remote = wire.next().await.ok_or(io::ErrorKind::UnexpectedEof)??;
    if remote.len() != hello.len() || remote[..5] != hello[..5] {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let id = u64::from_le_bytes(remote[5..].try_into().unwrap());
    if id == 0 || id >= (1 << 48) || id == own || expected.is_some_and(|e| e != id) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Opened { id, outbound, wire })
}
