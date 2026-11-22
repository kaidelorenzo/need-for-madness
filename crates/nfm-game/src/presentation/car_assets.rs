//! Reusable car parts. Damaged body meshes remain owned by each car.
use super::{CarMaterial, LEGACY_SCALE, ModelSurface, car_surface_materials, rim_material};
use bevy::prelude::*;
use nfm_sim::model::{RimStyle, Wheel};
use std::collections::HashMap;

#[derive(Resource, Default)]
pub(crate) struct CarRenderAssets {
    surfaces: Option<[Handle<CarMaterial>; ModelSurface::COUNT]>,
    wreck_surfaces: Option<[Handle<CarMaterial>; ModelSurface::COUNT]>,
    tire: Option<Handle<StandardMaterial>>,
    rims: HashMap<[u8; 3], Handle<StandardMaterial>>,
    wheels: HashMap<WheelKey, WheelMeshes>,
}

pub(super) struct CarMaterials {
    pub surfaces: [Handle<CarMaterial>; ModelSurface::COUNT],
    pub tire: Handle<StandardMaterial>,
    pub rim: Handle<StandardMaterial>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct WheelKey {
    height: i32,
    width: i32,
    rim_radius: i32,
    rim_depth: i32,
}
impl WheelKey {
    fn new(wheel: &Wheel, rims: RimStyle) -> Self {
        // Position, steering and rim color leave the local geometry unchanged.
        Self {
            height: wheel.height,
            width: wheel.width.abs(),
            rim_radius: rims.radius,
            rim_depth: rims.depth,
        }
    }
}

#[derive(Default)]
pub(super) struct PreparedWheels(HashMap<WheelKey, WheelGeometry>);

impl PreparedWheels {
    pub(super) fn add(&mut self, wheel: &Wheel, rims: RimStyle) {
        self.0
            .entry(WheelKey::new(wheel, rims))
            .or_insert_with(|| WheelGeometry::new(wheel, rims));
    }
}

struct WheelGeometry {
    tire: Mesh,
    rim: Mesh,
    radius: f32,
}

impl WheelGeometry {
    fn new(wheel: &Wheel, rims: RimStyle) -> Self {
        let shape = WheelShape::new(wheel, rims);
        Self {
            tire: Mesh::from(Cylinder::new(shape.radius, shape.width)),
            rim: shape.rim_mesh(),
            radius: shape.radius,
        }
    }

    fn install(self, meshes: &mut Assets<Mesh>) -> WheelMeshes {
        WheelMeshes {
            tire: meshes.add(self.tire),
            rim: meshes.add(self.rim),
            radius: self.radius,
        }
    }
}

#[derive(Clone)]
pub(super) struct WheelMeshes {
    pub tire: Handle<Mesh>,
    pub rim: Handle<Mesh>,
    pub radius: f32,
}

impl CarRenderAssets {
    pub(super) fn install_wheels(&mut self, meshes: &mut Assets<Mesh>, prepared: PreparedWheels) {
        for (key, geometry) in prepared.0 {
            self.wheels
                .entry(key)
                .or_insert_with(|| geometry.install(meshes));
        }
    }

    pub(super) fn surface_materials(
        &mut self,
        materials: &mut Assets<CarMaterial>,
        wreck: bool,
    ) -> [Handle<CarMaterial>; ModelSurface::COUNT] {
        if wreck {
            self.wreck_surfaces
                .get_or_insert_with(|| {
                    let handles = car_surface_materials(materials);
                    for handle in &handles {
                        let mut material = materials.get_mut(handle).expect("new car surface");
                        material.base.emissive = LinearRgba::BLACK;
                        material.extension.settings.z = 0.0;
                    }
                    handles
                })
                .clone()
        } else {
            self.surfaces
                .get_or_insert_with(|| car_surface_materials(materials))
                .clone()
        }
    }
    pub(super) fn update_lights(
        &self,
        materials: &mut Assets<CarMaterial>,
        night: bool,
        scale: f32,
    ) {
        let Some(surfaces) = &self.surfaces else {
            return;
        };
        for handle in surfaces.iter().chain(self.wreck_surfaces.iter().flatten()) {
            if materials
                .get(handle)
                .is_some_and(|material| material.extension.settings.y.to_bits() != scale.to_bits())
                && let Some(mut material) = materials.get_mut(handle)
            {
                material.extension.settings.y = scale;
            }
        }
        for (surface, channel) in [
            (
                ModelSurface::FrontLight,
                nfm_sim::model::LightChannel::Front,
            ),
            (ModelSurface::RearLight, nfm_sim::model::LightChannel::Rear),
        ] {
            let handle = &surfaces[surface as usize];
            let emission = super::lights::emission(channel, night);
            // Do not mark the shared asset changed or upload it every frame.
            if materials
                .get(handle)
                .is_some_and(|material| material.base.emissive != emission)
                && let Some(mut material) = materials.get_mut(handle)
            {
                material.base.emissive = emission;
                material.extension.settings.z = f32::from(u8::from(night));
            }
        }
    }
    pub(super) fn materials(
        &mut self,
        materials: (&mut Assets<StandardMaterial>, &mut Assets<CarMaterial>),
        rims: RimStyle,
    ) -> CarMaterials {
        CarMaterials {
            surfaces: self.surface_materials(materials.1, false),
            tire: self
                .tire
                .get_or_insert_with(|| materials.0.add(Color::srgb(0.035, 0.035, 0.035)))
                .clone(),
            rim: self
                .rims
                .entry(rims.color)
                .or_insert_with(|| materials.0.add(rim_material(rims.color)))
                .clone(),
        }
    }

