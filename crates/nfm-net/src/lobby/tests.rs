use super::*;
use std::{thread, time::Duration};
#[track_caller]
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
fn bots_fill_only_vacant_racing_slots_up_to_the_requested_count() {
    let host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut view = host.view().unwrap().clone();
    assert!(view.settings.fills_bots());
    view.spectators.push(999);
    for (humans, bots) in [(1, 6), (2, 5), (6, 1), (7, 0), (3, 4)] {
        view.members.resize(humans, view.members[0].clone());
        assert_eq!(view.bot_count(), bots);
    }
    view.settings.bots = 2;
    assert!(!view.settings.fills_bots());
    assert_eq!(view.bot_count(), 2);
    view.settings.bots = 0;
    assert_eq!(view.bot_count(), 0);
}

#[test]
fn lobby_capacity_cannot_exceed_seven_at_creation_or_after_an_edit() {
    let oversized = Settings {
        capacity: PlayerCount::new(8).unwrap(),
        ..Settings::default()
    };
    assert!(oversized.validate(0).is_err());
    for kind in [Kind::Casual, Kind::Authoritative] {
        let mut host = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings::default(),
            PlayerSelection::default(),
        )
        .unwrap();
        assert!(host.settings(oversized.clone()).is_err());
        let settings = &host.view().unwrap().settings;
        assert_eq!(settings.capacity.get(), 7);
        assert!(settings.validate(7).is_ok());
        assert!(settings.validate(8).is_err());
    }
}

