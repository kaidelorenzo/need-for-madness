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
        let mut settings = host.view().unwrap().settings.clone();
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
        let mut settings = host.view().unwrap().settings.clone();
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

#[test]
fn guest_custom_cars_and_host_tracks_are_available_to_every_committed_peer() {
    use nfm_content::{RaceOptions, manifest::Manifest};
    for kind in [Kind::Authoritative, Kind::Casual] {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("tracks")).unwrap();
        std::fs::write(root.path().join("tracks/custom.toml"), "music = 8").unwrap();
        std::fs::write(
            root.path().join("tracks/custom.txt"),
            include_str!("../../../../assets/stages/3.txt"),
        )
        .unwrap();
        let mut host = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings {
                custom_stage: Some("tracks/custom.txt".into()),
                ..Settings::default()
            },
            PlayerSelection::default(),
        )
        .unwrap();
        let row = include_str!("../../../nfm-sim/tests/fixtures/custom_car.csv")
            .lines()
            .next()
            .unwrap()
            .split(',')
            .collect::<Vec<_>>();
        let source = format!(
            "{}\nstat({})\nphysics({})",
            include_str!("../../../../assets/models/2000tornados.rad"),
            row[..5].join(","),
            row[5..21].join(",")
        );
        let key = shared_car_key(&source).unwrap();
        let mut guest = Lobby::join(
            host.local_addr().unwrap(),
            PlayerSelection {
                car: Some(key.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        guest.share_car(source).unwrap();
        pump(&mut host, &mut [&mut guest], |h, g| {
            h.shared_cars().contains_key(&key) && g[0].view() == h.view()
        });
        ready_all(&mut host, &mut [&mut guest]);
        let humans = PlayerCount::new(2).unwrap();
        let options = RaceOptions {
            stage: "tracks/custom.txt".into(),
            directory: Some(root.path().to_owned()),
            cars: vec!["2000tornados".into(), key],
            ..Default::default()
        };
        let bundle =
            Manifest::pack_with_cars(&options, humans, Some(root.path()), &host.shared_cars())
                .unwrap()
                .encode()
                .unwrap();
        host.start(bundle).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut launches = Vec::new();
        while launches.len() < 2 {
            host.poll().unwrap();
            guest.poll().unwrap();
            for lobby in [&mut host, &mut guest] {
                if let Some(launch) = lobby.take_launch().unwrap() {
                    launches.push(launch);
                }
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        drop(root);
        let cache = tempfile::tempdir().unwrap();
        let hashes: Vec<_> = launches
            .iter()
            .map(|launch| {
                Manifest::decode(&launch.manifest, humans)
                    .unwrap()
                    .materialize_in(cache.path())
                    .unwrap()
                    .load(humans)
                    .unwrap()
                    .fingerprint()
            })
            .collect();
        assert_eq!(hashes[0], hashes[1]);
    }
}

#[test]
fn large_music_transfer_stays_alive_while_its_start_frame_is_incomplete() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut guest = Lobby::join(host.local_addr().unwrap(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| g[0].view() == h.view());
    ready_all(&mut host, &mut [&mut guest]);
    // Larger than the old package limit; each poll transfers at most 64 KiB.
    let manifest = vec![7; 3 * 1024 * 1024];
    host.start(manifest.clone()).unwrap();
    let began = Instant::now();
    let mut launches = Vec::new();
    for tick in 0..512 {
        let now = began + Duration::from_secs(tick);
        for lobby in [&mut host, &mut guest] {
            match &mut lobby.role {
                Role::Host(host) => host.poll(now).unwrap(),
                Role::Guest(guest) => guest.poll(now).unwrap(),
            }
            if let Some(launch) = lobby.take_launch().unwrap() {
                assert_eq!(launch.manifest, manifest);
                launches.push(launch);
            }
        }
        if launches.len() == 2 {
            assert!(tick > 15, "transfer must span the former idle timeout");
            return;
        }
        thread::sleep(Duration::from_millis(1));
    }
    panic!("large lobby transfer never completed");
}

#[test]
fn persistent_lobby_can_keep_alive_return_and_commit_multiple_races() {
    for kind in [Kind::Casual, Kind::Authoritative] {
        let mut host = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings::default(),
            PlayerSelection::default(),
        )
        .unwrap();
        let mut guest =
            Lobby::join(host.local_addr().unwrap(), PlayerSelection::default()).unwrap();
        pump(&mut host, &mut [&mut guest], |h, g| g[0].view() == h.view());
        let ids: Vec<_> = host
            .view()
            .unwrap()
            .members
            .iter()
            .map(|member| member.id)
            .collect();
        for round in 0..2_u8 {
            ready_all(&mut host, &mut [&mut guest]);
            host.start(vec![round + 1]).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut launches = Vec::new();
            while launches.len() < 2 {
                for lobby in [&mut host, &mut guest] {
                    lobby.poll().unwrap();
                    if let Some(launch) = lobby.take_launch().unwrap() {
                        launches.push(launch);
                    }
                }
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(launches[0].manifest, [round + 1]);
            assert_eq!(launches[0].view, launches[1].view);
            let generation = launches[0].view.generation;
            // Keep TCP control alive while gameplay owns its UDP sockets.
            let began = Instant::now();
            for tick in 1..=20 {
                let now = began + Duration::from_secs(tick * 2);
                for lobby in [&mut host, &mut guest] {
                    match &mut lobby.role {
                        Role::Host(h) => h.poll(now).unwrap(),
                        Role::Guest(g) => g.poll(now).unwrap(),
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
            assert!(guest.return_to_lobby().is_err());
            host.return_to_lobby().unwrap();
            pump(&mut host, &mut [&mut guest], |h, g| {
                h.returning() && g[0].returning()
            });
            drop(launches); // The game drops the previous race before resuming.
            host.resume().unwrap();
            guest.resume().unwrap();
            pump(&mut host, &mut [&mut guest], |h, g| g[0].view() == h.view());
            let view = host.view().unwrap();
            assert!(view.generation > generation);
            assert!(view.members.iter().all(|member| !member.ready));
            assert_eq!(
                view.members
                    .iter()
                    .map(|member| member.id)
                    .collect::<Vec<_>>(),
                ids
            );
            let mut settings = view.settings.clone();
            settings.stage += 1;
            host.settings(settings).unwrap();
            pump(&mut host, &mut [&mut guest], |h, g| g[0].view() == h.view());
        }
    }
}

#[test]
fn a_departed_race_guest_does_not_prevent_the_remaining_group_returning() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut a = Lobby::join(host.local_addr().unwrap(), PlayerSelection::default()).unwrap();
    let mut b = Lobby::join(host.local_addr().unwrap(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |h, g| {
        h.view().unwrap().members.len() == 3 && g.iter().all(|g| g.view() == h.view())
    });
    ready_all(&mut host, &mut [&mut a, &mut b]);
    host.start(vec![1]).unwrap();
    let mut launches = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while launches.len() < 3 {
        for lobby in [&mut host, &mut a, &mut b] {
            lobby.poll().unwrap();
            if let Some(launch) = lobby.take_launch().unwrap() {
                launches.push(launch);
            }
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    let departed = b.local_id();
    drop(b);
    host.return_to_lobby().unwrap();
    pump(&mut host, &mut [&mut a], |h, g| {
        h.returning() && g[0].returning()
    });
    drop(launches);
    host.resume().unwrap();
    a.resume().unwrap();
    pump(&mut host, &mut [&mut a], |h, g| h.view() == g[0].view());
    assert_eq!(host.view().unwrap().members.len(), 2);
    assert!(
        host.view()
            .unwrap()
            .members
            .iter()
            .all(|m| m.id != departed && !m.ready)
    );
}
