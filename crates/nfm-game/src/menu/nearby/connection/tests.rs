use super::*;
use futures::channel::oneshot;

struct Release(Option<oneshot::Sender<()>>);
impl Drop for Release {
    fn drop(&mut self) {
        if let Some(done) = self.0.take() {
            let _ = done.send(());
        }
    }
}
fn lease() -> (Release, oneshot::Receiver<()>) {
    let (done, released) = oneshot::channel();
    (Release(Some(done)), released)
}
fn address() -> SocketAddr {
    "127.0.0.1:7000".parse().unwrap()
}
fn released(signal: oneshot::Receiver<()>) {
    nfm_runtime::block_on(async {
        let deadline = nfm_runtime::sleep(Duration::from_secs(2));
        futures::pin_mut!(signal, deadline);
        assert!(matches!(
            futures::future::select(signal, deadline).await,
            futures::future::Either::Left((Ok(()), _))
        ));
    })
    .unwrap();
}
fn completed(connection: &mut Connection) -> io::Result<Joined> {
    nfm_runtime::block_on(async {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(result) = connection.poll() {
                return result;
            }
            assert!(std::time::Instant::now() < deadline);
            nfm_runtime::sleep(Duration::from_millis(1)).await;
        }
    })
    .unwrap()
}

#[test]
fn canceling_an_opening_link_releases_its_in_flight_native_owner() {
    let mut connection = Connection::default();
    let (guard, dropped) = lease();
    let (started, ready) = oneshot::channel();
    connection
        .begin(
            false,
            Stage::ConnectingGame,
            Duration::from_secs(10),
            move |_| async move {
                let _guard = guard;
                started.send(()).unwrap();
                futures::future::pending::<io::Result<Established>>().await
            },
        )
        .unwrap();
    nfm_runtime::block_on(ready).unwrap().unwrap();
    connection.cancel();
    assert!(connection.poll().is_none());
    released(dropped);
}

#[test]
fn canceling_a_completed_attempt_releases_its_unclaimed_lease() {
    let mut connection = Connection::default();
    let (guard, dropped) = lease();
    let (started, ready) = oneshot::channel();
    connection
        .begin(
            false,
            Stage::ConnectingGame,
            Duration::from_secs(10),
            move |_| async move {
                let result = Established::new(guard, vec![address()], address());
                started.send(()).unwrap();
                result
            },
        )
        .unwrap();
    nfm_runtime::block_on(ready).unwrap().unwrap();
    connection.cancel();
    released(dropped);
}

#[test]
fn lobby_handoff_retains_the_physical_link_until_session_exit() {
    let mut connection = Connection::default();
    let (guard, mut dropped) = lease();
    connection
        .begin(
            true,
            Stage::ConnectingGame,
            Duration::from_secs(10),
            move |_| async move { Established::new(guard, vec![address()], address()) },
        )
        .unwrap();
    let joined = completed(&mut connection).unwrap();
    assert!(joined.spectating);
    assert_eq!(joined.addresses, [address()]);
    assert!(dropped.try_recv().unwrap().is_none());
    assert!(
        connection.poll().is_none(),
        "hand the endpoint to the lobby once"
    );
    connection.cancel();
    released(dropped);
}

#[test]
fn retries_isolate_progress_and_timeouts_release_pending_work() {
    let mut connection = Connection::default();
    let mut old_progress = None;
    connection
        .begin(
            false,
            Stage::ConnectingGame,
            Duration::from_secs(10),
            |progress| {
                old_progress = Some(progress);
                futures::future::pending()
            },
        )
        .unwrap();
    let (guard, dropped) = lease();
    connection
        .begin(
            false,
            Stage::ConnectingGame,
            Duration::ZERO,
            move |_| async move {
                let _guard = guard;
                futures::future::pending().await
            },
        )
        .unwrap();
    assert!(
        old_progress
            .unwrap()
            .force_send(Stage::ConnectingGame)
            .is_err()
    );
    assert!(matches!(completed(&mut connection), Err(e) if e.kind() == io::ErrorKind::TimedOut));
    assert_eq!(connection.stage(), None);
    released(dropped);
}

#[test]
fn leaving_setup_cancels_before_delivering_a_native_result_to_the_lobby() {
    use super::super::{Nearby, NetworkMenu, Page, poll_ip};
    use bevy::{ecs::system::RunSystemOnce, prelude::*};
    let mut nearby = Nearby::default();
    let (guard, dropped) = lease();
    let (started, ready) = oneshot::channel();
    nearby
        .connection
        .begin(
            false,
            Stage::ConnectingGame,
            Duration::from_secs(10),
            move |_| async move {
                let result = Established::new(guard, vec![address()], address());
                started.send(()).unwrap();
                result
            },
        )
        .unwrap();
    nfm_runtime::block_on(ready).unwrap().unwrap();
    let mut world = World::new();
    world.insert_resource(nearby);
    world.insert_resource(NetworkMenu::default());
    world.insert_resource(Page::NearbyDetails);
    world.run_system_once(poll_ip).unwrap();
    let network = world.resource::<NetworkMenu>();
    assert!(!network.connecting());
    assert_eq!(network.address, "");
    released(dropped);
}

#[test]
fn rejection_by_the_existing_lobby_validator_releases_the_native_link() {
    use super::super::{Nearby, NetworkMenu, Page, poll_ip};
    use bevy::{ecs::system::RunSystemOnce, prelude::*};
    let mut nearby = Nearby::default();
    let (guard, dropped) = lease();
    nearby
        .connection
        .begin(
            false,
            Stage::ConnectingGame,
            Duration::from_secs(10),
            move |_| async move {
                Established::new(guard, vec!["0.0.0.0:7000".parse().unwrap()], address())
            },
        )
        .unwrap();
    let mut world = World::new();
    world.insert_resource(nearby);
    world.insert_resource(NetworkMenu::default());
    world.insert_resource(Page::NearbyConnecting);
    nfm_runtime::block_on(async {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            world.run_system_once(poll_ip).unwrap();
            if world.resource::<NetworkMenu>().error.is_some() {
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            nfm_runtime::sleep(Duration::from_millis(1)).await;
        }
    })
    .unwrap();
    assert!(!world.resource::<NetworkMenu>().connecting());
    assert_eq!(world.resource::<Nearby>().connection.stage(), None);
    released(dropped);
}