#[test]
fn java_bug_fixes_are_editable_in_casual_rooms_and_fixed_by_dedicated_servers() {
    for kind in [Kind::Casual, Kind::Authoritative] {
        let host = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings::default(),
            PlayerSelection::default(),
        )
        .unwrap();
        let view = host.view().unwrap();
        let proposal = Settings {
            java_bug_fixes: false,
            ..view.settings.clone()
        };
        assert_eq!(proposal.validate_change(view).is_ok(), kind == Kind::Casual);
    }
}
#[test]
fn shares_all_peers_invalidates_readiness_and_commits_the_same_roster() {
    for kind in [Kind::Casual, Kind::Authoritative] {
        let mut host = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings {
                experimental_scaling: true,
                scheduled_roughness: false,
                java_bug_fixes: false,
                ..Settings::default()
            },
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
                .all(|m| m.address.socket().unwrap().ip().is_loopback())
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

#[test]
fn spectators_do_not_affect_readiness_and_need_the_room_key() {
    let key = "0123456789abcdef0123456789abcdef".to_owned();
    let owner = 900;
    let mut host = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        Settings::default(),
        owner,
        key.clone(),
        false,
    )
    .unwrap();
    let address = host.host_addr();
    let selection = PlayerSelection::default();
    let mut player = Lobby::join_as(address, selection.clone(), owner, key.clone()).unwrap();
    pump(&mut host, &mut [&mut player], |h, g| {
        h.view().unwrap().members.len() == 1 && g[0].view() == h.view()
    });
    player.select(selection.clone(), true).unwrap();
    pump(&mut host, &mut [&mut player], |h, g| {
        h.view().unwrap().can_start() && g[0].view() == h.view()
    });
    let generation = host.view().unwrap().generation;
    let mut watcher = Lobby::spectate_as(address, selection.clone(), 901, key.clone()).unwrap();
    pump(&mut host, &mut [&mut player, &mut watcher], |h, g| {
        h.view().unwrap().spectators.len() == 1 && g.iter().all(|g| g.view() == h.view())
    });
    assert_eq!(host.view().unwrap().generation, generation);
    assert!(host.view().unwrap().can_start());
    assert!(watcher.is_spectator());
    assert!(!watcher.is_host());
    assert!(watcher.select(selection.clone(), true).is_err());
    assert!(watcher.set_listed(true).is_err());
    assert_eq!(host.connected_players(), 1);
    for listed in [true, false, true] {
        player.set_listed(listed).unwrap();
    }
    pump(&mut host, &mut [&mut player, &mut watcher], |h, g| {
        h.view().unwrap().listed
            && h.view().unwrap().visibility_revision == 3
            && g.iter().all(|g| g.view() == h.view())
    });
    assert_eq!(host.view().unwrap().room_key.as_ref(), Some(&key));
    assert_eq!(host.view().unwrap().generation, generation);
    let mut wrong = Lobby::join_as(address, selection, 902, "wrong".into()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        host.poll().unwrap();
        player.poll().unwrap();
        watcher.poll().unwrap();
        if wrong.poll().is_err() {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(host.view().unwrap().members.len(), 1);
    drop(watcher);
    pump(&mut host, &mut [&mut player], |h, _| {
        h.view().unwrap().spectators.is_empty()
    });
    assert!(host.view().unwrap().can_start());
    assert_eq!(host.view().unwrap().generation, generation);
}

#[test]
fn a_slow_spectator_can_finish_loading_after_players_return() {
    let key = "0123456789abcdef0123456789abcdef".to_owned();
    let selection = PlayerSelection::default();
    let mut host = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        Settings::default(),
        100,
        key.clone(),
        false,
    )
    .unwrap();
    let address = host.host_addr();
    let mut player = Lobby::join_as(address, selection.clone(), 100, key.clone()).unwrap();
    let mut watcher = Lobby::spectate_as(address, selection.clone(), 101, key).unwrap();
    pump(&mut host, &mut [&mut player, &mut watcher], |h, g| {
        h.view().unwrap().spectators.len() == 1 && g.iter().all(|g| g.view() == h.view())
    });
    player.select(selection, true).unwrap();
    pump(&mut host, &mut [&mut player, &mut watcher], |h, g| {
        h.view().unwrap().can_start() && g.iter().all(|g| g.view() == h.view())
    });
    let authority = host.take_authority_socket().unwrap();
    host.start(vec![1]).unwrap();
    // The watcher stops polling before it has even read Start.
    let deadline = Instant::now() + Duration::from_secs(5);
    let launch = loop {
        host.poll().unwrap();
        player.poll().unwrap();
        if let Some(launch) = player.take_launch().unwrap() {
            break launch;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    };
    while let Role::Host(room) = &mut host.role {
        if room.take_commit().is_some() {
            break;
        }
        host.poll().unwrap();
        player.poll().unwrap();
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    host.return_to_lobby().unwrap();
    pump(&mut host, &mut [&mut player], |h, g| {
        h.returning() && g[0].returning()
    });
    drop((authority, launch));
    host.resume().unwrap();
    player.resume().unwrap();
    pump(&mut host, &mut [&mut player, &mut watcher], |_, g| {
        g[1].returning()
    });
    watcher.resume().unwrap();
    pump(&mut host, &mut [&mut player, &mut watcher], |h, g| {
        g.iter().all(|g| g.view() == h.view())
    });
    assert!(watcher.is_spectator());
    assert_eq!(host.view().unwrap().spectators, [101]);
}

fn rejected(host: &mut Lobby, guest: &mut Lobby) -> Error {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        host.poll().unwrap();
        if let Err(error) = guest.poll() {
            return error;
        }
        assert!(Instant::now() < deadline, "connection was not rejected");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn reconnect_restores_identity_and_selection_and_reserves_capacity() {
    let selection = PlayerSelection {
        nickname: Some("Returning driver".into()),
        car: Some("2000tornados".into()),
        paint: Some(nfm_sim::definition::CarPaint {
            primary: Some([15, 55, 120]),
            secondary: None,
        }),
    };
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings {
            capacity: PlayerCount::new(2).unwrap(),
            ..Settings::default()
        },
        PlayerSelection::default(),
    )
    .unwrap();
    let address = host.host_addr();
    let mut guest = Lobby::join(address, selection.clone()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| h.view() == g[0].view());
    ready_all(&mut host, &mut [&mut guest]);
    let ticket = guest.rejoin_ticket().unwrap();
    let id = guest.local_id();
    drop(guest);
    pump(&mut host, &mut [], |h, _| {
        h.view().unwrap().members.len() == 1 && h.has_rejoin_slots()
    });
    let mut stranger = Lobby::join(address, PlayerSelection::default()).unwrap();
    assert!(
        rejected(&mut host, &mut stranger)
            .to_string()
            .contains("reserved")
    );
    let mut forged = ticket.clone();
    forged.credential = "0".repeat(32);
    let mut impostor = Lobby::rejoin(&forged).unwrap();
    assert!(
        rejected(&mut host, &mut impostor)
            .to_string()
            .contains("credentials")
    );
    let mut returning = Lobby::rejoin(&ticket).unwrap();
    pump(&mut host, &mut [&mut returning], |h, g| {
        h.view() == g[0].view() && h.view().unwrap().members.len() == 2
    });
    let member = &host.view().unwrap().members[1];
    assert_eq!(member.id, id);
    assert_eq!(member.selection, selection);
    assert!(!member.ready);
    assert!(!host.has_rejoin_slots());
    // A valid reconnect may replace a TCP channel before its timeout expires.
    let mut replacement = Lobby::rejoin(&ticket).unwrap();
    pump(&mut host, &mut [&mut replacement], |h, g| {
        h.view() == g[0].view() && h.view().unwrap().members.len() == 2
    });
    assert_eq!(replacement.local_id(), id);
    host.poll().unwrap();
    assert!(returning.poll().is_err());
    replacement.leave().unwrap();
    drop(replacement);
    pump(&mut host, &mut [], |h, _| {
        h.view().unwrap().members.len() == 1
    });
    assert!(
        !host.has_rejoin_slots(),
        "deliberate leave releases capacity"
    );
}

#[test]
fn expired_reconnect_cannot_reclaim_a_slot() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut guest = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| h.view() == g[0].view());
    let ticket = guest.rejoin_ticket().unwrap();
    drop(guest);
    pump(&mut host, &mut [], |h, _| h.has_rejoin_slots());
    if let Role::Host(room) = &mut host.role {
        for r in &mut room.reservations {
            r.expires = Instant::now();
        }
    }
    let mut returning = Lobby::rejoin(&ticket).unwrap();
    assert!(
        rejected(&mut host, &mut returning)
            .to_string()
            .contains("expired")
    );
    assert_eq!(host.view().unwrap().members.len(), 1);
}

#[test]
fn ownership_moves_without_changing_the_mesh_or_ready_roster() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let address = host.host_addr();
    let mut guest = Lobby::join(address, PlayerSelection::default()).unwrap();
    let mut watcher = Lobby::spectate(address, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut guest, &mut watcher], |h, g| {
        h.view().unwrap().members.len() == 2
            && h.view().unwrap().spectators.len() == 1
            && g.iter().all(|g| g.view() == h.view())
    });
    let owner = host.local_id();
    let target = guest.local_id();
    assert!(guest.transfer_host(owner, vec![1]).is_err());
    assert!(host.transfer_host(watcher.local_id(), vec![1]).is_err());
    assert!(host.transfer_host(u64::MAX, vec![1]).is_err());
    ready_all(&mut host, &mut [&mut guest]);
    let before = host.view().unwrap().clone();
    host.transfer_host(target, vec![9]).unwrap();
    pump(&mut host, &mut [&mut guest, &mut watcher], |h, g| {
        g.iter().all(|g| g.view() == h.view())
    });
    assert_eq!(host.view().unwrap().generation, before.generation);
    assert_eq!(host.view().unwrap().members, before.members);
    assert_eq!(
        guest.take_host_content(),
        Some((before.players().unwrap(), vec![9].into()))
    );
    assert!(!host.is_host());
    assert!(guest.is_host());
    assert!(host.settings(before.settings.clone()).is_err());
    assert!(host.start(vec![1]).is_err());
    assert!(host.transfer_host(owner, vec![1]).is_err());
    guest.transfer_host(owner, vec![8]).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        h.is_host() && g[0].view() == h.view()
    });
    assert_eq!(
        host.take_host_content(),
        Some((before.players().unwrap(), vec![8].into()))
    );
    host.transfer_host(target, vec![9]).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        g[0].is_host() && g[0].view() == h.view()
    });
    guest.start(vec![1]).unwrap();
    let mut launches = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    while launches.len() < 3 {
        for lobby in [&mut host, &mut guest, &mut watcher] {
            lobby.poll().unwrap();
            if let Some(launch) = lobby.take_launch().unwrap() {
                launches.push(launch);
            }
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(guest.transfer_host(owner, vec![1]).is_err());
    assert!(host.return_to_lobby().is_err());
    guest.return_to_lobby().unwrap();
    pump(&mut host, &mut [&mut guest, &mut watcher], |h, g| {
        h.returning() && g.iter().all(|g| g.returning())
    });
    drop(launches);
    for lobby in [&mut host, &mut guest, &mut watcher] {
        lobby.resume().unwrap();
    }
    pump(&mut host, &mut [&mut guest, &mut watcher], |h, g| {
        g.iter().all(|g| g.view() == h.view())
    });
    guest.leave().unwrap();
    pump(&mut host, &mut [&mut watcher], |h, g| {
        h.is_host() && g[0].view() == h.view()
    });
    assert_eq!(host.host_addr(), address);
}

#[test]
fn ownership_content_retains_its_roster_count_when_another_player_joins() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut successor = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut successor], |h, g| {
        g[0].view() == h.view()
    });
    host.transfer_host(successor.local_id(), vec![7]).unwrap();
    let mut newcomer = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut successor, &mut newcomer], |h, g| {
        h.view().unwrap().members.len() == 3 && g.iter().all(|g| g.view() == h.view())
    });
    let (players, content) = successor.take_host_content().unwrap();
    assert_eq!(players.get(), 2);
    assert_eq!(content, [7]);
    assert!(successor.is_host());
}

