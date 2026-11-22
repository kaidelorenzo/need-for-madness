//! Bounded nonblocking TCP framing shared by lobby coordination and configured setup.
use crate::{Error, Result, protocol::MAX_MANIFEST_BYTES};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
};
/// UDP's ephemeral allocator does not reserve the same TCP port. Construct the
/// TCP host while retaining UDP, retrying collisions only for automatic ports.
pub(crate) fn bind_host<T>(
    bind: std::net::SocketAddr,
    mut create: impl FnMut(nfm_runtime::UdpSocket) -> Result<T>,
) -> Result<T> {
    for attempt in 0..16 {
        let result = create(nfm_runtime::UdpSocket::bind(bind)?);
        match result {
            Err(Error::Io(ref error))
                if bind.port() == 0 && error.kind() == io::ErrorKind::AddrInUse && attempt < 15 => {
            }
            result => return result,
        }
    }
    unreachable!("last allocation attempt returns its result")
}
pub(crate) fn bind_host_on<T>(
    network: &crate::link::Network,
    bind: crate::link::Route,
    mut create: impl FnMut(crate::link::Datagram) -> Result<T>,
) -> Result<T> {
    for attempt in 0..16 {
        match create(network.bind(bind)?) {
            Err(Error::Io(ref error))
                if bind.port() == 0 && error.kind() == io::ErrorKind::AddrInUse && attempt < 15 => {
            }
            result => return result,
        }
    }
    unreachable!("last bind attempt returns")
}
const MAX_FRAME: usize = MAX_MANIFEST_BYTES + 256 * 1024;
const IO_BUDGET: usize = 64 * 1024;
// Small control messages stay synchronous; larger payloads can cost a frame.
pub(super) const BACKGROUND_CODEC_BYTES: usize = 256 * 1024;
type Job<T> = nfm_io::Completion<nfm_runtime::Task<io::Result<Result<T>>>>;
enum Outgoing {
    Ready(Vec<u8>),
    Encoding(Job<Vec<u8>>),
}
pub(crate) struct Channel<M: 'static, const TAG: u8, const LIMIT: usize = MAX_FRAME> {
    message: std::marker::PhantomData<fn() -> M>,
    stream: crate::link::Stream,
    header: Vec<u8>,
    body: Vec<u8>,
    expected: Option<usize>,
    received: u64,
    outgoing: VecDeque<Outgoing>,
    decoding: Option<Job<M>>,
    written: usize,
    needs_flush: bool,
    pub closed: bool,
}
impl<
    M: serde::Serialize + serde::de::DeserializeOwned + Send + 'static,
    const TAG: u8,
    const LIMIT: usize,
