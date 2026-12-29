//! A shared, feathered footprint follows the highest driveable plane below each car.
use super::{CarVisual, LEGACY_SCALE, world_position};
use bevy::{
    asset::RenderAssetUsages,
    light::{NotShadowCaster, NotShadowReceiver},
    mesh::PrimitiveTopology,
    prelude::*,
};
use nfm_config::TrackLighting;

#[derive(Clone)]
pub(super) struct AssetsCache(Handle<Mesh>, Handle<StandardMaterial>);

impl AssetsCache {
    pub(super) fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        let mut positions = Vec::new();
        let mut colors = Vec::new();
        for i in 0..16_u8 {
            let point = |k: u8| {
                let angle = f32::from(k) * std::f32::consts::TAU / 16.;
                [angle.cos(), 0., angle.sin()]
            };
            positions.extend([[0., 0., 0.], point(i + 1), point(i)]);
            colors.extend([0.65, 0., 0.].map(|a| [0., 0., 0., a]));
        }
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_computed_normals();
        Self(
            meshes.add(mesh),
            materials.add(StandardMaterial {
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                depth_bias: 2.,
                ..default()
            }),
        )
    }

    pub(super) fn spawn(self, car: &mut ChildSpawnerCommands, wheels: &[nfm_sim::model::Wheel]) {
        let mut radius = Vec2::new(0.75, 1.3);
        for wheel in wheels {
            let point = super::model_position(wheel.center).xz().abs();
            radius = radius.max(point + Vec2::new(0.45, 0.8));
        }
        car.spawn((
            Footprint(radius),
            Mesh3d(self.0),
            MeshMaterial3d(self.1),
            NotShadowCaster,
            NotShadowReceiver,
            Visibility::Hidden,
        ));
    }
}

#[derive(Component)]
pub(super) struct Footprint(Vec2);
#[derive(Component)]
pub(super) struct Receivers(Vec<Plane>);
struct Plane {
    center: Vec3,
    radius: Vec3,
    slope: Vec2,
}
impl Receivers {
    pub(super) fn new(track: &nfm_sim::race::Track) -> Self {
        Self(
            track
                .trackers
                .iter()
                .filter(|t| t.xy.abs() < 90 && t.zy.abs() < 90)
                .map(|t| Plane {
                    center: world_position([t.x, t.y, t.z]),
                    radius: Vec3::new(t.radx as f32, t.rady as f32, t.radz as f32) * LEGACY_SCALE,
                    // Source Y and Z both have the opposite sign in world space.
                    slope: Vec2::new(
                        -(t.xy as f32).to_radians().tan(),
                        (t.zy as f32).to_radians().tan(),
                    ),
                })
                .collect(),
        )
    }
    fn below(&self, position: Vec3) -> (f32, Vec3) {
        let mut height = 0.;
        let mut normal = Vec3::Y;
        for p in &self.0 {
            let offset = position.xz() - p.center.xz();
            if offset.abs().cmpgt(p.radius.xz()).any() {
                continue;
            }
            let dy = p.slope.dot(offset);
            let y = p.center.y + dy;
            if dy.abs() <= p.radius.y && y >= height && y <= position.y {
                height = y;
                normal = Vec3::new(-p.slope.x, 1., -p.slope.y).normalize();
            }
        }
        (height, normal)
    }
}

impl Footprint {
    fn project(&self, car: &Transform, planes: &Receivers) -> Option<Transform> {
        let (y, normal) = planes.below(car.translation);
        let height = car.translation.y - y;
        if !(0.0..24.).contains(&height) {
            return None;
        }
        let size = (1. - (height - 1.).max(0.) / 23.).max(0.);
        let up = Quat::from_rotation_arc(Vec3::Y, normal);
        let heading = up.inverse() * *car.forward();
        let yaw = (-heading.x).atan2(-heading.z);
        let inverse = car.rotation.inverse();
        Some(Transform {
            translation: inverse * (Vec3::NEG_Y * height + normal * 0.015),
            rotation: inverse * up * Quat::from_rotation_y(yaw),
            scale: Vec3::new(self.0.x * size, 1., self.0.y * size),
        })
    }
}
pub(super) fn update(
    settings: Option<Res<crate::menu::settings::Values>>,
    planes: Query<&Receivers>,
    cars: Query<&Transform, (With<CarVisual>, Without<Footprint>)>,
    mut shadows: Query<(&ChildOf, &Footprint, &mut Transform, &mut Visibility)>,
) {
    let enabled = settings
        .is_some_and(|v| v.display.car_shadows && v.display.track_lighting != TrackLighting::Full);
    let stage = planes.single().ok().filter(|_| enabled);
    for (parent, footprint, mut pose, mut visible) in &mut shadows {
        if let Some(stage) = stage
            && let Ok(car) = cars.get(parent.parent())
            && let Some(projected) = footprint.project(car, stage)
        {
            pose.set_if_neq(projected);
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadow_follows_ramp_through_roll_and_disappears_high_above_it() {
        let planes = Receivers(vec![Plane {
            center: Vec3::Y * 2.,
            radius: Vec3::splat(3.),
            slope: Vec2::new(0.5, 0.),
        }]);
        let footprint = Footprint(Vec2::new(1., 2.));
        let mut car = Transform::from_xyz(1., 3., 0.).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            1.,
            0.5,
            2.,
        ));
        let shadow = car.mul_transform(footprint.project(&car, &planes).unwrap());
        let normal = Vec3::new(-0.5, 1., 0.).normalize();
        assert!(shadow.up().dot(normal) > 0.9999);
        assert!(
            shadow
                .translation
                .distance(Vec3::new(1., 2.5, 0.) + normal * 0.015)
                < 0.0001
        );
        car.translation.y += 10.;
        assert!(footprint.project(&car, &planes).unwrap().scale.x < shadow.scale.x);
        car.translation.y += 20.;
        assert!(footprint.project(&car, &planes).is_none());
        assert_eq!(planes.below(Vec3::Y), (0., Vec3::Y));
        assert_eq!(planes.below(Vec3::splat(4.)), (0., Vec3::Y));
    }
}