#[test]
fn roles_switch_in_place_and_ownership_follows_a_driver() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let address = host.host_addr();
    let mut a = Lobby::join(address, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a], |h, g| g[0].view() == h.view());
    let mut b = Lobby::join(address, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |h, g| {
        h.view().unwrap().members.len() == 3 && g.iter().all(|g| g.view() == h.view())
    });
    let original = host.local_id();
    host.cache_content(vec![8]).unwrap();
    host.set_spectating(true, PlayerSelection::default())
        .unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |h, g| {
        g[0].is_host() && g.iter().all(|g| g.view() == h.view())
    });
    assert!(host.is_spectator());
    assert!(!host.is_host());
    assert_eq!(host.host_addr(), address);
    assert!(a.take_host_content().is_some());
    host.set_spectating(false, PlayerSelection::default())
        .unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |h, g| {
        h.view().unwrap().members.len() == 3 && g.iter().all(|g| g.view() == h.view())
    });
    assert_eq!(host.view().unwrap().members.last().unwrap().id, original);
    assert!(!host.is_host());
    a.set_spectating(true, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |h, g| {
        g[0].is_spectator() && g[1].is_host() && g.iter().all(|g| g.view() == h.view())
    });
    assert!(host.view().unwrap().members.iter().all(|m| !m.ready));
    let id = b.local_id();
    b.leave().unwrap();
    pump(&mut host, &mut [&mut a], |h, g| {
        h.is_host()
            && !h.view().unwrap().members.iter().any(|m| m.id == id)
            && g[0].view() == h.view()
    });
}

