use super::*;
use std::{
    net::TcpListener,
    time::{Duration, Instant},
};
fn free() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn node(peers: Vec<SocketAddr>, region: &str, secret: &str) -> Node {
    let bind = free();
    Node::with_secret(
        Config {
            name: region.into(),
            bind,
            advertise: bind,
            public: free(),
            peers,
            secret_env: "TEST_SECRET".into(),
        },
        secret,
    )
    .unwrap()
}
const KEY: &str = "test-secret-with-at-least-32-characters";
fn room(node: &Node, id: u64) -> Room {
    Room {
        id,
        generation: 1,
        server: node.instance().public,
        key: format!("{id:032x}"),
        listed: true,
        address: free(),
        players: 1,
        capacity: 7,
        stage: 1,
        racing: false,
    }
}
#[track_caller]
fn converge(nodes: &mut [&mut Node], done: impl Fn(&[&mut Node]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        for node in nodes.iter_mut() {
            node.poll(Instant::now()).unwrap();
        }
        if done(nodes) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "regional directory did not converge"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn three_instances_push_changes_removals_and_resynchronize_a_new_browser_node() {
    let mut a = node(vec![], "east", KEY);
    let seed = a.instance().internal;
    let mut b = node(vec![seed], "east", KEY);
    let mut c = node(vec![seed], "east", KEY);
    let first = room(&a, 1);
    let second = room(&b, 2);
    a.publish(vec![first.clone()]).unwrap();
    b.publish(vec![second.clone()]).unwrap();
    converge(&mut [&mut a, &mut b, &mut c], |n| {
        n.iter()
            .all(|n| n.peers().len() == 2 && n.directory().len() == 2)
    });
    let mut changed = first.clone();
    changed.racing = true;
    changed.players = 3;
    a.publish(vec![changed.clone()]).unwrap();
    b.publish(vec![]).unwrap();
    converge(&mut [&mut a, &mut b, &mut c], |n| {
        n.iter().all(|n| n.directory() == vec![changed.clone()])
    });
    let mut d = node(vec![c.instance().internal], "east", KEY);
    converge(&mut [&mut a, &mut b, &mut c, &mut d], |n| {
        n.iter()
            .all(|n| n.peers().len() == 3 && n.directory() == vec![changed.clone()])
    });
    // Only the owner can publish a listing; a peer cannot invent ownership.
    assert!(b.publish(vec![first]).is_err());
}
#[test]
fn a_wrong_secret_or_region_cannot_join_or_read_private_directory_records() {
    let mut a = node(vec![], "east", KEY);
    let seed = a.instance().internal;
    a.publish(vec![room(&a, 1)]).unwrap();
    let mut bad_key = node(vec![seed], "east", "different-secret-at-least-32-bytes");
    let mut bad_region = node(vec![seed], "west", KEY);
    let deadline = Instant::now() + Duration::from_millis(150);
    while Instant::now() < deadline {
        for n in [&mut a, &mut bad_key, &mut bad_region] {
            n.poll(Instant::now()).unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(bad_key.directory(), []);
    assert_eq!(bad_region.directory(), []);
    assert_eq!(a.peers(), []);
}
#[test]
fn an_unreachable_instance_expires_without_blocking_the_remaining_directory() {
    let mut a = node(vec![], "east", KEY);
    let mut b = node(vec![a.instance().internal], "east", KEY);
    let own = room(&a, 1);
    a.publish(vec![own.clone()]).unwrap();
    b.publish(vec![room(&b, 2)]).unwrap();
    converge(&mut [&mut a, &mut b], |n| {
        n.iter().all(|n| n.directory().len() == 2)
    });
    drop(b);
    // Let EOF retire the link, then advance its expiry clock without a real sleep.
    a.poll(Instant::now()).unwrap();
    a.poll(Instant::now() + Duration::from_secs(16)).unwrap();
    assert_eq!(a.directory(), vec![own]);
}
