use super::*;
use std::{thread, time::Duration};
fn pump(host: &mut Lobby, guests: &mut [&mut Lobby], done: impl Fn(&Lobby, &[&mut Lobby]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        host.poll().unwrap();
        for guest in guests.iter_mut() {
            guest.poll().unwrap();
        }
        if done(host, guests) {
            return;
        }
        assert!(Instant::now() < deadline, "lobby did not converge");
        thread::sleep(Duration::from_millis(1));
    }
}
fn ready_all(host: &mut Lobby, guests: &mut [&mut Lobby]) {
    let selection = host.view().unwrap().members[0].selection.clone();
    host.select(selection, true).unwrap();
    for guest in guests.iter_mut() {
        let selection = guest
            .view()
            .unwrap()
            .members
            .iter()
            .find(|m| m.id == guest.local_id())
            .unwrap()
            .selection
            .clone();
        guest.select(selection, true).unwrap();
    }
    pump(host, guests, |h, g| {
        h.view().unwrap().can_start() && g.iter().all(|g| g.view() == h.view())
    });
}
#[test]
fn shares_all_peers_invalidates_readiness_and_commits_the_same_roster() {
    for kind in [Kind::Casual, Kind::Authoritative] {
        let mut host = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings::default(),
            PlayerSelection::default(),
        )
        .unwrap();
        let address = host.local_addr().unwrap();
        let mut a = Lobby::join(address, PlayerSelection::default()).unwrap();
        let mut b = Lobby::join(address, PlayerSelection::default()).unwrap();
        pump(&mut host, &mut [&mut a, &mut b], |h, g| {
            g.iter().all(|g| g.view() == h.view()) && h.view().unwrap().members.len() == 3
        });
        let mut settings = host.view().unwrap().settings;
        settings.stage = 26;
        host.settings(settings).unwrap();
        pump(&mut host, &mut [&mut a, &mut b], |h, g| {
            g.iter().all(|g| g.view() == h.view())
        });
        let selected = PlayerSelection {
            nickname: Some("Shark".into()),
            car: Some("2000tornados".into()),
            paint: Some(nfm_sim::definition::CarPaint {
                primary: Some([40, 80, 200]),
                secondary: None,
            }),
        };
        a.select(selected.clone(), true).unwrap();
        pump(&mut host, &mut [&mut a, &mut b], |h, g| {
            h.view()
                .unwrap()
                .members
                .iter()
                .any(|m| m.selection == selected)
                && g.iter().all(|g| g.view() == h.view())
        });
        assert!(
            !a.view()
                .unwrap()
                .members
                .iter()
                .find(|m| m.id == a.local_id())
                .unwrap()
                .ready,
            "changing a selection clears readiness"
        );
        ready_all(&mut host, &mut [&mut a, &mut b]);
        // A ready roster must explicitly accept changed rules.
        let mut settings = host.view().unwrap().settings;
        settings.bots = 1;
        host.settings(settings).unwrap();
        pump(&mut host, &mut [&mut a, &mut b], |h, g| {
            g.iter().all(|g| g.view() == h.view())
        });
        assert!(host.view().unwrap().members.iter().all(|m| !m.ready));
        ready_all(&mut host, &mut [&mut a, &mut b]);
        host.start(vec![1, 2, 3]).unwrap();
        let mut launches = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            host.poll().unwrap();
            a.poll().unwrap();
            b.poll().unwrap();
            for lobby in [&mut host, &mut a, &mut b] {
                if let Some(launch) = lobby.take_launch().unwrap() {
                    launches.push(launch);
                }
            }
            if launches.len() == 3 {
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        assert!(
            launches
                .iter()
                .all(|l| l.view == launches[0].view && l.manifest == [1, 2, 3])
        );
        assert_eq!(launches[0].view.members.len(), 3);
        assert!(
            launches[0]
                .view
                .members
                .iter()
                .all(|m| m.address.ip().is_loopback())
        );
    }
}
#[test]
fn leaving_and_removing_players_keeps_the_lobby_open() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut guest = Lobby::join(host.local_addr().unwrap(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        h.view().unwrap().members.len() == 2 && g[0].view() == h.view()
    });
    let generation = host.view().unwrap().generation;
    drop(guest);
    pump(&mut host, &mut [], |h, _| {
        h.view().unwrap().members.len() == 1
    });
    assert!(host.view().unwrap().generation > generation);
    let mut guest = Lobby::join(host.local_addr().unwrap(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        h.view().unwrap().members.len() == 2 && g[0].view() == h.view()
    });
    host.remove(guest.local_id()).unwrap();
    assert_eq!(host.view().unwrap().members.len(), 1);
    assert!(host.start(vec![1]).is_err());
}
#[test]
fn parses_ipv4_ipv6_and_explicit_ports() {
    assert_eq!(parse_address("192.168.1.2").unwrap().port(), 7000);
    assert_eq!(
        parse_address("::1").unwrap(),
        "[::1]:7000".parse::<SocketAddr>().unwrap()
    );
    assert_eq!(parse_address("[::1]:7001").unwrap().port(), 7001);
    for bad in ["", "localhost", "127.0.0.1:0", "0.0.0.0"] {
        assert!(parse_address(bad).is_err());
    }
}