> Channel<M, TAG, LIMIT>
{
    const MAGIC: [u8; 5] = [b'N', b'F', b'M', TAG, crate::protocol::VERSION];
    pub(crate) fn connect(
        host: impl Into<crate::link::Route>,
    ) -> Result<nfm_runtime::Task<Result<Self>>> {
        Self::connect_on(crate::link::Network::Ip, host.into(), false)
    }
    pub(crate) fn connect_retry(
        host: impl Into<crate::link::Route>,
    ) -> Result<nfm_runtime::Task<Result<Self>>> {
        Self::connect_on(crate::link::Network::Ip, host.into(), true)
    }
    pub(crate) fn connect_on(
        network: crate::link::Network,
        host: crate::link::Route,
        retry: bool,
    ) -> Result<nfm_runtime::Task<Result<Self>>> {
        Ok(nfm_runtime::spawn(async move {
            Ok(Self::new(network.connect(host, retry).await?))
        })?)
    }

    pub fn new(stream: impl Into<crate::link::Stream>) -> Self {
        Self {
            stream: stream.into(),
            message: std::marker::PhantomData,
            header: Vec::new(),
            body: Vec::new(),
            expected: None,
            received: 0,
            outgoing: VecDeque::new(),
            decoding: None,
            written: 0,
            needs_flush: false,
            closed: false,
        }
    }
    pub fn queue(&mut self, message: &M) -> Result<()> {
        if self.outgoing.len() >= 4 {
            return Err(Error::InvalidManifest);
        }
        self.outgoing
            .push_back(Outgoing::Ready(Self::encode(message)?));
        self.needs_flush = true;
        Ok(())
    }
    fn encode(message: &M) -> Result<Vec<u8>> {
        let mut frame = Self::MAGIC.to_vec();
        frame.extend([0; 4]);
        let mut frame = postcard::to_extend(message, frame).map_err(|_| Error::InvalidManifest)?;
        let body_len = frame.len() - 9;
        if body_len > LIMIT {
            return Err(Error::InvalidManifest);
        }
        frame[5..9].copy_from_slice(
            &u32::try_from(body_len)
                .map_err(|_| Error::InvalidManifest)?
                .to_be_bytes(),
        );
        Ok(frame)
    }
    /// Prepare a large frame on the shared blocking pool, preserving queue order.
    pub fn queue_background(&mut self, build: impl FnOnce() -> M + Send + 'static) -> Result<()> {
        if self.outgoing.len() >= 4 {
            return Err(Error::InvalidManifest);
        }
        let task = nfm_runtime::spawn_blocking(move || Self::encode(&build()))?;
        self.outgoing
            .push_back(Outgoing::Encoding(nfm_io::Completion::new(task)));
        self.needs_flush = true;
        Ok(())
    }
    pub fn queue_sized(
        &mut self,
        size: usize,
        build: impl FnOnce() -> M + Send + 'static,
    ) -> Result<()> {
        if size >= BACKGROUND_CODEC_BYTES {
            self.queue_background(build)
        } else {
            self.queue(&build())
        }
    }
    pub fn received_bytes(&self) -> u64 {
        self.received
    }
    pub fn flushed(&self) -> bool {
        self.outgoing.is_empty()
    }
    pub fn flush(&mut self) -> Result<()> {
        self.needs_flush = false;
        let mut budget = IO_BUDGET;
        while let Some(front) = self.outgoing.front_mut() {
            if let Outgoing::Encoding(job) = front {
                let Some(result) = job.take() else {
                    break;
                };
                *front = Outgoing::Ready(result??);
            }
            let Outgoing::Ready(frame) = front else {
                unreachable!()
            };
            let end = frame.len().min(self.written + budget);
            match self.stream.write(&frame[self.written..end]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero).into()),
                Ok(count) => {
                    self.written += count;
                    budget -= count;
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            }
            if self.written == frame.len() {
                self.outgoing.pop_front();
                self.written = 0;
            }
            if budget == 0 {
                break;
            }
        }
        self.needs_flush = budget == 0 && !self.outgoing.is_empty();
        Ok(())
    }
    pub fn receive(&mut self) -> Result<Vec<M>> {
        let mut messages = Vec::new();
        if let Some(job) = &mut self.decoding {
            let Some(result) = job.take() else {
                return Ok(messages);
            };
            messages.push(result??);
            self.decoding = None;
        }
        let mut budget = IO_BUDGET;
        while !self.closed && budget > 0 && messages.len() < 4 {
            let remaining = self
                .expected
                .map_or(9 - self.header.len(), |len| len - self.body.len());
            let mut buffer = [0; 4096];
            let limit = buffer.len().min(remaining).min(budget);
            let count = match self.stream.read(&mut buffer[..limit]) {
                Ok(0) => {
                    self.closed = true;
                    break;
                }
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            budget -= count;
            self.received = self.received.saturating_add(count as u64);
            if self.expected.is_some() {
                self.body.extend_from_slice(&buffer[..count]);
            } else {
                self.header.extend_from_slice(&buffer[..count]);
            }
            self.decode(&mut messages)?;
            if self.decoding.is_some() {
                break;
            }
        }
        Ok(messages)
    }
    fn decode(&mut self, messages: &mut Vec<M>) -> Result<()> {
        if self.expected.is_none() && self.header.len() == 9 {
            if self.header[..5] != Self::MAGIC {
                return Err(Error::Setup("incompatible setup protocol"));
            }
            let size = u32::from_be_bytes(
                self.header[5..9]
                    .try_into()
                    .map_err(|_| Error::InvalidManifest)?,
            );
            let size = usize::try_from(size).map_err(|_| Error::InvalidManifest)?;
            if size == 0 || size > LIMIT {
                return Err(Error::InvalidManifest);
            }
            // Reserve once so large transfers do not repeatedly copy an
            // increasingly large body while the game thread reads it.
            self.body.reserve(size.saturating_sub(self.body.len()));
            self.expected = Some(size);
        }
        if self.expected == Some(self.body.len()) {
            if self.body.len() >= BACKGROUND_CODEC_BYTES {
                let body = std::mem::take(&mut self.body);
                let task = nfm_runtime::spawn_blocking(move || Self::decode_body(&body))?;
                self.decoding = Some(nfm_io::Completion::new(task));
            } else {
                messages.push(Self::decode_body(&self.body)?);
                self.body.clear();
            }
            self.header.clear();
            self.expected = None;
        }
        Ok(())
    }
    fn decode_body(body: &[u8]) -> Result<M> {
        let (message, rest) =
            postcard::take_from_bytes(body).map_err(|_| Error::InvalidManifest)?;
        if !rest.is_empty() {
            return Err(Error::InvalidManifest);
        }
        Ok(message)
    }
}

