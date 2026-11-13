use super::*;
use std::time::{Duration, Instant};

fn announcement() -> Announcement {
    Announcement {
        id: 0x1234_5678,
        protocol: 42,
        title: "Racer's game".into(),
        bind: "127.0.0.1:3456".parse().unwrap(),
        players: 1,
        capacity: 7,
        racing: false,
    }
}
fn record(a: &Announcement) -> ResolvedService {
    a.service().unwrap().as_resolved_service()
}
#[test]
fn metadata_roundtrips_without_publishing_credentials() {
    let a = announcement();
    let info = record(&a);
    assert_eq!(info.get_property_val_str("key"), None);
    let g = Game::resolved(&info, 42).unwrap();
    assert_eq!(g.id, a.id);
    assert_eq!(g.title, a.title);
    assert_eq!(g.addresses, [a.bind]);
    assert_eq!((g.players, g.capacity, g.racing), (1, 7, false));
    assert!(Game::resolved(&info, 43).is_none());
}
#[test]
fn invalid_records_and_unroutable_addresses_are_rejected() {
    let mut a = announcement();
    for title in [
        String::new(),
        "a\nb".into(),
        "a".repeat(65),
        "🦀".repeat(64),
    ] {
        a.title = title;
        assert!(a.service().is_err());
    }
    for (players, capacity) in [(1, 0), (1, 1), (8, 7), (1, 9)] {
        let a = Announcement {
            players,
            capacity,
            ..announcement()
        };
        assert!(a.service().is_err());
    }
    let mut info = record(&announcement());
    info.port = 0;
    assert!(Game::resolved(&info, 42).is_none());
    info.port = 3456;
    for ip in ["0.0.0.0", "::", "224.0.0.251", "ff02::fb", "fe80::1"] {
        info.addresses = [ScopedIp::from(ip.parse::<IpAddr>().unwrap())].into();
        assert!(Game::resolved(&info, 42).is_none(), "{ip}");
    }
}
#[test]
fn wildcard_hosts_publish_interfaces_instead_of_an_unspecified_address() {
    for bind in ["0.0.0.0:3456", "[::]:3456"] {
        let info = Announcement {
            bind: bind.parse().unwrap(),
            ..announcement()
        }
        .service()
        .unwrap();
        assert!(info.get_addresses().is_empty());
        assert!(info.is_addr_auto());
    }
}
#[test]
fn catalogue_updates_removes_and_bounds_untrusted_listings() {
    let mut discovery = Discovery::new(42).unwrap();
    for id in 1..=65 {
        let a = Announcement {
            id,
            ..announcement()
        };
        discovery.apply(ServiceEvent::ServiceResolved(Box::new(record(&a))));
    }
    assert_eq!(discovery.games().count(), MAX_ROOMS);
    let a = Announcement {
        id: 1,
        racing: true,
        players: 3,
        ..announcement()
    };
    discovery.apply(ServiceEvent::ServiceResolved(Box::new(record(&a))));
    let updated = discovery.games().find(|g| g.id == 1).unwrap();
    assert_eq!((updated.racing, updated.players), (true, 3));
    let a = Announcement { protocol: 43, ..a };
    discovery.apply(ServiceEvent::ServiceResolved(Box::new(record(&a))));
    assert_eq!(discovery.games().count(), MAX_ROOMS - 1);
    let name = record(&Announcement {
        id: 2,
        ..announcement()
    })
    .fullname;
    discovery.apply(ServiceEvent::ServiceRemoved(SERVICE.into(), name));
    assert_eq!(discovery.games().count(), MAX_ROOMS - 2);
}

/// Needs a multicast-capable local interface; no other machine is required.
#[test]
#[ignore = "uses local multicast; run explicitly on networking hosts"]
fn multicast_announces_updates_and_withdraws_an_actual_host() {
    use mdns_sd::IfKind;
    let mut host = Discovery::new(42).unwrap();
    let mut browser = Discovery::new(42).unwrap();
    host.daemon.enable_interface(IfKind::LoopbackV4).unwrap();
    browser.daemon.enable_interface(IfKind::LoopbackV4).unwrap();
    browser.browse(true).unwrap();
    // Avoid an identity collision with another test process.
    let a = Announcement {
        id: u64::from(std::process::id()),
        ..announcement()
    };
    host.announce(Some(a.clone())).unwrap();
    wait(&mut host, &mut browser, |b| {
        b.games().any(|g| g.id == a.id && !g.racing)
    });
    host.browse(true).unwrap();
    let next = Announcement {
        racing: true,
        players: 3,
        ..a.clone()
    };
    host.announce(Some(next)).unwrap();
    wait(&mut host, &mut browser, |b| {
        b.games()
            .any(|g| g.id == a.id && g.racing && g.players == 3)
    });
    assert!(!host.games().any(|g| g.id == a.id), "hide our own host");
    host.announce(None).unwrap();
    wait(&mut host, &mut browser, |b| {
        !b.games().any(|g| g.id == a.id)
    });
    browser.browse(false).unwrap();
    assert_eq!(browser.games().count(), 0);
}
fn wait(host: &mut Discovery, browser: &mut Discovery, done: impl Fn(&Discovery) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        host.poll().unwrap();
        browser.poll().unwrap();
        if done(browser) {
            return;
        }
        assert!(Instant::now() < deadline, "multicast discovery timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn ipv6_scope_uses_the_receiving_interface_only_for_link_local_addresses() {
    let link_local = "fe80::1234".parse().unwrap();
    assert_eq!(
        scoped_address(link_local, 7000, 4),
        Some("[fe80::1234%4]:7000".parse().unwrap())
    );
    assert!(scoped_address(link_local, 7000, 0).is_none());
    let global = "2001:db8::1234".parse().unwrap();
    assert_eq!(
        scoped_address(global, 7000, 4),
        Some("[2001:db8::1234]:7000".parse().unwrap())
    );
}
