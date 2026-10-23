//! Run the real async application: no test-driven polling of the source server.
use nfm_net::{
    lobby::Lobby,
    region::{Config, Node},
    rooms::Client,
};
use nfm_server::Service;
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
fn address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn service(peers: Vec<SocketAddr>) -> (Service, SocketAddr) {
    let public = address();
    let internal = address();
    let node = Node::with_secret(
        Config {
            name: "async-application".into(),
            bind: internal,
            advertise: internal,
            public,
            peers,
            secret_env: "UNUSED".into(),
        },
        "async-application-shared-secret-32-bytes",
    )
    .unwrap();
    (
        Service::with_node(
            nfm_config::Server {
                bind: public,
                ..Default::default()
            },
            nfm_content::RaceOptions::default(),
            Some(node),
        )
        .unwrap(),
        internal,
    )
}
fn status(address: SocketAddr, path: &str) -> Option<u16> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(100)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.split_whitespace().nth(1)?.parse().ok()
}
#[track_caller]
fn wait(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "async application stalled");
        thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn async_application_serves_http_and_drains_without_a_manual_poll_loop() {
    let (source, seed) = service(vec![]);
    let public = source.local_addr().unwrap();
    let http = address();
    let (stop, shutdown) = futures::channel::oneshot::channel();
    let running = thread::spawn(move || {
        nfm_runtime::block_on(nfm_server::application::run(source, Some(http), async {
            shutdown
                .await
                .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))
        }))
        .unwrap()
        .map_err(|error| error.to_string())
    });
    wait(|| status(http, "/readyz") == Some(200));
    let mut browser = Client::connect(public).unwrap();
    wait(|| {
        browser.poll().unwrap();
        browser.connected()
    });
    browser.create(false).unwrap();
    let mut room = None;
    wait(|| {
        browser.poll().unwrap();
        room = browser.take_invitation().map(|(r, _)| r);
        room.is_some()
    });
    let room = room.unwrap();
    let mut driver = Lobby::join_as(
        room.address,
        nfm_sim::player::PlayerSelection::default(),
        browser.nonce,
        room.key.clone(),
    )
    .unwrap();
    wait(|| {
        browser.poll().unwrap();
        driver.poll().unwrap();
        driver.view().is_some()
    });
    stop.send(()).unwrap();
    wait(|| status(http, "/readyz") == Some(503));
    assert_eq!(status(http, "/healthz"), Some(200));
    assert!(
        !running.is_finished(),
        "an occupied room exited without a successor"
    );
    let (mut destination, _) = service(vec![seed]);
    let target = destination.local_addr().unwrap();
    wait(|| {
        destination.poll().unwrap();
        browser.poll().unwrap();
        driver.poll().unwrap();
        browser.address == target && driver.directory() == Some(target)
    });
    assert_eq!(
        driver.view().unwrap().room_key.as_deref(),
        Some(room.key.as_str())
    );
    wait(|| {
        destination.poll().unwrap();
        browser.poll().unwrap();
        driver.poll().unwrap();
        running.is_finished()
    });
    running.join().unwrap().unwrap();
    assert!(
        TcpStream::connect(http).is_err(),
        "HTTP listener survived shutdown"
    );
}
