use nfm_net::{client::Client, server::Server};
use nfm_sim::input::Input;
use std::time::{Duration, Instant};
pub fn pump(server: &mut Server, clients: &mut [Client]) {
    pump_at(server, clients, Instant::now());
}
pub fn pump_at(server: &mut Server, clients: &mut [Client], now: Instant) {
    server.poll(now).unwrap();
    for client in clients {
        client.poll_at(now).unwrap();
    }
}
/// Hold the simulated clock until real UDP receipt acknowledgments arrive.
/// The test chooses arrival time; executor scheduling must not advance it.
#[allow(
    dead_code,
    reason = "only input-deadline tests require an acknowledgment barrier"
)]
pub fn settle_inputs(server: &mut Server, clients: &mut [Client], now: Instant) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        pump_at(server, clients, now);
        if clients.iter().all(|client| client.pending_inputs() == 0) {
            return;
        }
        assert!(Instant::now() < deadline, "input receipts did not arrive");
        std::thread::yield_now();
    }
}

#[allow(
    dead_code,
    reason = "content-specific targets provide their own definitions"
)]
pub fn synchronize(server: &mut Server, clients: &mut [Client]) {
    let definition = nfm_sim::definition::RaceDefinition::practice(server.config().players);
    synchronize_content(server, clients, &definition);
}
#[allow(dead_code, reason = "some integration targets only exercise startup")]
pub fn drive(
    clients: &mut [Client],
    target: u32,
    controls: impl Fn(u32, usize) -> Input,
    mut pump: impl FnMut(&mut [Client], Instant),
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !clients.iter().all(|client| {
        client
            .session()
            .unwrap()
            .confirmed_snapshot(target)
            .is_some()
    }) {
        // Transport and simulation clocks share real elapsed time here. A tight
        // loop must not finalize virtual ticks before Tokio can deliver packets.
        let now = Instant::now();
        for client in &mut *clients {
            let session = client.session().unwrap();
            if session.confirmed_snapshot(target).is_none() {
                let frame = session.frame();
                client
                    .advance_at(controls(frame, usize::from(client.player().unwrap())), now)
                    .unwrap();
            }
        }
        pump(clients, now);
        std::thread::sleep(Duration::from_millis(1));
        assert!(
            Instant::now() < deadline,
            "GGRS run failed to confirm boundary {target}"
        );
    }
}

/// The test application supplies fixture assets only after the real settings transfer.
/// Transport remains opaque to content; content-parser coverage uses actual TOML manifests.
pub fn fixture_content(
    server: &mut Server,
    clients: &mut [Client],
    definition: &nfm_sim::definition::RaceDefinition,
) {
    if server.selections().is_some() {
        server
            .publish_content(definition.clone(), b"fixture content".to_vec())
            .unwrap();
    }
    for client in clients {
        if let Some(bytes) = client.manifest() {
            assert_eq!(bytes, b"fixture content");
            client
                .provide_definition(std::sync::Arc::new(definition.clone()))
                .unwrap();
        }
    }
}
pub fn synchronize_content(
    server: &mut Server,
    clients: &mut [Client],
    definition: &nfm_sim::definition::RaceDefinition,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !clients.iter().all(|client| {
        client.started()
            && client
                .session()
                .is_some_and(nfm_net::session::Session::running)
    }) {
        pump(server, clients);
        fixture_content(server, clients, definition);
        assert!(Instant::now() < deadline, "GGRS synchronization timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Reach the application loading boundary without acknowledging either client's assets.
#[allow(
    dead_code,
    reason = "only mismatch tests stop at the content-loading boundary"
)]
pub fn settings(
    server: &mut Server,
    clients: &mut [Client],
    definition: &nfm_sim::definition::RaceDefinition,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while clients.iter().any(|client| client.manifest().is_none()) {
        pump(server, clients);
        if server.selections().is_some() {
            server
                .publish_content(definition.clone(), b"fixture content".to_vec())
                .unwrap();
        }
        assert!(Instant::now() < deadline, "settings transfer timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}