    pub(super) fn wheel(
        &mut self,
        meshes: &mut Assets<Mesh>,
        wheel: &Wheel,
        rims: RimStyle,
    ) -> WheelMeshes {
        self.wheels
            .entry(WheelKey::new(wheel, rims))
            .or_insert_with(|| WheelGeometry::new(wheel, rims).install(meshes))
            .clone()
    }
}

struct WheelShape {
    radius: f32,
    width: f32,
    rim_radius: f32,
    cap_radius: f32,
}
/// Shared tire dimensions for mesh construction and display-only bounds.
pub(super) fn tire_shape(wheel: &Wheel) -> Cylinder {
    Cylinder::new(
        (wheel.height as f32 * 1.3 / 100.0).max(0.01),
        (wheel.width.abs() as f32 * 0.8 / 100.0).max(0.01),
    )
}
impl WheelShape {
    fn new(wheel: &Wheel, rims: RimStyle) -> Self {
        let tire = tire_shape(wheel);
        let radius = tire.radius;
        let width = tire.half_height * 2.0;
        let rim_radius = (rims.radius as f32 * LEGACY_SCALE).clamp(radius * 0.35, radius * 0.86);
        let dish = (rims.depth as f32 / 160.0).clamp(-1.0, 1.0);
        Self {
            radius,
            width,
            rim_radius,
            cap_radius: rim_radius * (0.22 - dish * 0.05),
        }
    }
    fn rim_mesh(&self) -> Mesh {
        let mut mesh = Mesh::from(Cylinder::new(self.cap_radius, self.width * 1.09));
        let spoke = Mesh::from(Cuboid::new(
            self.rim_radius * 1.55,
            self.width * 1.06,
            self.rim_radius * 0.14,
        ));
        for angle in [
            0.0,
            std::f32::consts::FRAC_PI_3,
            2.0 * std::f32::consts::FRAC_PI_3,
        ] {
            mesh.merge(&spoke.clone().rotated_by(Quat::from_rotation_y(angle)))
                .expect("generated wheel parts have matching triangle attributes");
        }
        // The old black hub had radius <= 0.86 * tire radius and width <= tire
        // width, so it was fully enclosed by the opaque, capped tire cylinder.
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{
        definition::{CarPaint, RaceDefinition},
        race::Simulation,
        roster::PlayerCount,
    };

    #[test]
    fn shared_lamp_faces_follow_day_and_night_without_replacing_materials() {
        use bevy::color::LinearRgba;
        let mut materials = Assets::<StandardMaterial>::default();
        let mut car_materials = Assets::<CarMaterial>::default();
        let mut assets = CarRenderAssets::default();
        let surfaces = assets
            .materials((&mut materials, &mut car_materials), RimStyle::default())
            .surfaces;
        let front = &surfaces[ModelSurface::FrontLight as usize];
        let rear = &surfaces[ModelSurface::RearLight as usize];
        let count = materials.len();
        assert_eq!(
            car_materials.get(front).unwrap().base.emissive,
            LinearRgba::BLACK
        );
        assert_eq!(
            car_materials.get(rear).unwrap().base.emissive,
            LinearRgba::BLACK
        );
        assets.update_lights(&mut car_materials, true, 2.0);
        assert!(surfaces.iter().all(|handle| {
            (car_materials.get(handle).unwrap().extension.settings.y - 2.0).abs() < f32::EPSILON
        }));
        let front_glow = car_materials.get(front).unwrap().base.emissive;
        let rear_glow = car_materials.get(rear).unwrap().base.emissive;
        assert_ne!(front_glow, LinearRgba::BLACK);
        assert_ne!(rear_glow, LinearRgba::BLACK);
        assert_ne!(front_glow, rear_glow);
        let another = assets
            .materials((&mut materials, &mut car_materials), RimStyle::default())
            .surfaces;
        assert_eq!(surfaces, another);
        assets.update_lights(&mut car_materials, false, 1.0);
        assert_eq!(
            car_materials.get(front).unwrap().base.emissive,
            LinearRgba::BLACK
        );
        assert_eq!(
            car_materials.get(rear).unwrap().base.emissive,
            LinearRgba::BLACK
        );
        assert_eq!(materials.len(), count);
    }

    #[test]
    fn seven_cars_share_static_parts_but_keep_independent_damage_meshes() {
        let definition = RaceDefinition::practice(PlayerCount::new(7).unwrap());
        let snapshot = Simulation::from_definition(&definition).snapshot();
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<CarMaterial>>();
        world.init_resource::<CarRenderAssets>();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut car_materials: ResMut<Assets<CarMaterial>>,
                      mut assets: ResMut<CarRenderAssets>| {
                    for car in &snapshot.cars {
                        super::super::spawn_car(
                            &mut commands,
                            &mut meshes,
                            (&mut materials, &mut car_materials),
                            car,
                            &definition.cars()[usize::from(car.id.0)],
                            CarPaint::default(),
                            &mut assets,
                        );
                    }
                },
            )
            .unwrap();
        assert_eq!(
            world
                .query::<&super::super::WheelVisual>()
                .iter(&world)
                .count(),
            28
        );
        let mut wheels = world.query_filtered::<&Mesh3d, Without<super::super::CarSurface>>();
        assert_eq!(wheels.iter(&world).count(), 56);
        let mut bodies = world.query::<&super::super::VisualModel>();
        let body_meshes: Vec<_> = bodies
            .iter(&world)
            .flat_map(|body| body.meshes.iter().flatten().map(Handle::id))
            .collect();
        let unique: std::collections::HashSet<_> = body_meshes.iter().collect();
        assert_eq!(
            unique.len(),
            body_meshes.len(),
            "damage must never mutate another car's body"
        );
        assert_eq!(world.resource::<Assets<StandardMaterial>>().len(), 2);
        assert_eq!(
            world.resource::<Assets<CarMaterial>>().len(),
            ModelSurface::COUNT
        );
        let mut unique_parts = std::collections::HashSet::new();
        for mesh in wheels.iter(&world) {
            unique_parts.insert(mesh.0.id());
        }
        assert_eq!(
            unique_parts.len(),
            world.resource::<CarRenderAssets>().wheels.len() * 2
        );
    }

