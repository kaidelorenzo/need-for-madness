use nfm_net::{client::Client, server::Server};
use nfm_sim::input::Input;
use std::time::{Duration, Instant};
pub fn pump(server: &mut Server, clients: &mut [Client]) {
    server.poll(Instant::now()).unwrap();
    for client in clients {
        client.poll().unwrap();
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
pub fn drive(
    clients: &mut [Client],
    target: u32,
    controls: impl Fn(u32, usize) -> Input,
    mut pump: impl FnMut(&mut [Client]),
) {
    let deadline = Instant::now() + Duration::from_secs(15);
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
                    .advance(controls(frame, usize::from(client.player().unwrap())))
                    .unwrap();
            }
        }
        pump(clients);
        assert!(
            Instant::now() < deadline,
            "GGRS run failed to confirm boundary {target}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
