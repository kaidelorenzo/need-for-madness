//! Hotspot setup reuses the existing bounded/versioned control codec.
//! Credentials never enter discovery, manifests, rollback or saved preferences.
use super::{Hub, Listener, Stream};
use crate::NativeAddress;
use futures::{FutureExt, StreamExt, stream::FuturesUnordered};
use nfm_nearby::bootstrap::{Details, MAX_BYTES, PORT};
use std::io;
#[derive(serde::Serialize, serde::Deserialize)]
enum Frame {
    Request(u8),
    Reply(Details),
}
type Channel = crate::control::Channel<Frame, b'H', MAX_BYTES>;
pub struct Service {
    _task: nfm_runtime::Task<()>,
}
/// # Errors
/// Reports an occupied setup port, invalid details or executor creation failure.
pub fn serve(hub: &Hub, details: &Details) -> io::Result<Service> {
    let listener = hub.listen(PORT)?;
    details.encode()?;
    let details = details.clone();
    let task = nfm_runtime::spawn(async move {
        let _ = run(listener, details).await;
    })?;
    Ok(Service { _task: task })
}
async fn run(mut listener: Listener, details: Details) -> io::Result<()> {
    let mut replies = FuturesUnordered::<futures::future::BoxFuture<'static, ()>>::new();
    loop {
        enum Next {
            Accepted(io::Result<Stream>),
            Finished,
        }
        let next = {
            let accepting = async {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => return Ok::<_, io::Error>(stream),
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            nfm_io::ready(&mut listener).await;
                        }
                        Err(e) => return Err(e),
                    }
                }
            }
            .fuse();
            let finished = async {
                if replies.is_empty() {
                    futures::future::pending().await
                } else {
                    replies.next().await
                }
            }
            .fuse();
            futures::pin_mut!(accepting, finished);
            futures::select! { incoming = accepting => Next::Accepted(incoming), _ = finished => Next::Finished }
        };
        match next {
            Next::Accepted(incoming) => {
                let stream = incoming?;
                if replies.len() < 8 {
                    let details = details.clone();
                    replies.push(
                        async move {
                            let response = respond(stream, details);
                            futures::pin_mut!(response);
                            let _ = futures::future::select(
                                response,
                                Box::pin(nfm_runtime::sleep(std::time::Duration::from_secs(10))),
                            )
                            .await;
                        }
                        .boxed(),
                    );
                }
            }
            Next::Finished => {}
        }
    }
}
async fn respond(stream: Stream, details: Details) -> crate::Result<()> {
    let mut channel = Channel::new(stream);
    loop {
        let mut requests = channel.receive()?;
        if requests.len() > 1 {
            return Err(crate::Error::InvalidManifest);
        }
        if let Some(request) = requests.pop() {
            if !matches!(request, Frame::Request(protocol) if protocol == details.protocol) {
                return Err(crate::Error::InvalidManifest);
            }
            break;
        }
        if channel.closed {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        nfm_io::ready(&mut channel).await;
    }
    channel.queue(&Frame::Reply(details))?;
    loop {
        channel.flush()?;
        if channel.flushed() {
            return Ok(());
        }
        nfm_io::ready(&mut channel).await;
    }
}
/// # Errors
/// Reports native connection failure or invalid/mismatched Wi-Fi join details.
pub async fn request(hub: &Hub, address: NativeAddress, protocol: u8) -> io::Result<Details> {
    let mut channel = Channel::new(hub.connect(address).await?);
    channel
        .queue(&Frame::Request(protocol))
        .map_err(io::Error::other)?;
    loop {
        channel.flush().map_err(io::Error::other)?;
        let mut replies = channel.receive().map_err(io::Error::other)?;
        if replies.len() > 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if let Some(reply) = replies.pop() {
            if let Frame::Reply(details) = reply
                && details.protocol == protocol
            {
                details.encode()?;
                return Ok(details);
            }
            return Err(io::ErrorKind::InvalidData.into());
        }
        if channel.closed {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        nfm_io::ready(&mut channel).await;
    }
}
