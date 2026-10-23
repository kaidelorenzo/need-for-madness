//! Real sockets with service polls gated at ownership transitions. Room workers
//! remain live; these are not mocked transfer or connection implementations.
use super::*;
use nfm_net::{
    lobby::Lobby,
    region::{Config, Node},
    rooms::Client,
};
use nfm_sim::player::PlayerSelection;
use std::net::{SocketAddr, TcpListener};
fn address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn instance(peers: Vec<SocketAddr>) -> (Service, SocketAddr) {
    let public = address();
    let internal = address();
    let node = Node::with_secret(
        Config {
            name: "chain-tests".into(),
            bind: internal,
            advertise: internal,
            public,
            peers,
            secret_env: "UNUSED_TEST_SECRET".into(),
        },
        "test-region-secret-at-least-32-bytes",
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
struct Region {
    servers: Vec<Service>,
    browser: Client,
    driver: Lobby,
    watcher: Lobby,
    original: Room,
}
impl Region {
    fn new() -> Self {
        let (a, seed) = instance(vec![]);
        let (b, _) = instance(vec![seed]);
        let (c, _) = instance(vec![seed]);
        let mut servers = vec![a, b, c];
        let mut browser = Client::connect(servers[0].local_addr().unwrap()).unwrap();
        wait(|| {
            for server in &mut servers {
                server.poll().unwrap();
            }
            browser.poll().unwrap();
            browser.connected() && servers.iter().all(|s| s.regional_peers().len() == 2)
        });
        browser.create(false).unwrap();
        let mut room = None;
        wait(|| {
            for server in &mut servers {
                server.poll().unwrap();
            }
            browser.poll().unwrap();
            room = browser.take_invitation().map(|(r, _)| r);
            room.is_some()
        });
        let original = room.unwrap();
        let driver = Lobby::join_as(
            original.address,
            PlayerSelection::default(),
            browser.nonce,
            original.key.clone(),
        )
        .unwrap();
        let watcher = Lobby::spectate_as(
            original.address,
            PlayerSelection::default(),
            12345,
            original.key.clone(),
        )
        .unwrap();
        let mut region = Self {
            servers,
            browser,
            driver,
            watcher,
            original,
        };
        region.until(true, |r| {
            r.driver
                .view()
                .is_some_and(|v| v.members.len() == 1 && v.spectators.len() == 1)
        });
        region
    }
    fn id(&self, index: usize) -> u64 {
        self.servers[index].region.as_ref().unwrap().instance().id
    }
    fn public(&self, index: usize) -> SocketAddr {
        self.servers[index].local_addr().unwrap()
    }
    fn until(&mut self, clients: bool, done: impl Fn(&Self) -> bool) {
        wait(|| {
            for server in &mut self.servers {
                server.poll().unwrap();
            }
            if clients {
                self.browser.poll().unwrap();
                self.driver.poll().unwrap();
                self.watcher.poll().unwrap();
            }
            done(self)
        });
    }
    fn owned(&self, index: usize, generation: u64) -> bool {
        self.servers[index]
            .rooms
            .get(&self.original.id)
            .is_some_and(|r| {
                r.summary().generation == self.original.generation + generation
                    && r.forwarding.is_none()
            })
    }
    fn assert_arrival(&mut self, index: usize, generation: u64) {
        let identity = self.driver.local_id();
        self.until(true, |r| {
            r.owned(index, generation)
                && r.driver.directory() == Some(r.public(index))
                && r.watcher.directory() == Some(r.public(index))
                && r.browser.address == r.public(index)
        });
        assert_eq!(self.driver.local_id(), identity);
        let view = self.driver.view().unwrap();
        assert_eq!(view.owner, identity);
        assert_eq!(view.members.len(), 1);
        assert_eq!(view.spectators, vec![12345]);
        assert_eq!(view.room_key.as_deref(), Some(self.original.key.as_str()));
        assert!(self.browser.rooms.is_empty(), "private room became listed");
    }
    fn prepare(&mut self) {
        let target = self.id(1);
        self.servers[0].drain_to(target).unwrap();
        wait(|| {
            self.servers[1].poll().unwrap();
            self.servers[0].poll().unwrap();
            self.servers[0]
                .handoffs
                .outgoing
                .values()
                .any(|o| o.phase == Phase::Committing)
        });
        assert!(!self.servers[1].handoffs.incoming.is_empty());
    }
}
#[track_caller]
fn wait(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while !done() {
        assert!(Instant::now() < deadline, "chained drain stalled");
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn a_prepared_import_commits_and_moves_on_when_the_receiver_stops() {
    let mut r = Region::new();
    r.prepare();
    let c = r.id(2);
    r.servers[1].drain_to(c).unwrap();
    // Clients stay at A until both ownership changes have completed.
    r.until(false, |r| r.owned(2, 2));
    r.assert_arrival(2, 2);
    assert!(r.servers[0].handoffs.outgoing.is_empty());
    assert!(r.servers[1].handoffs.incoming.is_empty());
    r.until(true, |r| r.servers[..2].iter().all(Service::is_drained));
}
#[test]
fn an_unprepared_transfer_skips_a_draining_destination() {
    let mut r = Region::new();
    let (b, c) = (r.id(1), r.id(2));
    r.servers[0].drain_to(b).unwrap();
    // Queue an offer without allowing B to prepare it.
    wait(|| {
        r.servers[0].poll().unwrap();
        !r.servers[0].handoffs.outgoing.is_empty()
    });
    r.servers[1].drain_to(c).unwrap();
    r.assert_arrival(2, 1);
    assert!(r.servers[1].rooms.is_empty());
}
#[test]
fn delayed_commit_receipts_and_clients_follow_the_latest_owner() {
    let mut r = Region::new();
    r.prepare();
    // Flush A's commit, then pause A while B commits and moves to C.
    r.servers[0].poll().unwrap();
    wait(|| {
        r.servers[1].poll().unwrap();
        r.owned(1, 1)
    });
    let c = r.id(2);
    r.servers[1].drain_to(c).unwrap();
    wait(|| {
        r.servers[1].poll().unwrap();
        r.servers[2].poll().unwrap();
        r.owned(2, 2)
    });
    r.assert_arrival(2, 2);
    assert!(r.servers[0].handoffs.outgoing.is_empty());
    r.until(true, |r| r.servers[1].is_drained());
    // A duplicate old Commit returns C's record even after B's forwarding
    // room has closed; receipts must not depend on that temporary handle.
    let a = r.id(0);
    let old = Room {
        generation: r.original.generation + 1,
        server: r.public(1),
        ..r.original.clone()
    };
    r.servers[1].commit_import(a, 123, &old).unwrap();
    let destination = r.public(2);
    wait(|| {
        r.servers[1]
            .region
            .as_mut()
            .unwrap()
            .poll(Instant::now())
            .unwrap();
        let source = r.servers[0].region.as_mut().unwrap();
        source.poll(Instant::now()).unwrap();
        while let Some(Event::Transfer { message, .. }) = source.take_event() {
            if let Transfer::Committed { id: 123, room } = message {
                assert_eq!(room.server, destination);
                assert_eq!(room.generation, old.generation + 1);
                return true;
            }
        }
        false
    });
    r.assert_arrival(2, 2);
}
#[test]
fn simultaneous_drains_wait_without_a_successor_and_resume_when_one_joins() {
    let mut r = Region::new();
    let seed = r.servers[0].region.as_ref().unwrap().instance().internal;
    for server in &mut r.servers {
        server.drain().unwrap();
    }
    wait(|| {
        for server in &mut r.servers {
            server.poll().unwrap();
        }
        r.servers
            .iter()
            .all(|s| s.drain.as_ref().unwrap().destination.is_none())
    });
    assert!(r.owned(0, 0));
    r.browser.create(false).unwrap();
    r.until(true, |r| r.browser.error.is_some());
    assert!(r.browser.error.take().unwrap().contains("draining"));
    let (replacement, _) = instance(vec![seed]);
    r.servers.push(replacement);
    r.assert_arrival(3, 1);
}

#[test]
fn cancelled_preparations_ignore_delayed_offers_prepared_and_commit_messages() {
    let mut r = Region::new();
    let target = r.id(1);
    r.servers[0].drain_to(target).unwrap();
    // Leave A's Prepared response unread: no Commit has been sent.
    wait(|| {
        r.servers[0].poll().unwrap();
        r.servers[1].poll().unwrap();
        !r.servers[1].handoffs.incoming.is_empty()
    });
    let (&id, staged) = r.servers[1].handoffs.incoming.iter().next().unwrap();
    let prepared = staged.room.clone();
    let out = r.servers[0].handoffs.outgoing.get_mut(&id).unwrap();
    assert!(out.phase == Phase::Offering);
    out.phase = Phase::Retargeting;
    let payload = out.payload.clone();
    let source = r.id(0);
    r.servers[1]
        .transfer_event(source, Transfer::Abort { id }, Instant::now())
        .unwrap();
    r.servers[1].offer(source, id, &r.original, &payload);
    r.servers[1].commit_import(source, id, &prepared).unwrap();
    assert!(r.servers[1].handoffs.incoming.is_empty());
    assert!(!r.servers[1].rooms.contains_key(&r.original.id));
    // Stop B so A's next preparation goes to C. Its delayed Prepared must not
    // undo the already cancelled attempt or commit a second owner.
    let c = r.id(2);
    r.servers[1].drain_to(c).unwrap();
    r.assert_arrival(2, 1);
}

#[test]
fn an_empty_successor_can_exit_before_reading_the_offer() {
    let mut r = Region::new();
    let (b, c) = (r.id(1), r.id(2));
    r.servers[0].drain_to(b).unwrap();
    wait(|| {
        r.servers[0].poll().unwrap();
        r.servers[0]
            .handoffs
            .outgoing
            .values()
            .any(|o| o.phase == Phase::Offering)
    });
    r.servers[1].drain_to(c).unwrap();
    assert!(r.servers[1].is_drained());
    // B exits cleanly without consuming A's queued offer or cancellation.
    drop(r.servers.remove(1));
    r.assert_arrival(1, 1);
    assert!(r.servers[0].handoffs.outgoing.is_empty());
}

#[test]
fn a_receiver_drains_its_own_room_and_a_concurrent_import_together() {
    let mut r = Region::new();
    let mut browser = Client::connect(r.public(1)).unwrap();
    wait(|| {
        for server in &mut r.servers {
            server.poll().unwrap();
        }
        browser.poll().unwrap();
        browser.connected()
    });
    browser.create(true).unwrap();
    let mut room = None;
    wait(|| {
        for server in &mut r.servers {
            server.poll().unwrap();
        }
        browser.poll().unwrap();
        room = browser.take_invitation().map(|(room, _)| room);
        room.is_some()
    });
    let room = room.unwrap();
    let mut second = Lobby::join_as(
        room.address,
        PlayerSelection::default(),
        browser.nonce,
        room.key.clone(),
    )
    .unwrap();
    wait(|| {
        r.servers[1].poll().unwrap();
        second.poll().unwrap();
        second.view().is_some()
    });
    r.prepare();
    let c = r.id(2);
    r.servers[1].drain_to(c).unwrap();
    wait(|| {
        for server in &mut r.servers {
            server.poll().unwrap();
        }
        r.browser.poll().unwrap();
        browser.poll().unwrap();
        r.driver.poll().unwrap();
        r.watcher.poll().unwrap();
        second.poll().unwrap();
        r.driver.directory() == Some(r.public(2))
            && second.directory() == Some(r.public(2))
            && browser.address == r.public(2)
    });
    assert!(r.owned(2, 2));
    let migrated = r.servers[2].rooms.get(&room.id).unwrap();
    assert_eq!(migrated.summary().generation, room.generation + 1);
    assert_eq!(migrated.summary().key, room.key);
    assert_eq!(second.view().unwrap().owner, browser.nonce);
    assert_eq!(r.servers[2].rooms.len(), 2);
}