#[test]
fn leaving_the_original_p2p_host_migrates_drivers_spectators_and_rejoin_credentials() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let old_address = host.host_addr();
    let mut a = Lobby::join(old_address, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a], |h, g| g[0].view() == h.view());
    let mut b = Lobby::join(old_address, PlayerSelection::default()).unwrap();
    let mut watcher = Lobby::spectate(old_address, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a, &mut b, &mut watcher], |h, g| {
        h.view().unwrap().members.len() == 3
            && h.view().unwrap().spectators.len() == 1
            && g.iter().all(|g| g.view() == h.view())
    });
    let identity = b.local_id();
    host.cache_content(vec![7; 1_000_000]).unwrap();
    host.leave().unwrap();
    drop(host);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        for lobby in [&mut a, &mut b, &mut watcher] {
            lobby.poll().unwrap();
        }
        if a.is_host()
            && a.host_addr() != old_address
            && b.view() == a.view()
            && watcher.view() == a.view()
        {
            break;
        }
        assert!(Instant::now() < deadline, "handoff did not converge");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(a.view().unwrap().members.len(), 2);
    assert!(watcher.is_spectator());
    assert_eq!(a.take_host_content().unwrap().1, vec![7; 1_000_000]);
    assert_eq!(b.rejoin_ticket().unwrap().host, a.host_addr());
    assert_eq!(b.local_id(), identity);
    ready_all(&mut a, &mut [&mut b]);
    a.start(vec![1]).unwrap();
    let mut launches = Vec::new();
    while launches.len() < 3 {
        for lobby in [&mut a, &mut b, &mut watcher] {
            lobby.poll().unwrap();
            if let Some(launch) = lobby.take_launch().unwrap() {
                launches.push(launch);
            }
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    a.return_to_lobby().unwrap();
    pump(&mut a, &mut [&mut b, &mut watcher], |h, g| {
        h.returning() && g.iter().all(|g| g.returning())
    });
}

#[test]
fn a_room_with_only_spectators_can_gain_a_new_owner_without_reconnecting() {
    let key = "0123456789abcdef0123456789abcdef".to_owned();
    let mut host = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        Settings {
            capacity: PlayerCount::new(2).unwrap(),
            ..Settings::default()
        },
        900,
        key.clone(),
        false,
    )
    .unwrap();
    let address = host.host_addr();
    let mut owner = Lobby::join_as(address, PlayerSelection::default(), 900, key.clone()).unwrap();
    let mut watcher = Lobby::spectate_as(address, PlayerSelection::default(), 901, key).unwrap();
    pump(&mut host, &mut [&mut owner, &mut watcher], |h, g| {
        h.view().unwrap().spectators.len() == 1 && g.iter().all(|g| g.view() == h.view())
    });
    owner.cache_content(vec![6]).unwrap();
    owner
        .set_spectating(true, PlayerSelection::default())
        .unwrap();
    pump(&mut host, &mut [&mut owner, &mut watcher], |h, g| {
        h.view().unwrap().members.is_empty() && g.iter().all(|g| g.view() == h.view())
    });
    assert_eq!(host.view().unwrap().owner, 0);
    assert!(!host.view().unwrap().can_start());
    watcher
        .set_spectating(false, PlayerSelection::default())
        .unwrap();
    pump(&mut host, &mut [&mut owner, &mut watcher], |h, g| {
        g[1].is_host()
            && h.view().unwrap().members.len() == 1
            && g.iter().all(|g| g.view() == h.view())
    });
    assert!(!watcher.is_spectator());
    assert_eq!(watcher.take_host_content().unwrap().1, [6]);
    let ticket = watcher.rejoin_ticket().unwrap();
    assert!(!ticket.spectating);
    let mut another = Lobby::join_as(
        address,
        PlayerSelection::default(),
        902,
        host.view().unwrap().room_key.clone().unwrap(),
    )
    .unwrap();
    pump(
        &mut host,
        &mut [&mut owner, &mut watcher, &mut another],
        |h, g| h.view().unwrap().members.len() == 2 && g.iter().all(|g| g.view() == h.view()),
    );
    assert!(
        owner
            .set_spectating(false, PlayerSelection::default())
            .is_err()
    );
    assert!(owner.is_spectator());
}

