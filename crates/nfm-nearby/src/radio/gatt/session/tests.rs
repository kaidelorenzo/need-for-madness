use super::*;
use futures::{
    SinkExt, StreamExt,
    io::{AsyncReadExt, AsyncWriteExt},
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn public_presence_tracks_advertisement_without_opening_a_session() {
    let mut sessions = Sessions::new(1, 7);
    for presence in [None, Some([1; 9]), Some([2; 9]), None] {
        sessions.presence = presence;
        let (reply, mut response) = oneshot::channel();
        Request::Read {
            characteristic: super::super::PRESENCE,
            client: "browser".into(),
            offset: 0,
            reply,
        }
        .handle(&mut sessions);
        assert_eq!(
            response.try_recv().unwrap().unwrap().ok(),
            presence.map(|bytes| bytes.to_vec())
        );
        assert!(sessions.peers.is_empty());
    }
}
fn pair() -> (Rc<RefCell<Sessions>>, Rc<RefCell<Sessions>>) {
    let a = Rc::new(RefCell::new(Sessions::new(1, 7)));
    let b = Rc::new(RefCell::new(Sessions::new(2, 7)));
    a.borrow_mut().ensure(2).unwrap();
    b.borrow_mut().ensure(1).unwrap();
    let hello = a.borrow().peers[&2].opening(7, 1);
    b.borrow_mut().receive_open("a", &hello).unwrap();
    let hello = b.borrow().peers[&1].opening(7, 2);
    a.borrow_mut().receive_open("b", &hello).unwrap();
    (a, b)
}
fn pipe(
    from: &Rc<RefCell<Sessions>>,
    to: &Rc<RefCell<Sessions>>,
    peer: u64,
    client: &'static str,
    limit: usize,
) -> Pipe {
    let own = from.borrow().peers[&peer].own;
    let remote = from.borrow().peers[&peer].remote.unwrap();
    let to = to.clone();
    from.borrow_mut()
        .pipe(
            peer,
            own,
            remote,
            limit,
            Box::new(move |value| {
                assert!(value.len() <= limit);
                let result = to.borrow().receive_data(client, &value);
                async move {
                    nfm_runtime::yield_now().await;
                    result
                }
                .boxed_local()
            }),
        )
        .unwrap()
        .unwrap()
}
#[test]
fn all_platforms_use_identical_bidirectional_framing_at_minimum_and_larger_mtu() {
    use tokio_util::{codec::Framed, compat::FuturesAsyncReadCompatExt};
    for limit in [20, 182, 244, 512] {
        let (a, b) = pair();
        let (a, b) = (
            Framed::new(
                pipe(&a, &b, 2, "a", limit).compat(),
                super::super::super::wire::codec(),
            ),
            Framed::new(
                pipe(&b, &a, 1, "b", limit).compat(),
                super::super::super::wire::codec(),
            ),
        );
        futures::executor::block_on(async {
            let (a, b) = futures::future::join(
                super::super::super::wire::handshake(a, 1, 7, Some(2), true),
                super::super::super::wire::handshake(b, 2, 7, Some(1), false),
            )
            .await;
            let (mut a, mut b) = (a.unwrap().wire, b.unwrap().wire);
            let payload = vec![42; super::super::super::MAX_MESSAGE];
            let (sent, read) =
                futures::future::join(a.send(bytes::Bytes::copy_from_slice(&payload)), b.next())
                    .await;
            sent.unwrap();
            assert_eq!(read.unwrap().unwrap().as_ref(), payload);
            let (sent, read) =
                futures::future::join(b.send(bytes::Bytes::from_static(b"reply")), a.next()).await;
            sent.unwrap();
            assert_eq!(read.unwrap().unwrap().as_ref(), b"reply");
        });
    }
}
#[test]
fn replacement_streams_reject_old_writes_in_both_directions() {
    let (a, b) = pair();
    let (cancel, mut canceled) = oneshot::channel();
    a.borrow_mut().peers.get_mut(&2).unwrap().pending = Some(cancel);
    let old_a = a.borrow().peers[&2].own;
    let old_b = b.borrow().peers[&1].own;
    b.borrow_mut().remove(1);
    b.borrow_mut().ensure(1).unwrap();
    let hello = a.borrow().peers[&2].opening(7, 1);
    b.borrow_mut().receive_open("a", &hello).unwrap();
    let hello = b.borrow().peers[&1].opening(7, 2);
    assert!(a.borrow_mut().receive_open("b", &hello).unwrap().1);
    assert!(canceled.try_recv().is_err());
    assert!(a.borrow().peers[&2].pending.is_none());
    let bytes = |source: u32, destination: u32| {
        [
            source.to_le_bytes().as_slice(),
            destination.to_le_bytes().as_slice(),
            b"old",
        ]
        .concat()
    };
    assert!(b.borrow().receive_data("a", &bytes(old_a, old_b)).is_err());
    assert!(a.borrow().receive_data("b", &bytes(old_b, old_a)).is_err());
    let (mut write, mut read) = (pipe(&a, &b, 2, "a", 20), pipe(&b, &a, 1, "b", 20));
    futures::executor::block_on(async {
        let mut bytes = [0; 3];
        let (write, read) =
            futures::future::join(write.write_all(b"new"), read.read_exact(&mut bytes)).await;
        write.unwrap();
        read.unwrap();
        assert_eq!(&bytes, b"new");
    });
}
#[test]
fn stale_open_and_wrong_native_clients_cannot_resurrect_or_write_a_session() {
    let (a, b) = pair();
    let old = a.borrow().peers[&2].opening(7, 1);
    assert!(b.borrow_mut().receive_open("impostor", &old).is_err());
    b.borrow_mut().remove(1);
    assert!(b.borrow_mut().receive_open("a", &old).is_err());
    assert_eq!(b.borrow().peers.len(), 0);
    a.borrow_mut().remove(2);
    a.borrow_mut().ensure(2).unwrap();
    b.borrow_mut()
        .receive_open("a", &a.borrow().peers[&2].opening(7, 1))
        .unwrap();
    assert_eq!(b.borrow().peers.len(), 1);
}
#[test]
fn a_write_does_not_complete_before_native_att_acknowledgement() {
    let (a, b) = pair();
    let own = a.borrow().peers[&2].own;
    let remote = b.borrow().peers[&1].own;
    let (ack, received) = oneshot::channel();
    let received = Rc::new(RefCell::new(Some(received)));
    let mut pipe = a
        .borrow_mut()
        .pipe(
            2,
            own,
            remote,
            20,
            Box::new(move |_| {
                let wait = received.borrow_mut().take().unwrap();
                async move { wait.await.map_err(io::Error::other) }.boxed_local()
            }),
        )
        .unwrap()
        .unwrap();
    assert!(pipe.write(b"input").now_or_never().is_none());
    ack.send(()).unwrap();
    assert_eq!(
        futures::executor::block_on(pipe.write(b"input")).unwrap(),
        5
    );
}

#[test]
fn a_restarted_node_replaces_its_old_native_client_binding() {
    let (a, b) = pair();
    let mut previous = pipe(&b, &a, 1, "b", 20);
    let mut restarted = Sessions::new(3, 7);
    restarted.ensure(2).unwrap();
    b.borrow_mut()
        .receive_open("a", &restarted.peers[&2].opening(7, 3))
        .unwrap();
    assert!(!b.borrow().peers.contains_key(&1));
    assert!(b.borrow().peers.contains_key(&3));
    let mut bytes = [0; 1];
    assert_eq!(
        futures::executor::block_on(previous.read(&mut bytes)).unwrap(),
        0
    );
}
#[test]
fn malformed_values_and_full_ingress_are_refused_before_att_success() {
    let (a, b) = pair();
    let own = a.borrow().peers[&2].own;
    let remote = b.borrow().peers[&1].own;
    let mut value = [
        own.to_le_bytes().as_slice(),
        remote.to_le_bytes().as_slice(),
        b"data",
    ]
    .concat();
    assert!(b.borrow().receive_data("other", &value).is_err());
    for _ in 0..128 {
        b.borrow().receive_data("a", &value).unwrap();
    }
    assert_eq!(
        b.borrow().receive_data("a", &value).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    value.resize(513, 0);
    assert!(b.borrow().receive_data("a", &value).is_err());
    assert!(b.borrow().receive_data("a", &[0; 8]).is_err());
}

#[test]
fn encrypted_opens_supply_both_epochs_without_status_reads() {
    let mut guest = Sessions::new(1, 7);
    let mut host = Sessions::new(2, 7);
    host.ensure(3).unwrap();
    let guest_open = guest.ensure(2).unwrap().opening(7, 1);
    let mut waiting = guest.ensure(2).unwrap().remote_epoch();
    host.receive_open("guest", &guest_open).unwrap();
    let peer = host.ensure(1).unwrap();
    assert_eq!(peer.remote_epoch().try_recv().unwrap(), Some(1));
    let host_open = peer.opening(7, 2);
    assert!(guest.receive_open("host", &host_open[..10]).is_err());
    assert_eq!(waiting.try_recv().unwrap(), None);
    guest.receive_open("host", &host_open).unwrap();
    assert_eq!(waiting.try_recv().unwrap(), Some(2));
    // Older clients may still read STATUS after their OPEN.
    assert_eq!(host.read_status("guest").unwrap(), 2_u32.to_le_bytes());
}

#[test]
fn a_cancelled_open_cannot_complete_from_a_later_session() {
    let mut guest = Sessions::new(1, 7);
    let mut waiting = guest.ensure(2).unwrap().remote_epoch();
    guest.remove(2);
    let mut host = Sessions::new(2, 7);
    guest
        .receive_open("host", &host.ensure(1).unwrap().opening(7, 2))
        .unwrap();
    assert!(waiting.try_recv().is_err());
}
