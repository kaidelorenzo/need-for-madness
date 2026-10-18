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
pub fn synchronize(server: &mut Server, clients: &mut [Client]) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !clients.iter().all(Client::started) {
        pump(server, clients);
        assert!(Instant::now() < deadline, "GGRS synchronization timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[allow(dead_code, reason = "some integration targets only exercise startup")]
pub fn drive(
    clients: &mut [Client],
    target: u32,
    controls: impl Fn(u32, usize) -> Input,
    mut pump: impl FnMut(&mut [Client], Instant),
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut now = Instant::now();
    let hz = clients[0].session().unwrap().tick_hz();
    let step = Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(hz)));
    while !clients.iter().all(|client| {
        client
            .session()
            .unwrap()
            .confirmed_snapshot(target)
            .is_some()
    }) {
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
        now += step;
        assert!(
            Instant::now() < deadline,
            "GGRS run failed to confirm boundary {target}"
        );
    }
}