#[test]
fn a_crashed_listener_is_replaced_by_a_majority_without_rejoining_the_room() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings {
            tick_hz: 21,
            ..Settings::default()
        },
        PlayerSelection::default(),
    )
    .unwrap();
    let old_address = host.host_addr();
    let mut a = Lobby::join(old_address, PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a], |h, g| g[0].view() == h.view());
    let mut b = Lobby::join(old_address, PlayerSelection::default()).unwrap();
    host.cache_content(vec![7; 1_000_000]).unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |_, g| {
        g.iter().all(|g|
        matches!(&g.role, Role::Guest(p) if p.recovery.committed.as_ref().is_some_and(|r| r.view.members.len() == 3 && r.payload.is_some())))
    });
    let id = b.local_id();
    drop(host); // No Leave, Promote or Redirect can be sent after a crash.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        a.poll().unwrap();
        b.poll().unwrap();
        if a.is_host() && !a.recovering() && a.host_addr() != old_address && b.view() == a.view() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "recovery did not converge: a={:?}, b={:?}",
            a.view(),
            b.view()
        );
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(a.view().unwrap().settings.tick_hz, 21);
    assert_eq!(a.view().unwrap().members.len(), 2);
    assert_eq!(b.local_id(), id);
    assert!(a.take_host_content().is_some());
    ready_all(&mut a, &mut [&mut b]);
    a.start(vec![1]).unwrap();
}

