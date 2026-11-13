use super::{
    Context, Hub, MAX_STREAMS, Out, PIPE_MESSAGES, RECEIVE_WINDOW, Reply, State, Stream, closed,
};
use crate::NativeAddress;
use futures::{
    FutureExt, Sink,
    channel::mpsc,
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    stream::{FuturesUnordered, StreamExt},
};
use nfm_io::Polled;
use std::{
    collections::VecDeque,
    io,
    pin::Pin,
    sync::{Arc, Mutex, Weak},
    task::{Context as TaskContext, Poll},
};

pub(super) struct Open {
    pub port: u16,
    pub reply: Reply,
}
pub(super) struct Pipe {
    peer: u64,
    incoming: mpsc::Receiver<Vec<u8>>,
    outgoing: flume::r#async::SendSink<'static, Out>,
    current: Vec<u8>,
    offset: usize,
}
impl AsyncRead for Pipe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        bytes: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.offset == self.current.len() {
            match self.incoming.poll_next_unpin(cx) {
                Poll::Ready(Some(packet)) => {
                    self.current = packet;
                    self.offset = 0;
                }
                Poll::Ready(None) => return Poll::Ready(Ok(0)),
                Poll::Pending => return Poll::Pending,
            }
        }
        let count = bytes.len().min(self.current.len() - self.offset);
        bytes[..count].copy_from_slice(&self.current[self.offset..self.offset + count]);
        self.offset += count;
        Poll::Ready(Ok(count))
    }
}
impl AsyncWrite for Pipe {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        futures::ready!(Pin::new(&mut self.outgoing).poll_ready(cx)).map_err(|_| closed())?;
        let count = bytes.len().min(nfm_nearby::radio::MAX_MESSAGE - 1);
        let mut packet = Vec::with_capacity(count + 1);
        packet.push(0);
        packet.extend(&bytes[..count]);
        let peer = self.peer;
        Pin::new(&mut self.outgoing)
            .start_send(Out::Packet {
                peer,
                reliable: true,
                bytes: packet,
            })
            .map_err(|_| closed())?;
        Poll::Ready(Ok(count))
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.outgoing)
            .poll_flush(cx)
            .map_err(|_| closed())
    }
    fn poll_close(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        self.poll_flush(cx)
    }
}
pub(super) struct Peer {
    pub bytes: mpsc::Sender<Vec<u8>>,
    pub open: mpsc::Sender<Open>,
    _task: nfm_runtime::Task<()>,
}
pub(super) fn peer(
    local: u64,
    remote: u64,
    state: Arc<Mutex<State>>,
    context: Weak<Context>,
    outgoing: flume::Sender<Out>,
) -> io::Result<Peer> {
    let (bytes, incoming) = mpsc::channel(PIPE_MESSAGES);
    let (open, commands) = mpsc::channel(32);
    let mut config = yamux::Config::default();
    config
        .set_max_num_streams(MAX_STREAMS)
        .set_max_connection_receive_window(Some(RECEIVE_WINDOW));
    let pipe = Pipe {
        peer: remote,
        incoming,
        outgoing: outgoing.clone().into_sink(),
        current: Vec::new(),
        offset: 0,
    };
    let connection = yamux::Connection::new(
        pipe,
        config,
        if local < remote {
            yamux::Mode::Client
        } else {
            yamux::Mode::Server
        },
    );
    let task = nfm_runtime::spawn(async move {
        let _ = run(remote, connection, commands, state, context).await;
        let _ = outgoing.send_async(Out::Disconnected(remote)).await;
    })?;
    Ok(Peer {
        bytes,
        open,
        _task: task,
    })
}
async fn run(
    peer: u64,
    mut connection: yamux::Connection<Pipe>,
    mut commands: mpsc::Receiver<Open>,
    state: Arc<Mutex<State>>,
    context: Weak<Context>,
) -> io::Result<()> {
    let mut pending = VecDeque::<Open>::new();
    let mut handshakes = FuturesUnordered::<futures::future::BoxFuture<'static, ()>>::new();
    futures::future::poll_fn(move |cx| {
        // Poll each source once per turn. No nested blocking executor is used.
        while pending.len() < 32 {
            match commands.poll_next_unpin(cx) {
                Poll::Ready(Some(open)) => pending.push_back(open),
                _ => break,
            }
        }
        if pending.front().is_some_and(|o| o.reply.is_canceled()) {
            pending.pop_front();
            cx.waker().wake_by_ref();
        }
        if !pending.is_empty() {
            match connection.poll_new_outbound(cx) {
                Poll::Ready(Ok(stream)) => {
                    let open = pending.pop_front().unwrap();
                    handshakes.push(outbound(peer, stream, open, context.clone()).boxed());
                }
                Poll::Ready(Err(e)) => return Poll::Ready(Err(io::Error::other(e))),
                Poll::Pending => {}
            }
        }
        match connection.poll_next_inbound(cx) {
            Poll::Ready(Some(Ok(stream))) => {
                handshakes.push(inbound(peer, stream, state.clone(), context.clone()).boxed());
                cx.waker().wake_by_ref();
            }
            Poll::Ready(Some(Err(e))) => return Poll::Ready(Err(io::Error::other(e))),
            Poll::Ready(None) => return Poll::Ready(Ok(())),
            Poll::Pending => {}
        }
        while let Poll::Ready(Some(())) = handshakes.poll_next_unpin(cx) {}
        Poll::Pending
    })
    .await
}
async fn outbound(peer: u64, mut stream: yamux::Stream, open: Open, context: Weak<Context>) {
    let result = async {
        stream.write_all(&open.port.to_be_bytes()).await?;
        stream.flush().await?;
        let mut accepted = [0];
        stream.read_exact(&mut accepted).await?;
        if accepted != [1] {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        let hub = Hub(context.upgrade().ok_or_else(closed)?);
        let local = NativeAddress {
            node: hub.id(),
            port: 0,
        };
        Ok(Stream {
            io: Some(Polled::new(stream)),
            hub,
            local,
            remote: NativeAddress {
                node: peer,
                port: open.port,
            },
        })
    }
    .await;
    let _ = open.reply.send(result);
}
async fn inbound(
    peer: u64,
    mut stream: yamux::Stream,
    state: Arc<Mutex<State>>,
    context: Weak<Context>,
) {
    let result: io::Result<()> = async {
        let mut port = [0; 2];
        stream.read_exact(&mut port).await?;
        let port = u16::from_be_bytes(port);
        let listener = state
            .lock()
            .unwrap()
            .listeners
            .get(&port)
            .and_then(Weak::upgrade);
        let Some(listener) = listener else {
            stream.write_all(&[0]).await?;
            stream.close().await?;
            return Ok(());
        };
        stream.write_all(&[1]).await?;
        stream.flush().await?;
        let hub = Hub(context.upgrade().ok_or_else(closed)?);
        let local = NativeAddress {
            node: hub.id(),
            port,
        };
        listener.push(Stream {
            io: Some(Polled::new(stream)),
            hub,
            local,
            remote: NativeAddress {
                node: peer,
                port: 0,
            },
        })
    }
    .await;
    let _ = result;
}
