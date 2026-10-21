//! Read-only vehicle gauges; the solver owns damage, power and reserve timing.
use super::{AuxiliaryHud, CameraSettings};
use crate::race::Race;
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Reserve;
#[derive(Component, Clone, Copy)]
enum Gauge {
    Power,
    Damage,
}
#[derive(Component)]
pub(super) struct Fill(Gauge);
#[derive(Component)]
pub(super) struct Label(Gauge);
impl Gauge {
    fn color(self) -> Color {
        match self {
            Self::Power => Color::srgb(0.25, 0.85, 1.0),
            Self::Damage => Color::srgb(1.0, 0.3, 0.2),
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Power => "POWER",
            Self::Damage => "DAMAGE",
        }
    }
}

pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            super::RacePresentation,
            Node {
                position_type: PositionType::Absolute,
                left: px(22),
                bottom: px(30),
                width: px(270),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            },
        ))
        .with_children(|parent| {
            parent.spawn((
                Reserve,
                Text::new(""),
                Visibility::Hidden,
                TextColor(Color::srgb(1.0, 0.82, 0.2)),
                TextFont {
                    font_size: bevy::text::FontSize::Px(20.0),
                    ..default()
                },
            ));
            for gauge in [Gauge::Power, Gauge::Damage] {
                parent.spawn((
                    Label(gauge),
                    Text::new(gauge.label()),
                    TextColor(Color::WHITE),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(18.0),
                        ..default()
                    },
                ));
                parent
                    .spawn((
                        Node {
                            width: percent(100),
                            height: px(10),
                            ..default()
                        },
                        BackgroundColor(Color::srgba(0.02, 0.025, 0.04, 0.75)),
                    ))
                    .with_children(|bar| {
                        bar.spawn((
                            Fill(gauge),
                            Node {
                                height: percent(100),
                                ..default()
                            },
                            BackgroundColor(gauge.color()),
                        ));
                    });
            }
        });
}

pub(super) fn update(
    race: Res<Race>,
    camera: Res<CameraSettings>,
    mut reserve: Query<(&mut Text, &mut Visibility), With<Reserve>>,
    mut fills: Query<(&mut Node, &Fill)>,
    mut labels: Query<(&mut Text, &Label), Without<Reserve>>,
) {
    let viewed = race.viewed_player(camera.spectated_player);
    let car = &race.current.cars[viewed];
    let power = car.physics.power.clamp(0.0, 98.0) / 98.0;
    let damage = (car.physics.damage_magnitude() as f32
        / race.definition.cars()[viewed].maximum_damage() as f32)
        .clamp(0.0, 1.0);
    let value = |gauge| match gauge {
        Gauge::Power => power,
        Gauge::Damage => damage,
    };
    for (mut node, fill) in &mut fills {
        let width = percent(value(fill.0) * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
    for (mut text, label) in &mut labels {
        text.set_if_neq(Text::new(format!(
            "{}  {:.0}%",
            label.0.label(),
            value(label.0) * 100.0
        )));
    }
    let seconds = car.power_reserve_seconds();
    let active = seconds > 0.0 && !car.physics.is_destroyed() && !race.is_finished();
    for (mut text, mut visibility) in &mut reserve {
        visibility.set_if_neq(if active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        text.set_if_neq(Text::new(format!("SUPERCHARGED  {seconds:.1}s")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::{Mode, StartSequence};
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    #[test]
    fn gauges_use_vehicle_limits_and_reserve_visibility_does_not_hide_them() {
        let definition = RaceDefinition::practice(PlayerCount::default());
        let simulation = Simulation::from_definition(&definition);
        let mut snapshot = simulation.snapshot();
        snapshot.cars[0].physics.power = 98.0;
        snapshot.cars[0].physics.hitmag = definition.cars()[0].maximum_damage() / 2;
        let mut world = World::new();
        world.insert_resource(Race {
            mode: Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: StartSequence::Running,
        });
        world.init_resource::<CameraSettings>();
        world
            .run_system_once(|mut commands: Commands| spawn(&mut commands))
            .unwrap();
        world.run_system_once(update).unwrap();
        let mut fills = world.query::<(&Node, &Fill)>();
        for (node, fill) in fills.iter(&world) {
            let Val::Percent(width) = node.width else {
                panic!("gauge width must be proportional");
            };
            let expected = match fill.0 {
                Gauge::Power => 100.0,
                Gauge::Damage => 50.0,
            };
            assert!((width - expected).abs() < 0.1);
        }
        let reserve = world
            .query_filtered::<Entity, With<Reserve>>()
            .single(&world)
            .unwrap();
        assert_eq!(
            *world.get::<Visibility>(reserve).unwrap(),
            Visibility::Hidden
        );
        world.resource_mut::<Race>().current.cars[0].physics.xtpower = 200;
        world.run_system_once(update).unwrap();
        assert_eq!(
            *world.get::<Visibility>(reserve).unwrap(),
            Visibility::Inherited
        );
        assert!(
            world
                .get::<Text>(reserve)
                .unwrap()
                .0
                .starts_with("SUPERCHARGED")
        );
        world.resource_mut::<Race>().current.cars[0].physics.xtpower = 0;
        world.run_system_once(update).unwrap();
        assert_eq!(
            *world.get::<Visibility>(reserve).unwrap(),
            Visibility::Hidden
        );
        assert_eq!(world.query::<&Fill>().iter(&world).count(), 2);
    }
}