#[test]
fn a_running_race_keeps_its_roster_and_can_return_after_listener_crash() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings {
            tick_hz: 21,
            ..Settings::default()
        },
        PlayerSelection::default(),
    )
    .unwrap();
    let old_host = host.local_id();
    let mut a = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a], |h, g| g[0].view() == h.view());
    let mut b = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut a, &mut b], |h, g| {
        h.view().unwrap().members.len() == 3 && g.iter().all(|g| g.view() == h.view())
    });
    ready_all(&mut host, &mut [&mut a, &mut b]);
    host.start(vec![1, 2, 3]).unwrap();
    let mut launches = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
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
    let roster = host.view().unwrap().members.clone();
    let generation = host.view().unwrap().generation;
    pump(&mut host, &mut [&mut a, &mut b], |_, g| {
        g.iter().all(|g|
        matches!(&g.role, Role::Guest(p) if p.recovery.committed.as_ref().is_some_and(|r| r.frozen)))
    });
    drop(host);
    loop {
        a.poll().unwrap();
        b.poll().unwrap();
        if a.is_host() && !a.recovering() && b.view() == a.view() {
            break;
        }
        assert!(Instant::now() < deadline, "active recovery stalled");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(a.view().unwrap().settings.tick_hz, 21);
    assert_eq!(a.view().unwrap().members, roster);
    assert_eq!(a.view().unwrap().generation, generation);
    assert_eq!(a.view().unwrap().departed, [old_host]);
    assert!(a.take_launch().unwrap().is_none());
    assert!(b.take_launch().unwrap().is_none());
    a.return_to_lobby().unwrap();
    pump(&mut a, &mut [&mut b], |h, g| {
        h.returning() && g[0].returning()
    });
    drop(launches);
    a.resume().unwrap();
    b.resume().unwrap();
    pump(&mut a, &mut [&mut b], |h, g| g[0].view() == h.view());
    assert_eq!(a.view().unwrap().members.len(), 2);
    assert_eq!(a.view().unwrap().departed, [] as [u64; 0]);
    assert_eq!(a.view().unwrap().settings.tick_hz, 21);
}

#[test]
fn a_lone_survivor_cannot_elect_itself_without_a_majority() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut guest = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(
        &mut host,
        &mut [&mut guest],
        |_, g| matches!(&g[0].role, Role::Guest(p) if p.recovery.committed.as_ref().is_some_and(|r| r.voters() == 2)),
    );
    drop(host);
    for _ in 0..30 {
        guest.poll().unwrap();
        thread::sleep(Duration::from_millis(1));
    }
    assert!(guest.recovering());
    assert!(!guest.is_host());
}

#[test]
fn a_recovered_room_can_elect_again_after_its_next_listener_crashes() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut peers = Vec::new();
    for count in 1..=4 {
        peers.push(Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap());
        let mut guests: Vec<_> = peers.iter_mut().collect();
        pump(&mut host, &mut guests, |h, g| {
            h.view().unwrap().members.len() == count + 1
                && g.iter().all(|p| {
                    matches!(&p.role, Role::Guest(g)
                    if g.recovery.committed.as_ref().is_some_and(|r| r.voters() == count + 1))
                })
        });
    }
    drop(host);
    for expected in [4, 3] {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            for peer in &mut peers {
                peer.poll().unwrap();
            }
            if peers.iter().any(Lobby::is_host)
                && peers.iter().all(|p| {
                    !p.recovering()
                        && p.view() == peers[0].view()
                        && match &p.role {
                            Role::Host(h) => h
                                .primary
                                .committed
                                .as_ref()
                                .is_some_and(|r| r.voters() == expected),
                            Role::Guest(g) => g
                                .recovery
                                .committed
                                .as_ref()
                                .is_some_and(|r| r.voters() == expected),
                        }
                })
            {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "successive recovery stalled: {:?}",
                peers
                    .iter()
                    .map(|p| (p.is_host(), p.recovering(), p.view(), p.host_addr()))
                    .collect::<Vec<_>>()
            );
            thread::sleep(Duration::from_millis(1));
        }
        let leader = peers
            .iter()
            .position(|p| matches!(&p.role, Role::Host(_)))
            .unwrap();
        peers.swap(0, leader);
        assert_eq!(peers[0].view().unwrap().members.len(), expected);
        if expected == 4 {
            drop(peers.remove(0));
        }
    }
}

