//! Real sockets exercise native readiness, cancellation and TCP half-close.
use super::*;
use futures::io::{AsyncReadExt, AsyncWriteExt};
use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio_util::compat::TokioAsyncReadCompatExt;
#[test]
fn tcp_half_close_keeps_the_response_writer_alive() {
    block_on(async {
        let mut listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut raw = tokio::net::TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap()
            .compat();
        nfm_io::ready(&mut listener).await;
        let (mut port, _) = listener.accept().unwrap();
        raw.write_all(b"request").await.unwrap();
        raw.close().await.unwrap();
        let mut received = Vec::new();
        loop {
            let mut bytes = [0; 64];
            match port.read(&mut bytes) {
                Ok(0) => break,
                Ok(len) => received.extend_from_slice(&bytes[..len]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    nfm_io::ready(&mut port).await;
                }
                Err(e) => panic!("read failed: {e}"),
            }
        }
        assert_eq!(received, b"request");
        loop {
            match port.write(b"response") {
                Ok(8) => break,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    nfm_io::ready(&mut port).await;
                }
                result => panic!("response write failed: {result:?}"),
            }
        }
        let mut response = [0; 8];
        raw.read_exact(&mut response).await.unwrap();
        assert_eq!(&response, b"response");
    })
    .unwrap();
}
#[test]
fn dropping_an_idle_listener_releases_its_registration() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    // No socket actor remains to own the native listener.
    std::net::TcpListener::bind(address).unwrap();
}
#[test]
fn dropping_a_pending_task_cancels_its_owned_future() {
    struct Guard(Arc<AtomicBool>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = dropped.clone();
    let (ready, started) = futures::channel::oneshot::channel();
    let task = spawn(async move {
        let _guard = Guard(observed);
        let _ = ready.send(());
        std::future::pending::<()>().await;
    })
    .unwrap();
    block_on(started).unwrap().unwrap();
    drop(task);
    block_on(async {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !dropped.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline);
            sleep(Duration::from_millis(1)).await;
        }
    })
    .unwrap();
}
#[test]
fn udp_readiness_preserves_payload_and_source_identity() {
    block_on(async {
        let a = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut b = UdpSocket::bind("127.0.0.1:0").unwrap();
        assert_eq!(
            a.send_to(&vec![0; 2049], b.local_addr().unwrap())
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
        loop {
            match a.send_to(b"input", b.local_addr().unwrap()) {
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => yield_now().await,
                Err(e) => panic!("send failed: {e}"),
            }
        }
        // The actual readiness future has no maintenance timer to rescue it.
        nfm_io::ready(&mut b).await;
        let mut bytes = [0; 32];
        let (len, source) = b.recv_from(&mut bytes).unwrap();
        assert_eq!(source, a.local_addr().unwrap());
        assert_eq!(&bytes[..len], b"input");
    })
    .unwrap();
}