impl<
    M: serde::Serialize + serde::de::DeserializeOwned + Send + 'static,
    const TAG: u8,
    const LIMIT: usize,
> nfm_io::Ready for Channel<M, TAG, LIMIT>
{
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        if let Some(job) = &mut self.decoding
            && nfm_io::Ready::poll_ready(job, cx).is_ready()
        {
            return std::task::Poll::Ready(());
        }
        if let Some(Outgoing::Encoding(job)) = self.outgoing.front_mut()
            && nfm_io::Ready::poll_ready(job, cx).is_ready()
        {
            return std::task::Poll::Ready(());
        }
        if self.needs_flush {
            // Newly queued frames have not necessarily had a flush attempt yet.
            return std::task::Poll::Ready(());
        }
        // Do not spin on unread socket bytes while a preceding frame is being decoded.
        if self.decoding.is_some() {
            return std::task::Poll::Pending;
        }
        self.stream.poll_ready(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    #[derive(Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    enum Message {
        Ack { session: u64, nonce: u64 },
        Blob(Vec<u8>),
    }
    type Channel = super::Channel<Message, b'T'>;
    const MAGIC: [u8; 5] = [b'N', b'F', b'M', b'T', crate::protocol::VERSION];
    #[test]
    #[ignore = "manual diagnostic for large lobby content frame serialization"]
    fn report_large_lobby_frame_codec_cost() {
        use nfm_sim::roster::PlayerCount;
        for size in [1024 * 1024, 8 * 1024 * 1024, 24 * 1024 * 1024] {
            let message = crate::lobby::Frame::HostContent {
                players: PlayerCount::new(2).unwrap(),
                manifest: vec![42; size].into(),
            };
            let mut encode = Vec::new();
            let mut framed_encode = Vec::new();
            let mut decode = Vec::new();
            for _ in 0..10 {
                let start = std::time::Instant::now();
                let bytes = postcard::to_allocvec(&message).unwrap();
                encode.push(start.elapsed().as_secs_f64() * 1000.0);
                let start = std::time::Instant::now();
                std::hint::black_box(postcard::to_extend(&message, vec![0; 9]).unwrap());
                framed_encode.push(start.elapsed().as_secs_f64() * 1000.0);
                let start = std::time::Instant::now();
                let decoded: crate::lobby::Frame = postcard::from_bytes(&bytes).unwrap();
                std::hint::black_box(decoded);
                decode.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            encode.sort_by(f64::total_cmp);
            framed_encode.sort_by(f64::total_cmp);
            decode.sort_by(f64::total_cmp);
            println!(
                "LOBBY_FRAME bytes={size} encode_median_ms={:.3} encode_max_ms={:.3} framed_median_ms={:.3} framed_max_ms={:.3} decode_median_ms={:.3} decode_max_ms={:.3}",
                encode[5], encode[9], framed_encode[5], framed_encode[9], decode[5], decode[9]
            );
        }
    }
    fn pair() -> (TcpStream, Channel) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        stream.set_nodelay(true).unwrap();
        let (remote, _) = listener.accept().unwrap();
        (stream, Channel::new(nfm_runtime::stream(remote).unwrap()))
    }
    #[test]
    fn queued_frame_uses_the_existing_header_and_payload() {
        let (_stream, mut channel) = pair();
        let message = Message::Ack {
            session: 42,
            nonce: 43,
        };
        channel.queue(&message).unwrap();
        let Some(Outgoing::Ready(frame)) = channel.outgoing.front() else {
            panic!("synchronous frame is missing");
        };
        assert_eq!(&frame[..5], &MAGIC);
        let size = usize::try_from(u32::from_be_bytes(frame[5..9].try_into().unwrap())).unwrap();
        assert_eq!(size, frame.len() - 9);
        assert_eq!(&frame[9..], postcard::to_allocvec(&message).unwrap());
    }
    #[test]
    fn background_encoding_is_bounded_and_keeps_message_order() {
        let (mut stream, mut channel) = pair();
        stream.set_nonblocking(true).unwrap();
        let (release, wait) = std::sync::mpsc::channel();
        let (started, observing) = std::sync::mpsc::channel();
        channel
            .queue_background(move || {
                started.send(()).unwrap();
                wait.recv().unwrap();
                Message::Blob(vec![7; BACKGROUND_CODEC_BYTES])
            })
            .unwrap();
        observing
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        channel
            .queue(&Message::Ack {
                session: 1,
                nonce: 2,
            })
            .unwrap();
        channel
            .queue(&Message::Ack {
                session: 3,
                nonce: 4,
            })
            .unwrap();
        channel
            .queue(&Message::Ack {
                session: 5,
                nonce: 6,
            })
            .unwrap();
        assert!(
            channel
                .queue(&Message::Ack {
                    session: 7,
                    nonce: 8
                })
                .is_err()
        );
        channel.flush().unwrap();
        let mut buffer = [0; 8192];
        assert_eq!(
            stream.read(&mut buffer).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        release.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut received = Vec::new();
        loop {
            channel.flush().unwrap();
            loop {
                match stream.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => received.extend_from_slice(&buffer[..count]),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => panic!("{error}"),
                }
            }
            if channel.flushed() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        // Drain bytes accepted by the kernel before the final read.
        while let Ok(count) = stream.read(&mut buffer) {
            if count == 0 {
                break;
            }
            received.extend_from_slice(&buffer[..count]);
        }
        let mut actual = Vec::new();
        let mut remaining = received.as_slice();
        while !remaining.is_empty() {
            assert_eq!(&remaining[..5], &MAGIC);
            let size =
                usize::try_from(u32::from_be_bytes(remaining[5..9].try_into().unwrap())).unwrap();
            actual.push(postcard::from_bytes::<Message>(&remaining[9..9 + size]).unwrap());
            remaining = &remaining[9 + size..];
        }
        assert_eq!(
            actual,
            [
                Message::Blob(vec![7; BACKGROUND_CODEC_BYTES]),
                Message::Ack {
                    session: 1,
                    nonce: 2
                },
                Message::Ack {
                    session: 3,
                    nonce: 4
                },
                Message::Ack {
                    session: 5,
                    nonce: 6
                }
            ]
        );
    }

    #[test]
    fn completed_decode_wakes_readiness_and_retains_the_result() {
        let (_stream, mut channel) = pair();
        let (release, wait) = std::sync::mpsc::channel();
        let task = nfm_runtime::spawn_blocking(move || {
            wait.recv().unwrap();
            Ok(Message::Ack {
                session: 42,
                nonce: 43,
            })
        })
        .unwrap();
        channel.decoding = Some(nfm_io::Completion::new(task));
        assert_eq!(channel.receive().unwrap(), []);
        release.send(()).unwrap();
        nfm_runtime::block_on(async { nfm_io::ready(&mut channel).await }).unwrap();
        assert_eq!(
            channel.receive().unwrap(),
            [Message::Ack {
                session: 42,
                nonce: 43
            }]
        );
    }
    #[test]
    fn large_decode_precedes_following_control_messages() {
        let (mut stream, mut channel) = pair();
        let blob = Message::Blob(vec![5; BACKGROUND_CODEC_BYTES]);
        let first = Channel::encode(&blob).unwrap();
        let second = Channel::encode(&Message::Ack {
            session: 1,
            nonce: 2,
        })
        .unwrap();
        let writer = std::thread::spawn(move || {
            stream.write_all(&first).unwrap();
            stream.write_all(&second).unwrap();
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut messages = Vec::new();
        while messages.len() < 2 {
            messages.extend(channel.receive().unwrap());
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        writer.join().unwrap();
        assert_eq!(
            messages,
            [
                blob,
                Message::Ack {
                    session: 1,
                    nonce: 2
                }
            ]
        );
    }
    #[test]
    fn partial_headers_and_bodies_reassemble_without_blocking() {
        let (mut stream, mut channel) = pair();
        let body = postcard::to_allocvec(&Message::Ack {
            session: 42,
            nonce: 43,
        })
        .unwrap();
        let mut frame = MAGIC.to_vec();
        frame.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
        frame.extend(body);
        for (index, byte) in frame.iter().enumerate() {
            stream.write_all(&[*byte]).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let mut messages = Vec::new();
            while channel.received_bytes() < (index + 1) as u64 {
                messages.extend(channel.receive().unwrap());
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_eq!(channel.received_bytes(), (index + 1) as u64);
            if index + 1 == frame.len() {
                assert!(matches!(
                    messages.as_slice(),
                    [Message::Ack {
                        session: 42,
                        nonce: 43
                    }]
                ));
            } else {
                assert_eq!(messages.len(), 0);
            }
        }
    }
    #[test]
    fn oversized_frames_and_mismatched_versions_fail_before_body_allocation() {
        for (version, size) in [
            (crate::protocol::VERSION, MAX_FRAME + 1),
            (crate::protocol::VERSION - 1, 100),
            (crate::protocol::VERSION + 1, 100),
        ] {
            let (mut stream, mut channel) = pair();
            let mut header = MAGIC.to_vec();
            header[4] = version;
            header.extend(u32::try_from(size).unwrap().to_be_bytes());
            stream.write_all(&header).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            while channel.receive().is_ok() {
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_eq!(channel.body.len(), 0);
        }
    }
}