#[test]
fn prepared_dedicated_rooms_hold_credentials_until_activation() {
    let key = "0123456789abcdef0123456789abcdef".to_owned();
    let mut source = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        Settings::default(),
        42,
        key.clone(),
        false,
    )
    .unwrap();
    let mut driver = Lobby::join_as(
        source.host_addr(),
        PlayerSelection::default(),
        42,
        key.clone(),
    )
    .unwrap();
    pump(&mut source, &mut [&mut driver], |h, g| {
        h.view() == g[0].view()
    });
    let state = source.freeze_for_transfer().unwrap();
    let mut destination = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        Settings::default(),
        0,
        key,
        false,
    )
    .unwrap();
    destination.install_transfer(state).unwrap();
    let Role::Host(host) = &mut destination.role else {
        panic!("dedicated host required");
    };
    for reservation in &mut host.reservations {
        reservation.expires = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    }
    destination.poll().unwrap();
    assert!(
        destination.has_rejoin_slots(),
        "a staged preparation must not expire before commit"
    );
    destination.cancel_transfer();
    let Role::Host(host) = &mut destination.role else {
        panic!("dedicated host required");
    };
    assert!(host.reservations.iter().all(|r| r.expires > Instant::now()));
    source.redirect_to(super::transfer::Destination {
        room_id: 1,
        generation: 1,
        room: destination.host_addr().socket().unwrap(),
        server: destination.host_addr().socket().unwrap(),
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        source.poll().unwrap();
        destination.poll().unwrap();
        driver.poll().unwrap();
        if driver.host_addr() == destination.host_addr() && driver.view() == destination.view() {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(driver.local_id(), 42);
}

#[test]
fn relocation_follows_an_intermediate_host_without_losing_rejoin_identity() {
    use super::transfer::Destination;
    let key = "abcdef0123456789abcdef0123456789".to_owned();
    let make_host = || {
        Lobby::dedicated(
            "127.0.0.1:0".parse().unwrap(),
            Settings::default(),
            42,
            key.clone(),
            false,
        )
        .unwrap()
    };
    let mut a = make_host();
    let mut driver =
        Lobby::join_as(a.host_addr(), PlayerSelection::default(), 42, key.clone()).unwrap();
    pump(&mut a, &mut [&mut driver], |h, g| h.view() == g[0].view());
    let mut b = make_host();
    b.install_transfer(a.freeze_for_transfer().unwrap())
        .unwrap();
    b.cancel_transfer();
    let mut c = make_host();
    c.install_transfer(b.freeze_for_transfer().unwrap())
        .unwrap();
    c.cancel_transfer();
    let previous = Destination {
        room_id: 321,
        generation: 2,
        room: b.host_addr().socket().unwrap(),
        server: b.host_addr().socket().unwrap(),
    };
    let current = Destination {
        room_id: 321,
        generation: 3,
        room: c.host_addr().socket().unwrap(),
        server: c.host_addr().socket().unwrap(),
    };
    a.redirect_to(previous);
    // A remains unaware of C. The client has to follow B's forwarding response.
    let deadline = Instant::now() + Duration::from_secs(5);
    // B is temporarily frozen for its onward move. Its Notice must keep the
    // dial alive until the forwarding destination is known.
    loop {
        a.poll().unwrap();
        b.poll().unwrap();
        driver.poll().unwrap();
        if let Role::Host(host) = &b.role
            && host
                .guests
                .iter()
                .any(|g| g.handoff_rejoining == Some(true))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "intermediate host did not receive Hello"
        );
        thread::sleep(Duration::from_millis(1));
    }
    assert!(driver.transferring());
    b.redirect_to(current);
    loop {
        a.poll().unwrap();
        b.poll().unwrap();
        c.poll().unwrap();
        driver.poll().unwrap();
        if driver.host_addr() == c.host_addr() && driver.view() == c.view() {
            break;
        }
        assert!(Instant::now() < deadline, "chained relocation stalled");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(driver.local_id(), 42);
    let Role::Guest(g) = &mut driver.role else {
        panic!("guest required")
    };
    g.relocate(previous, true).unwrap();
    g.relocate(
        Destination {
            room: a.host_addr().socket().unwrap(),
            ..current
        },
        true,
    )
    .unwrap();
    g.relocate(
        Destination {
            room_id: 999,
            generation: 4,
            ..current
        },
        true,
    )
    .unwrap();
    assert!(
        g.relocation.is_none(),
        "stale or unrelated redirect was accepted"
    );
}

#[test]
fn dedicated_rooms_keep_the_server_rate_through_edits_and_transfers() {
    let settings = Settings {
        tick_hz: 21,
        ai_planning_interval_ticks: Some(3),
        ..Settings::default()
    };
    let mut host = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        settings.clone(),
        42,
        "rate-test".into(),
        false,
    )
    .unwrap();
    let mut owner = Lobby::join_as(
        host.host_addr(),
        PlayerSelection::default(),
        42,
        "rate-test".into(),
    )
    .unwrap();
    pump(&mut host, &mut [&mut owner], |h, g| g[0].view() == h.view());
    let mut planning = settings.clone();
    planning.ai_planning_interval_ticks = Some(6);
    assert!(owner.settings(planning).is_err());
    let mut changed = settings.clone();
    changed.tick_hz = 120;
    assert!(owner.settings(changed.clone()).is_err());
    // The protocol owner enforces the same policy even if a client bypasses
    // its local validation and sends a forged settings message.
    let Role::Host(authority) = &mut host.role else {
        unreachable!()
    };
    assert!(authority.settings(changed).is_err());
    let mut track = settings.clone();
    track.stage = 2;
    owner.settings(track).unwrap();
    pump(&mut host, &mut [&mut owner], |h, g| {
        g[0].view() == h.view() && h.view().unwrap().settings.stage == 2
    });
    assert_eq!(owner.view().unwrap().settings.tick_hz, 21);
    let state = host.freeze_for_transfer().unwrap();
    let mut mismatched = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        Settings::default(),
        0,
        "rate-test".into(),
        false,
    )
    .unwrap();
    assert!(mismatched.install_transfer(state.clone()).is_err());
    let mut destination = Lobby::dedicated(
        "127.0.0.1:0".parse().unwrap(),
        settings,
        0,
        "rate-test".into(),
        false,
    )
    .unwrap();
    destination.install_transfer(state).unwrap();
    assert_eq!(destination.view().unwrap().settings.tick_hz, 21);
}

