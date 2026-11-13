use super::*;
use futures::{
    channel::mpsc,
    executor::LocalPool,
    task::{Context, LocalSpawnExt, Poll},
};
use std::pin::Pin;
struct Wire {
    send: mpsc::Sender<BytesMut>,
    recv: mpsc::Receiver<BytesMut>,
}
impl Stream for Wire {
    type Item = io::Result<BytesMut>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.recv.poll_next_unpin(cx).map(|v| v.map(Ok))
    }
}
impl Sink<Bytes> for Wire {
    type Error = io::Error;
    fn poll_ready(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.send.poll_ready_unpin(cx).map_err(io::Error::other)
    }
    fn start_send(mut self: Pin<&mut Self>, bytes: Bytes) -> io::Result<()> {
        self.send
            .start_send_unpin(BytesMut::from(bytes.as_ref()))
            .map_err(io::Error::other)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.send.poll_flush_unpin(cx).map_err(io::Error::other)
    }
    fn poll_close(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.send.poll_close_unpin(cx).map_err(io::Error::other)
    }
}
fn pair() -> (Wire, Wire) {
    let (a, b) = mpsc::channel(8);
    let (c, d) = mpsc::channel(8);
    (Wire { send: a, recv: d }, Wire { send: c, recv: b })
}
#[test]
fn stream_handshake_requires_matching_protocol_and_expected_peer() {
    for (a_protocol, b_protocol, expected, valid) in
        [(7, 7, 2, true), (7, 8, 2, false), (7, 7, 3, false)]
    {
        let (a, b) = pair();
        let (a, b) = futures::executor::block_on(futures::future::join(
            bounded(handshake(a, 1, a_protocol, Some(expected), true)),
            bounded(handshake(b, 2, b_protocol, Some(1), false)),
        ));
        assert_eq!(a.is_ok(), valid);
        if valid {
            assert_eq!(b.unwrap().id, 1);
        }
    }
}
#[test]
fn bluetooth_frame_codec_matches_linux_and_handles_partial_input() {
    use tokio_util::codec::{Decoder, Encoder};
    let mut codec = codec();
    let mut bytes = BytesMut::new();
    codec
        .encode(Bytes::from_static(b"hello"), &mut bytes)
        .unwrap();
    assert_eq!(&bytes[..2], &[5, 0]);
    let mut first = bytes.split_to(3);
    assert!(codec.decode(&mut first).unwrap().is_none());
    first.extend_from_slice(&bytes);
    assert_eq!(&codec.decode(&mut first).unwrap().unwrap()[..], b"hello");
    let mut oversized = BytesMut::from(&[0xff, 0xff][..]);
    assert!(codec.decode(&mut oversized).is_err());
}
#[test]
fn stream_links_deliver_messages_and_ignore_canceled_generations() {
    let (node, driver) = super::super::channels(1);
    let (wire, mut remote) = pair();
    let mut links = Links::default();
    links.insert(
        &driver,
        Opened {
            id: 2,
            outbound: true,
            wire,
        },
    );
    assert!(matches!(
        node.events.try_recv().unwrap(),
        Event::Connected(2)
    ));
    let mut pool = LocalPool::new();
    pool.spawner()
        .spawn_local(async move {
            remote.send(Bytes::from_static(b"input")).await.unwrap();
            futures::future::pending::<()>().await;
        })
        .unwrap();
    assert!(
        matches!(pool.run_until(links.next()), Event::Data {peer: 2, bytes} if bytes == b"input")
    );
    // A queued packet from an old link must not enter a replacement stream.
    let previous = links.peers[&2].epoch;
    links
        .events
        .try_send((2, previous, b"old".to_vec()))
        .unwrap();
    links.clear(&driver);
    let (wire, mut remote) = pair();
    links.insert(
        &driver,
        Opened {
            id: 2,
            outbound: true,
            wire,
        },
    );
    links
        .events
        .try_send((2, previous, b"late-old".to_vec()))
        .unwrap();
    pool.spawner()
        .spawn_local(async move {
            remote.send(Bytes::from_static(b"new")).await.unwrap();
            futures::future::pending::<()>().await;
        })
        .unwrap();
    assert!(
        matches!(pool.run_until(links.next()), Event::Data {peer: 2, bytes} if bytes == b"new")
    );
    assert_eq!(links.len(), 1);
}
#[test]
fn reliable_queue_overflow_disconnects_instead_of_silently_losing_bytes() {
    let (node, driver) = super::super::channels(1);
    let (wire, _remote) = pair();
    let mut links = Links::default();
    links.insert(
        &driver,
        Opened {
            id: 2,
            outbound: true,
            wire,
        },
    );
    let _ = node.events.try_recv().unwrap();
    for _ in 0..128 {
        links.send(&driver, 2, vec![1], true).unwrap();
    }
    links.send(&driver, 2, vec![2], false).unwrap();
    assert!(links.contains(2), "best-effort overflow can be dropped");
    links.send(&driver, 2, vec![3], true).unwrap();
    assert!(!links.contains(2));
    assert!(matches!(
        node.events.try_recv().unwrap(),
        Event::Disconnected(2)
    ));
}

#[test]
fn simultaneous_invites_keep_one_preferred_link_and_limit_total_membership() {
    let (node, driver) = super::super::channels(1);
    let mut links = Links::default();
    let (incoming, _other) = pair();
    links.insert(
        &driver,
        Opened {
            id: 2,
            outbound: false,
            wire: incoming,
        },
    );
    let old_epoch = links.peers[&2].epoch;
    let (outgoing, _other) = pair();
    links.insert(
        &driver,
        Opened {
            id: 2,
            outbound: true,
            wire: outgoing,
        },
    );
    assert_ne!(links.peers[&2].epoch, old_epoch);
    assert!(links.peers[&2].preferred);
    let (duplicate, _other) = pair();
    links.insert(
        &driver,
        Opened {
            id: 2,
            outbound: false,
            wire: duplicate,
        },
    );
    assert_eq!(links.len(), 1);
    assert!(links.peers[&2].preferred);
    for id in 3..=9 {
        let (wire, _other) = pair();
        links.insert(
            &driver,
            Opened {
                id,
                outbound: true,
                wire,
            },
        );
    }
    assert_eq!(
        links.len(),
        MAX_PEERS - 1,
        "local participant also occupies a slot"
    );
    assert!(!links.contains(9));
    drop(node);
}
