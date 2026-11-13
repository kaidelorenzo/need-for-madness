use super::*;
use nfm_sim::{definition::RaceDefinition, roster::PlayerCount};
use std::time::Duration;

fn receive_through(worker: &mut Worker, frame: u32) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while worker.snapshot().frame < frame {
        if let Some(update) = worker.receive() {
            update.unwrap();
        }
        assert!(Instant::now() < deadline, "worker did not reach {frame}");
        std::thread::yield_now();
    }
}

#[test]
fn background_ai_preserves_every_tick_restart_and_synchronous_state() {
    let definition = RaceDefinition::practice(PlayerCount::new(4).unwrap())
        .with_bots(3)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let mut expected = Simulation::from_definition(&definition);
    let mut worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    let mut reference = Vec::new();
    for tick in 0..48 {
        let mut input = Input::from_bits(if tick < 12 {
            Input::UP | Input::LEFT
        } else {
            Input::UP
        })
        .unwrap();
        if tick == 24 {
            input = input.with_restart(0);
        }
        expected.step([input]);
        reference.push(expected.snapshot());
        worker.step(input).unwrap();
    }
    receive_through(&mut worker, 48);
    assert_ne!(worker.view.computed_on, std::thread::current().id());
    for snapshot in reference {
        assert_eq!(
            worker.history.get(&snapshot.frame).map(AsRef::as_ref),
            Some(&snapshot)
        );
    }
    assert_eq!(worker.snapshot(), expected.snapshot());
    assert_eq!(worker.snapshot().race.restart.round, 1);
}

#[test]
fn polling_without_tick_commands_does_not_advance_offline_time() {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let mut worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    worker.step(Input::NEUTRAL).unwrap();
    receive_through(&mut worker, 1);
    let initial = worker.snapshot();
    let published = worker.view.published;
    worker.submit(Command::Poll).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(update) = worker.receive() {
            update.unwrap();
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(worker.snapshot(), initial);
    assert_eq!(
        worker.view.published, published,
        "polls must not reset interpolation"
    );
}

#[test]
fn removing_a_race_cancels_its_worker_without_waiting_on_the_frame_thread() {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    let commands = worker.commands.clone();
    drop(worker);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !commands.is_closed() {
        assert!(Instant::now() < deadline, "old race worker remained alive");
        std::thread::yield_now();
    }
}

#[test]
fn repeated_departure_notices_do_not_fill_the_tick_queue() {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let mut worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    for _ in 0..1000 {
        worker.disconnect_player(1).unwrap();
    }
    assert_eq!(worker.disconnected.len(), 1);
    assert!(worker.commands.len() <= 1);
}

#[test]
fn a_failed_job_reports_its_cause_instead_of_only_a_closed_queue() {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let mut worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    worker.submit(Command::Panic).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(update) = worker.receive() {
            let error = update.unwrap_err();
            assert!(error.contains("worker failure fixture"), "{error}");
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
}

#[test]
fn restart_views_never_interpolate_back_into_the_previous_round() {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let mut worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    worker.step(Input::from_bits(Input::UP).unwrap()).unwrap();
    receive_through(&mut worker, 1);
    worker.step(Input::NEUTRAL.with_restart(0)).unwrap();
    receive_through(&mut worker, 2);
    assert_eq!(worker.view.snapshot.race.restart.round, 1);
    assert_eq!(worker.view.previous, worker.view.snapshot);
    worker.submit(Command::Poll).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(update) = worker.receive() {
            update.unwrap();
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(worker.view.previous, worker.view.snapshot);
}

/// Run alone: this deliberately occupies the process-global asset executor.
#[test]
#[ignore = "executor isolation probe; run this exact test in its own process"]
fn simulation_advances_while_the_single_asset_worker_is_busy() {
    use bevy::tasks::{AsyncComputeTaskPool, TaskPoolBuilder};
    struct Release(Option<std::sync::mpsc::Sender<()>>);
    impl Drop for Release {
        fn drop(&mut self) {
            if let Some(tx) = self.0.take() {
                let _ = tx.send(());
            }
        }
    }
    let pool = AsyncComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
    assert_eq!(
        pool.thread_num(),
        1,
        "run the exact probe in a fresh process"
    );
    let (release, blocked) = std::sync::mpsc::channel();
    let (started, waiting) = std::sync::mpsc::channel();
    let release = Release(Some(release));
    let asset = pool.spawn(async move {
        started.send(()).unwrap();
        // A CPU-bound asset decoder cannot yield to other async tasks either.
        let _ = blocked.recv();
    });
    waiting.recv_timeout(Duration::from_secs(2)).unwrap();
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let mut worker = Worker::offline(Box::new(Simulation::from_definition(&definition)));
    worker.step(Input::NEUTRAL).unwrap();
    let deadline = Instant::now() + Duration::from_millis(500);
    while worker.snapshot().frame < 1 && Instant::now() < deadline {
        if let Some(result) = worker.receive() {
            result.unwrap();
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let frame = worker.snapshot().frame;
    drop(release);
    bevy::tasks::futures_lite::future::block_on(asset);
    assert_eq!(frame, 1, "a busy asset executor held back the simulation");
}
