//! Integration of runtime adapters with the futures-only transport pumps.
use super::*;
use futures::io::{AsyncReadExt, AsyncWriteExt};
use std::{
    io::{Read, Write},
    net::SocketAddr,
    ops::ControlFlow,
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
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut raw = tokio::net::TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap()
            .compat();
        let mut port = nfm_io::drive(
            || match listener.accept() {
                Ok((port, _)) => ControlFlow::Break(port),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    ControlFlow::Continue(Duration::from_secs(1))
                }
                Err(error) => panic!("accept failed: {error}"),
            },
            sleep,
        )
        .await;
        raw.write_all(b"request").await.unwrap();
        raw.close().await.unwrap();
        let mut received = Vec::new();
        nfm_io::drive(
            || {
                let mut bytes = [0; 64];
                loop {
                    match port.read(&mut bytes) {
                        Ok(0) => return ControlFlow::Break(()),
                        Ok(len) => received.extend_from_slice(&bytes[..len]),
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            return ControlFlow::Continue(Duration::from_secs(1));
                        }
                        Err(error) => panic!("read failed: {error}"),
                    }
                }
            },
            sleep,
        )
        .await;
        assert_eq!(received, b"request");
        port.write_all(b"response").unwrap();
        nfm_io::drive(
            || {
                if port.flushed() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(Duration::from_secs(1))
                }
            },
            sleep,
        )
        .await;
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
    block_on(async {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if std::net::TcpListener::bind(address).is_ok() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "listener leaked after cancellation"
            );
            sleep(Duration::from_millis(1)).await;
        }
    })
    .unwrap();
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
fn udp_queues_preserve_payload_and_source_identity() {
    let a = UdpSocket::bind("127.0.0.1:0").unwrap();
    let b = UdpSocket::bind("127.0.0.1:0").unwrap();
    let address: SocketAddr = a.local_addr().unwrap();
    assert_eq!(
        a.send_to(&vec![0; 2049], b.local_addr().unwrap())
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    a.send_to(b"input", b.local_addr().unwrap()).unwrap();
    let mut bytes = [0; 32];
    let (len, source) = block_on(nfm_io::drive(
        || match b.recv_from(&mut bytes) {
            Ok(packet) => ControlFlow::Break(packet),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                ControlFlow::Continue(Duration::from_secs(1))
            }
            Err(error) => panic!("UDP failed: {error}"),
        },
        sleep,
    ))
    .unwrap();
    assert_eq!(source, address);
    assert_eq!(&bytes[..len], b"input");
}
