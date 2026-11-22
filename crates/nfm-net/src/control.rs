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
pub(crate) struct Channel<M, const TAG: u8, const LIMIT: usize = MAX_FRAME> {
    message: std::marker::PhantomData<fn() -> M>,
    stream: crate::link::Stream,
    header: Vec<u8>,
    body: Vec<u8>,
    expected: Option<usize>,
    received: u64,
    outgoing: VecDeque<Vec<u8>>,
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
            written: 0,
            needs_flush: false,
            closed: false,
        }
    }
    pub fn queue(&mut self, message: &M) -> Result<()> {
        if self.outgoing.len() >= 4 {
            return Err(Error::InvalidManifest);
        }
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
        self.outgoing.push_back(frame);
        self.needs_flush = true;
        Ok(())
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
        while let Some(frame) = self.outgoing.front() {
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
            self.expected = Some(size);
        }
        if self.expected == Some(self.body.len()) {
            let (message, rest) =
                postcard::take_from_bytes(&self.body).map_err(|_| Error::InvalidManifest)?;
            if !rest.is_empty() {
                return Err(Error::InvalidManifest);
            }
            messages.push(message);
            self.header.clear();
            self.body.clear();
            self.expected = None;
        }
        Ok(())
    }
}

impl<M, const TAG: u8, const LIMIT: usize> nfm_io::Ready for Channel<M, TAG, LIMIT> {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        if self.needs_flush {
            // Newly queued frames have not necessarily had a flush attempt yet.
            return std::task::Poll::Ready(());
        }
        self.stream.poll_ready(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    #[derive(serde::Serialize, serde::Deserialize)]
    enum Message {
        Ack { session: u64, nonce: u64 },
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
                manifest: vec![42; size],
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
        let frame = channel.outgoing.front().unwrap();
        assert_eq!(&frame[..5], &MAGIC);
        let size = usize::try_from(u32::from_be_bytes(frame[5..9].try_into().unwrap())).unwrap();
        assert_eq!(size, frame.len() - 9);
        assert_eq!(&frame[9..], postcard::to_allocvec(&message).unwrap());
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