    #[test]
    fn wheel_cache_separates_shape_and_paint_without_rebuilding_identical_parts() {
        let mut assets = CarRenderAssets::default();
        let mut meshes = Assets::default();
        let mut materials = Assets::default();
        let mut car_materials = Assets::<CarMaterial>::default();
        let mut wheel = Wheel {
            center: [0; 3],
            width: 20,
            height: 40,
            steering: false,
            legacy_shading: 0,
        };
        let mut rims = RimStyle::default();
        let first = assets.wheel(&mut meshes, &wheel, rims);
        let first_materials = assets.materials((&mut materials, &mut car_materials), rims);
        wheel.center = [100, 20, -100];
        wheel.width = -20;
        wheel.steering = true;
        rims.color = [255, 0, 0];
        let repainted = assets.wheel(&mut meshes, &wheel, rims);
        let repainted_materials = assets.materials((&mut materials, &mut car_materials), rims);
        assert_eq!(first.tire, repainted.tire);
        assert_eq!(first.rim, repainted.rim);
        assert_eq!(first_materials.surfaces, repainted_materials.surfaces);
        assert_eq!(first_materials.tire, repainted_materials.tire);
        assert_ne!(first_materials.rim, repainted_materials.rim);
        assert_eq!(meshes.len(), 2);
        rims.depth += 30;
        let reshaped = assets.wheel(&mut meshes, &wheel, rims);
        assert_ne!(first.rim, reshaped.rim);
        // The rim retains the cap's complete mesh plus all three spoke meshes.
        let shape = WheelShape::new(&wheel, rims);
        let cap = Mesh::from(Cylinder::new(shape.cap_radius, shape.width * 1.09));
        let spoke = Mesh::from(Cuboid::new(
            shape.rim_radius * 1.55,
            shape.width * 1.06,
            shape.rim_radius * 0.14,
        ));
        let merged = meshes.get(&reshaped.rim).unwrap();
        assert_eq!(
            merged.count_vertices(),
            cap.count_vertices() + 3 * spoke.count_vertices()
        );
        assert_eq!(
            merged.indices().unwrap().len(),
            cap.indices().unwrap().len() + 3 * spoke.indices().unwrap().len()
        );
    }
}
