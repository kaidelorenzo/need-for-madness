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
            mode: Mode::offline(simulation),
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
fn wall_scraping_emits_without_damage_and_particle_geometry_stays_small() {
    let mut app = scene();
    let track = nfm_sim::race::Track {
        grid: vec![nfm_sim::stage::GridPosition {
            x: -125,
            z: 0,
            yaw: -5,
        }],
        trackers: vec![nfm_sim::legacy_physics::Tracker {
            source_object: None,
            x: 600,
            y: -5000,
            z: 0,
            radx: 600,
            rady: 7100,
            radz: 10_000,
            xy: 90,
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        ..default()
    };
    let definition = Arc::new(
        RaceDefinition::new(track, vec![nfm_sim::car::CarDefinition::tornado()], 0)
            .unwrap()
            .with_tick_hz(120)
            .unwrap(),
    );
    let mut simulation = Simulation::from_definition(&definition);
    let mut before = simulation.snapshot();
    let mut current = before.clone();
    for _ in 0..240 {
        before = simulation.snapshot();
        simulation.step([nfm_sim::input::Input::from_bits(nfm_sim::input::Input::UP).unwrap()]);
        current = simulation.snapshot();
        if current.cars[0].touching_wall() {
            break;
        }
    }
    assert!(current.cars[0].touching_wall());
    assert_eq!(
        current.cars[0].physics.hitmag,
        before.cars[0].physics.hitmag
    );
    app.insert_resource(Race {
        mode: Mode::offline(simulation),
        previous: before,
        current,
        definition,
        error: None,
        start: StartSequence::Running,
    });
    app.update();
    assert_eq!(count(&mut app, Kind::WallSpark), 3);
    let contact = app.world().resource::<Race>().current.cars[0]
        .wall_contact()
        .unwrap();
    let expected = contact_position(contact.point);
    assert!(
        expected.x.abs() < 0.001,
        "contact should be on the wall plane"
    );
    let world = app.world_mut();
    assert!(
        world
            .query::<(&RaceParticle, &Transform)>()
            .iter(world)
            .filter(|(particle, _)| particle.kind == Kind::WallSpark)
            .all(|(_, transform)| transform.translation.distance(expected) < 0.04)
    );
    let mesh = app
        .world_mut()
        .query::<(&RaceParticle, &Mesh3d)>()
        .iter(app.world())
        .find(|(p, _)| p.kind == Kind::WallSpark)
        .unwrap()
        .1
        .0
        .clone();
    assert!(
        app.world()
            .resource::<Assets<Mesh>>()
            .get(&mesh)
            .unwrap()
            .count_vertices()
            <= 100,
        "tiny particles must not use a dense UV sphere"
    );
}
#[test]
fn driving_dust_follows_the_current_surface_after_a_dirt_skid() {
    let mut app = scene();
    let track = nfm_sim::race::Track {
        trackers: vec![nfm_sim::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: 250,
            z: 0,
            radx: 500,
            rady: 100,
            radz: 500,
            xy: 0,
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        ..default()
    };
    let definition =
        RaceDefinition::new(track, vec![nfm_sim::car::CarDefinition::tornado()], 0).unwrap();
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.definition = Arc::new(definition);
        race.current.cars[0].body.x = 600.0;
        let car = &mut race.current.cars[0];
        car.physics.wtouch = true;
        car.physics.scz = [120.0; 4];
        car.physics.skid_surface = 2;
        race.current.frame = 1;
        race.previous = race.current.clone();
        race.previous.frame = 0;
        race.previous.cars[0].body.z -= 120.0;
    }
    app.update();
    assert_eq!(count(&mut app, Kind::Dust), 1);

    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.current.frame += 1;
        race.current.cars[0].body.x = 0.0;
        race.previous = race.current.clone();
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(200));
    app.update();
    assert_eq!(
        count(&mut app, Kind::Dust),
        1,
        "last skid surface must not spawn dust on pavement"
    );
    assert_eq!(count(&mut app, Kind::TireSmoke), 0);

    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.current.frame += 2;
        race.current.cars[0].physics.skid_surface = 0;
        race.current.cars[0].physics.skid_events += 1;
        // Simulate rendering after the skid tick has already passed.
        race.previous = race.current.clone();
        race.previous.frame -= 1;
        race.previous.cars[0].body.z -= 120.0;
    }
    app.update();
    app.update();
    assert_eq!(count(&mut app, Kind::TireSmoke), 1);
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
        car.body.z += 120.0;
    }
    app.update();
    assert!(count(&mut app, Kind::Spark) > 0);
    assert!(count(&mut app, Kind::Fragment(0)) > 0);
    assert_eq!(count(&mut app, Kind::Dust), 3);
    assert_eq!(count(&mut app, Kind::TireSmoke), 0);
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
        race.current.cars[0].body.z += 120.0;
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
fn wreck_burst_survives_skipped_physics_frames() {
    let mut app = scene();
    app.update();
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        // The car was destroyed between render updates. Both physics snapshots
        // already show a wreck when the presentation gets to observe it.
        race.current.cars[0].physics.dest = true;
        race.current.frame = 3;
        race.previous = race.current.clone();
        race.previous.frame -= 1;
    }
    app.update();
    assert_eq!(count(&mut app, Kind::Flash), 1);
    assert_eq!(count(&mut app, Kind::Fragment(0)), 12);

    app.update();
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.previous = race.current.clone();
        race.current.frame += 1;
    }
    app.update();
    assert_eq!(count(&mut app, Kind::Flash), 1);
    assert_eq!(count(&mut app, Kind::Fragment(0)), 12);
}

#[test]
fn stationary_wheel_motion_and_skid_updates_do_not_emit_driving_particles() {
    let mut app = scene();
    app.update();
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.current.frame += 1;
        let car = &mut race.current.cars[0];
        car.physics.wtouch = true;
        car.physics.scz = [120.0; 4];
        car.physics.skid_events += 1;
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(200));
    app.update();
    assert_eq!(count(&mut app, Kind::Dust), 0);
    assert_eq!(count(&mut app, Kind::TireSmoke), 0);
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

#[test]
fn impact_particles_follow_changed_vertices_instead_of_the_car_center() {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let previous = Simulation::from_definition(&definition)
        .snapshot()
        .cars
        .remove(0);
    assert!(impact_origin(&previous, &previous).is_none());
    let mut current = previous.clone();
    let polygons = Arc::make_mut(&mut current.body.polygons);
    let point = &mut polygons[0].vertices[0];
    point[0] += 50;
    let point = *point;
    let expected = super::super::position(&current)
        + super::super::rotation(&current) * super::super::model_position(point);
    let actual = impact_origin(&previous, &current).unwrap();
    assert!(actual.distance(expected) < 0.00001);
    assert!(
        impact_origin(&current, &previous).is_some(),
        "repair geometry changes remain observable, while emission is gated by positive damage"
    );
}
