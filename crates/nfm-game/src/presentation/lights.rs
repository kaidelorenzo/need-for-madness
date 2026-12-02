//! Authored car lamp surfaces glow on night stages.
use bevy::prelude::*;
use nfm_sim::{model::LightChannel, race::Track};

pub(super) fn emission(channel: LightChannel, night: bool) -> bevy::color::LinearRgba {
    use bevy::color::LinearRgba;
    match (night, channel) {
        (true, LightChannel::Front) => LinearRgba::rgb(4.0, 3.6, 2.8),
        (true, LightChannel::Rear) => LinearRgba::rgb(4.0, 0.08, 0.04),
        _ => LinearRgba::BLACK,
    }
}

pub(super) fn update(
    track: Option<Res<Track>>,
    assets: Res<super::CarRenderAssets>,
    mut materials: ResMut<Assets<super::CarMaterial>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let night = track.is_some_and(|track| track.atmosphere.lights_on);
    let scale = window
        .single()
        .map_or(1.0, |window| window.resolution.scale_factor());
    assets.update_lights(&mut materials, night, scale);
}

#[cfg(test)]
mod tests {
    use super::super::ModelSurface;
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::model::RimStyle;

    #[test]
    fn authored_lamp_faces_switch_between_emissive_and_daytime_materials() {
        let mut world = World::new();
        world.init_resource::<super::super::CarRenderAssets>();
        world.init_resource::<Assets<super::super::CarMaterial>>();
        let surfaces =
            world.resource_scope(|world, mut assets: Mut<super::super::CarRenderAssets>| {
                let mut standard = Assets::<StandardMaterial>::default();
                let mut materials = world.resource_mut::<Assets<super::super::CarMaterial>>();
                assets
                    .materials((&mut standard, &mut materials), RimStyle::default())
                    .surfaces
            });
        world.init_resource::<Track>();

        for night in [true, false] {
            world.resource_mut::<Track>().atmosphere.lights_on = night;
            world.run_system_once(update).unwrap();
            let materials = world.resource::<Assets<super::super::CarMaterial>>();
            for (surface, channel) in [
                (ModelSurface::FrontLight, LightChannel::Front),
                (ModelSurface::RearLight, LightChannel::Rear),
            ] {
                let material = materials.get(&surfaces[surface as usize]).unwrap();
                assert_eq!(material.base.emissive, emission(channel, night));
                assert_eq!(material.extension.settings.z, f32::from(u8::from(night)));
            }
        }
    }
}
