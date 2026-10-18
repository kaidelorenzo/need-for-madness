//! Screen-space identities follow rendered cars; no names live in rollback state.
use super::{AuxiliaryHud, CarVisual, ChaseCamera};
use crate::race::Race;
use bevy::prelude::*;
use nfm_sim::race::PlayerId;

#[derive(Component)]
pub(super) struct Nameplate {
    player: PlayerId,
    car: Entity,
    height: f32,
}

pub(super) fn spawn(mut commands: Commands, race: Res<Race>, cars: Query<(Entity, &CarVisual)>) {
    for (entity, visual) in &cars {
        let car = &race.current.cars[usize::from(visual.0.0)];
        let definition = &race.definition.cars()[usize::from(car.id.0)];
        let color = race
            .definition
            .paint(car.id)
            .primary
            .or(definition.model().paint_colors()[0])
            .unwrap_or([230; 3]);
        commands.spawn((
            AuxiliaryHud,
            Nameplate {
                player: car.id,
                car: entity,
                height: definition
                    .model()
                    .polygons()
                    .iter()
                    .flat_map(|polygon| &polygon.vertices)
                    .map(|vertex| super::model_position(*vertex).y)
                    .fold(0.0_f32, f32::max)
                    + 0.8,
            },
            Text::new(race.definition.label(car.id)),
            TextFont {
                font_size: bevy::text::FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::WHITE),
            BackgroundColor(Color::srgba(0.01, 0.02, 0.03, 0.65)),
            BorderColor::all(Color::srgb_u8(color[0], color[1], color[2])),
            TextShadow {
                offset: Vec2::splat(1.5),
                color: Color::BLACK,
            },
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::bottom(px(3)),
                padding: UiRect::axes(px(6), px(2)),
                ..default()
            },
            UiTransform::from_translation(Val2::new(percent(-50), percent(-100))),
            Visibility::Hidden,
        ));
    }
}

type Plates<'w, 's> = Query<
    'w,
    's,
    (
        &'static Nameplate,
        &'static mut Node,
        &'static mut Visibility,
        &'static mut TextColor,
        &'static mut TextShadow,
        &'static mut BackgroundColor,
        &'static mut BorderColor,
    ),
>;

pub(super) fn update(
    race: Res<Race>,
    camera: Query<(&Camera, &Transform), With<ChaseCamera>>,
    cars: Query<&Transform, With<CarVisual>>,
    mut labels: Plates,
) {
    let Ok((camera, pose)) = camera.single() else {
        return;
    };
    let viewed = race.current.cars[race.viewed_player()].id;
    for (plate, mut node, mut visibility, mut color, mut shadow, mut background, mut border) in
        &mut labels
    {
        *visibility = Visibility::Hidden;
        if plate.player == viewed {
            continue;
        }
        let Ok(car) = cars.get(plate.car) else {
            continue;
        };
        let position = car.translation + Vec3::Y * plate.height;
        let distance = pose.translation.distance(position);
        let alpha = ((180.0 - distance) / 80.0).clamp(0.0, 1.0);
        if alpha == 0.0 {
            continue;
        }
        let Ok(point) = camera.world_to_viewport(&GlobalTransform::from(*pose), position) else {
            continue;
        };
        if camera
            .logical_viewport_rect()
            .is_none_or(|viewport| !viewport.contains(point))
        {
            continue;
        }
        node.left = px(point.x);
        node.top = px(point.y);
        color.0.set_alpha(alpha);
        shadow.color.set_alpha(alpha);
        background.0.set_alpha(alpha * 0.65);
        border.bottom.set_alpha(alpha);
        *visibility = Visibility::Inherited;
    }
}
