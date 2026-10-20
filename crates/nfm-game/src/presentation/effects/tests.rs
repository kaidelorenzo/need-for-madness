use super::*;
use crate::race::{Mode, StartSequence};
use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
use std::{sync::Arc, time::Duration};
fn scene() -> App {
    let definition = Arc::new(RaceDefinition::practice(PlayerCount::new(1).unwrap()));
    let simulation = Simulation::from_definition(&definition);
    let snapshot = simulation.snapshot();
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<EffectObserver>()
        .insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            error: None,
            definition,
            start: StartSequence::Running,
        })
        .add_systems(
            Startup,
            |mut commands: Commands,
             mut meshes: ResMut<Assets<Mesh>>,
             mut materials: ResMut<Assets<StandardMaterial>>,
             race: Res<Race>| {
                prepare(&mut commands, &mut meshes, &mut materials, &race.definition);
            },
        )
        .add_systems(Update, emit);
    app
}
fn count(app: &mut App, kind: Kind) -> usize {
    app.world_mut()
        .query::<&RaceParticle>()
        .iter(app.world())
        .filter(|particle| particle.kind == kind)
        .count()
}
#[test]
fn impact_landing_skid_repair_and_destruction_have_baseline_effects() {
    let mut app = scene();
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.previous.cars[0].physics.scy = [80.0; 4];
        race.current.frame = 1;
        let car = &mut race.current.cars[0];
        car.physics.hitmag = 100;
        car.physics.wtouch = true;
        car.physics.skid = 1;
        car.physics.speed = 120.0;
        car.physics.scz = [120.0; 4];
    }
    app.update();
    assert!(count(&mut app, Kind::Spark) > 0);
    assert!(count(&mut app, Kind::Fragment(0)) > 0);
    assert_eq!(count(&mut app, Kind::Dust), 4);
    assert_eq!(count(&mut app, Kind::TireSmoke), 4);
    let fragments = count(&mut app, Kind::Fragment(0));
    app.update();
    assert_eq!(
        count(&mut app, Kind::Fragment(0)),
        fragments,
        "same frame must not repeat impact debris"
    );
    let sparks = count(&mut app, Kind::Spark);
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.previous = race.current.clone();
        race.current.frame += 1;
        // A capsized car's driving scalar can be zero while its body still slides.
        race.current.cars[0].physics.capsized = true;
        race.current.cars[0].physics.speed = 0.0;
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(100));
    app.update();
    assert!(count(&mut app, Kind::Spark) > sparks);
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.previous = race.current.clone();
        race.current.frame += 1;
        race.current.cars[0].progress.repair.repairs += 1;
    }
    app.update();
    assert_eq!(count(&mut app, Kind::RepairFlash), 1);
    assert_eq!(count(&mut app, Kind::Repair), 24);
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.previous = race.current.clone();
        race.current.frame += 1;
        race.current.cars[0].physics.dest = true;
    }
    app.update();
    assert_eq!(count(&mut app, Kind::Flash), 1);
    let before = count(&mut app, Kind::Smoke);
    // Rendering continues over a terminal race snapshot, including an end screen.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(100));
    app.update();
    assert!(count(&mut app, Kind::Smoke) > before);
    assert_eq!(count(&mut app, Kind::Flash), 1, "wreck flash is a one-shot");
    app.add_systems(Update, animate.after(emit));
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_secs(5));
    app.update();
    assert_eq!(
        app.world_mut()
            .query::<&RaceParticle>()
            .iter(app.world())
            .count(),
        0
    );
}
#[test]
fn particles_are_bounded_and_restart_discards_old_effects() {
    let mut app = scene();
    for _ in 0..400 {
        {
            let mut race = app.world_mut().resource_mut::<Race>();
            race.current.frame += 1;
            race.current.cars[0].physics.hitmag = 1000;
        }
        app.update();
    }
    assert_eq!(
        app.world_mut()
            .query::<&RaceParticle>()
            .iter(app.world())
            .count(),
        particles::LIMIT
    );
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.current.frame = 0;
        race.current.race.restart.round += 1;
        race.current.cars[0].physics.hitmag = 0;
    }
    app.update();
    assert_eq!(
        app.world_mut()
            .query::<&RaceParticle>()
            .iter(app.world())
            .count(),
        0
    );
}
