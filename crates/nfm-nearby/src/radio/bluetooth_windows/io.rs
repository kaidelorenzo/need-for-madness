//! Safe `WinRT` streams adapted to futures I/O. Native operations stay alive across polls.
use futures::{
    FutureExt,
    future::BoxFuture,
    io::{AsyncRead, AsyncWrite},
};
use std::{
    io,
    pin::Pin,
    task::{Context, Poll},
};
use windows::{
    Networking::Sockets::StreamSocket,
    Storage::Streams::{DataReader, DataWriter, InputStreamOptions},
};

pub(super) struct SocketOwner(pub StreamSocket);
impl Drop for SocketOwner {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
pub(super) struct Socket {
    owner: SocketOwner,
    reader: DataReader,
    writer: DataWriter,
    reading: Option<BoxFuture<'static, io::Result<Vec<u8>>>>,
    writing: Option<BoxFuture<'static, io::Result<usize>>>,
    buffered: std::io::Cursor<Vec<u8>>,
}
impl Socket {
    pub fn new(socket: SocketOwner) -> io::Result<Self> {
        let reader =
            DataReader::CreateDataReader(&socket.0.InputStream().map_err(io::Error::other)?)
                .map_err(io::Error::other)?;
        reader
            .SetInputStreamOptions(InputStreamOptions::Partial)
            .map_err(io::Error::other)?;
        let writer =
            DataWriter::CreateDataWriter(&socket.0.OutputStream().map_err(io::Error::other)?)
                .map_err(io::Error::other)?;
        Ok(Self {
            owner: socket,
            reader,
            writer,
            reading: None,
            writing: None,
            buffered: std::io::Cursor::new(Vec::new()),
        })
    }
}
impl Drop for Socket {
    fn drop(&mut self) {
        let _ = self.reader.DetachStream();
        let _ = self.writer.DetachStream();
        let _ = self.owner.0.Close();
    }
}
impl AsyncRead for Socket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        if buffer.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let copied = std::io::Read::read(&mut self.buffered, buffer)?;
        if copied != 0 {
            return Poll::Ready(Ok(copied));
        }
        if self.reading.is_none() {
            let reader = self.reader.clone();
            self.reading = Some(
                async move {
                    let count = reader
                        .LoadAsync(16 * 1024)
                        .map_err(io::Error::other)?
                        .await
                        .map_err(io::Error::other)?;
                    let mut bytes = vec![0; count as usize];
                    reader.ReadBytes(&mut bytes).map_err(io::Error::other)?;
                    Ok(bytes)
                }
                .boxed(),
            );
        }
        let bytes = futures::ready!(self.reading.as_mut().unwrap().as_mut().poll(cx));
        self.reading = None;
        self.buffered = std::io::Cursor::new(bytes?);
        Poll::Ready(std::io::Read::read(&mut self.buffered, buffer))
    }
}
impl AsyncWrite for Socket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.writing.is_none() {
            let count = bytes.len();
            self.writer.WriteBytes(bytes).map_err(io::Error::other)?;
            let writer = self.writer.clone();
            self.writing = Some(
                async move {
                    let stored = writer
                        .StoreAsync()
                        .map_err(io::Error::other)?
                        .await
                        .map_err(io::Error::other)? as usize;
                    if stored != count {
                        return Err(io::Error::new(
                            io::ErrorKind::WriteZero,
                            "Incomplete RFCOMM store",
                        ));
                    }
                    Ok(stored)
                }
                .boxed(),
            );
        }
        let result = futures::ready!(self.writing.as_mut().unwrap().as_mut().poll(cx));
        self.writing = None;
        Poll::Ready(result)
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(self.owner.0.Close().map_err(io::Error::other))
    }
}