#[test]
fn contact_history_is_owned_by_the_server_or_casual_room_host() {
    for kind in [Kind::Casual, Kind::Authoritative] {
        let lobby = Lobby::host(
            "127.0.0.1:0".parse().unwrap(),
            kind,
            Settings::default(),
            PlayerSelection::default(),
        )
        .unwrap();
        let view = lobby.view().unwrap();
        assert!(view.settings.contact_history);
        let proposal = Settings {
            contact_history: false,
            ..view.settings.clone()
        };
        assert_eq!(proposal.validate_change(view).is_ok(), kind == Kind::Casual);
    }
}

#[test]
fn casual_visibility_is_owner_only_and_does_not_invalidate_readiness() {
    let mut host = Lobby::host(
        "127.0.0.1:0".parse().unwrap(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let mut guest = Lobby::join(host.host_addr(), PlayerSelection::default()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        h.view().unwrap().members.len() == 2 && g[0].view() == h.view()
    });
    ready_all(&mut host, &mut [&mut guest]);
    let generation = host.view().unwrap().generation;
    assert!(guest.set_listed(false).is_err());
    let listener = host.listener_addr();
    assert_eq!(listener, Some(host.host_addr()));
    assert!(guest.listener_addr().is_none());
    host.set_listed(false).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        !h.view().unwrap().listed && g[0].view() == h.view()
    });
    assert_eq!(host.view().unwrap().generation, generation);
    assert!(host.view().unwrap().can_start());
    let id = guest.local_id();
    host.transfer_host(id, Vec::new()).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        h.view().unwrap().owner == id && g[0].view() == h.view()
    });
    assert_eq!(host.listener_addr(), listener);
    assert!(guest.listener_addr().is_none());
    assert!(host.set_listed(true).is_err());
    guest.set_listed(true).unwrap();
    pump(&mut host, &mut [&mut guest], |h, g| {
        h.view().unwrap().listed && g[0].view() == h.view()
    });
}
