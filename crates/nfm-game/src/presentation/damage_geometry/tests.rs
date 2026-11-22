use super::*;
use bevy::ecs::system::RunSystemOnce;
use nfm_sim::{race::Simulation, roster::PlayerCount};

fn fixture() -> World {
    AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    let definition = Arc::new(RaceDefinition::practice(PlayerCount::new(1).unwrap()));
    let simulation = Simulation::from_definition(&definition);
    let snapshot = simulation.snapshot();
    let mut world = World::new();
    world.init_resource::<Assets<Mesh>>();
    world.init_resource::<Assets<StandardMaterial>>();
    world.init_resource::<Assets<super::super::CarMaterial>>();
    world.init_resource::<super::super::CarRenderAssets>();
    world.insert_resource(crate::race::Race {
        mode: crate::race::Mode::offline(simulation),
        previous: snapshot.clone(),
        current: snapshot,
        definition,
        error: None,
        start: crate::race::StartSequence::Running,
    });
    world
        .run_system_once(
            |mut commands: Commands,
             race: Res<crate::race::Race>,
             mut meshes: ResMut<Assets<Mesh>>,
             mut materials: ResMut<Assets<StandardMaterial>>,
             mut car_materials: ResMut<Assets<super::super::CarMaterial>>,
             mut cache: ResMut<super::super::CarRenderAssets>| {
                super::super::spawn_car(
                    &mut commands,
                    &mut meshes,
                    (&mut materials, &mut car_materials),
                    &race.current.cars[0],
                    &race.definition.cars()[0],
                    race.definition.paint(race.current.cars[0].id),
                    &mut cache,
                );
            },
        )
        .unwrap();
    world
}

fn settle(world: &mut World, wreck: bool) {
    for _ in 0..1000 {
        world.run_system_once(super::super::present).unwrap();
        if world
            .query::<&VisualModel>()
            .iter(world)
            .all(|model| model.wreck == wreck && model.pending.is_none())
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("appearance did not settle");
}
fn colors(world: &mut World) -> bevy::mesh::VertexAttributeValues {
    let mesh = world.query::<&VisualModel>().single(world).unwrap().meshes
        [ModelSurface::Opaque as usize]
        .as_ref()
        .unwrap()
        .clone();
    world
        .resource::<Assets<Mesh>>()
        .get(&mesh)
        .unwrap()
        .attribute(Mesh::ATTRIBUTE_COLOR)
        .unwrap()
        .clone()
}

#[test]
fn wasting_without_deformation_updates_colors_and_repair_discards_stale_wreck_work() {
    let mut world = fixture();
    let original = colors(&mut world);
    let polygons = world.resource::<crate::race::Race>().current.cars[0]
        .body
        .polygons
        .clone();
    world.resource_mut::<crate::race::Race>().current.cars[0]
        .physics
        .dest = true;
    settle(&mut world, true);
    assert_ne!(
        colors(&mut world),
        original,
        "wasting alone changes the palette"
    );
    assert!(Arc::ptr_eq(
        &polygons,
        &world.resource::<crate::race::Race>().current.cars[0]
            .body
            .polygons
    ));
    let stale = Prepared {
        wreck: true,
        polygons: polygons.clone(),
        wear: Arc::default(),
        meshes: ModelSurface::ALL.map(|surface| {
            super::super::model_mesh::car_mesh_with_wreck(&polygons, None, surface, &[], true)
        }),
    };
    world
        .query::<&mut VisualModel>()
        .single_mut(&mut world)
        .unwrap()
        .pending = Some(AsyncComputeTaskPool::get().spawn(async move { stale }));
    world.resource_mut::<crate::race::Race>().current.cars[0]
        .physics
        .dest = false;
    settle(&mut world, false);
    assert_eq!(
        colors(&mut world),
        original,
        "repair restores paint despite pending wreck work"
    );
}

#[test]
fn impact_wear_updates_paint_without_requiring_vertex_movement() {
    let mut world = fixture();
    let original = colors(&mut world);
    let count = world.resource::<crate::race::Race>().current.cars[0]
        .body
        .polygons
        .len();
    {
        let mut race = world.resource_mut::<crate::race::Race>();
        race.current.cars[0].physics.face_wear = vec![
            nfm_sim::legacy_physics::FaceWear {
                accumulated: 90,
                displayed: 80,
            };
            count
        ]
        .into();
    }
    settle(&mut world, false);
    assert_ne!(colors(&mut world), original);
    world.resource_mut::<crate::race::Race>().current.cars[0]
        .physics
        .face_wear = Arc::default();
    settle(&mut world, false);
    assert_eq!(colors(&mut world), original);
}

#[test]
fn wreck_materials_do_not_change_live_cars_or_relatch_lamps_at_night() {
    let mut cache = super::super::CarRenderAssets::default();
    let mut materials = Assets::default();
    let live = cache.surface_materials(&mut materials, false);
    let wreck = cache.surface_materials(&mut materials, true);
    cache.update_lights(&mut materials, true, 2.0);
    for surface in [ModelSurface::FrontLight, ModelSurface::RearLight] {
        assert_ne!(
            materials
                .get(&live[surface as usize])
                .unwrap()
                .base
                .emissive,
            LinearRgba::BLACK
        );
        assert_eq!(
            materials
                .get(&wreck[surface as usize])
                .unwrap()
                .base
                .emissive,
            LinearRgba::BLACK
        );
        assert_eq!(
            materials
                .get(&wreck[surface as usize])
                .unwrap()
                .extension
                .settings
                .y,
            2.0
        );
    }
    assert_eq!(cache.surface_materials(&mut materials, false), live);
}
