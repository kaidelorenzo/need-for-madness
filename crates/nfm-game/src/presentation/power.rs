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
    Reserve,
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
            Self::Reserve => Color::srgb(1.0, 0.82, 0.2),
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Power => "POWER",
            Self::Damage => "DAMAGE",
            // xtGraphics announces full trick power as "Power To The MAX".
            Self::Reserve => "POWER TO THE MAX",
        }
    }
}

pub(super) fn spawn(commands: &mut ChildSpawnerCommands) {
    commands
        .spawn((
            AuxiliaryHud,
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
            for gauge in [Gauge::Reserve, Gauge::Power, Gauge::Damage] {
                spawn_gauge(parent, gauge);
            }
        });
}

fn spawn_gauge(parent: &mut ChildSpawnerCommands, gauge: Gauge) {
    let mut row = parent.spawn(Node {
        display: if matches!(gauge, Gauge::Reserve) {
            Display::None
        } else {
            Display::Flex
        },
        flex_direction: FlexDirection::Column,
        row_gap: px(4),
        ..default()
    });
    if matches!(gauge, Gauge::Reserve) {
        row.insert(Reserve);
    }
    row.with_children(|row| {
        row.spawn((
            Label(gauge),
            Text::new(gauge.label()),
            TextColor(Color::WHITE),
            TextFont {
                font_size: bevy::text::FontSize::Px(18.0),
                ..default()
            },
        ));
        row.spawn((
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
    });
}

pub(super) fn update(
    race: Res<Race>,
    camera: Res<CameraSettings>,
    mut reserve: Query<&mut Node, With<Reserve>>,
    mut fills: Query<(&mut Node, &Fill), Without<Reserve>>,
    mut labels: Query<(&mut Text, &Label)>,
) {
    let viewed = race.viewed_player(camera.spectated_player);
    let car = &race.current.cars[viewed];
    let power = car.physics.power.clamp(0.0, 98.0) / 98.0;
    let damage_limit = race.definition.cars()[viewed].maximum_damage();
    let damage_amount = car.physics.damage_magnitude().clamp(0, damage_limit);
    let damage = damage_amount as f32 / damage_limit as f32;
    let damage_percent = i64::from(damage_amount) * 100 / i64::from(damage_limit);
    let seconds = car.power_reserve_seconds();
    // Java awards 100 or 200 reference updates of protection after a full-power trick.
    let capacity_seconds = 200.0 / nfm_sim::race::LEGACY_UPDATES_PER_SECOND;
    let value = |gauge| match gauge {
        Gauge::Power => power,
        Gauge::Damage => damage,
        Gauge::Reserve => (seconds / capacity_seconds).clamp(0.0, 1.0),
    };
    for (mut node, fill) in &mut fills {
        let width = percent(value(fill.0) * 100.0);
        if node.width != width {
            node.width = width;
        }
    }
    for (mut text, label) in &mut labels {
        let name = label.0.label();
        let caption = match label.0 {
            Gauge::Reserve => format!("{name}  {seconds:.1}s"),
            Gauge::Power => format!("{name}  {:.0}%", power * 100.0),
            Gauge::Damage => format!("{name}  {damage_percent}%"),
        };
        text.set_if_neq(Text::new(caption));
    }
    let active = seconds > 0.0 && !car.physics.is_destroyed() && !race.is_finished();
    let display = if active { Display::Flex } else { Display::None };
    for mut row in &mut reserve {
        if row.display != display {
            row.display = display;
        }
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
            mode: Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: StartSequence::Running,
        });
        world.init_resource::<CameraSettings>();
        world
            .run_system_once(|mut commands: Commands| {
                commands.spawn(Node::default()).with_children(spawn);
            })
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
                Gauge::Reserve => 0.0,
            };
            assert!((width - expected).abs() < 0.1);
        }
        let reserve = world
            .query_filtered::<Entity, With<Reserve>>()
            .single(&world)
            .unwrap();
        assert_eq!(world.get::<Node>(reserve).unwrap().display, Display::None);
        world.resource_mut::<Race>().current.cars[0].physics.xtpower = 200;
        world.run_system_once(update).unwrap();
        assert_eq!(world.get::<Node>(reserve).unwrap().display, Display::Flex);
        let caption = world
            .query::<(&Text, &Label)>()
            .iter(&world)
            .find(|(_, label)| matches!(label.0, Gauge::Reserve))
            .unwrap()
            .0;
        assert!(caption.starts_with("POWER TO THE MAX"));
        let reserve_width = |world: &mut World| {
            world
                .query::<(&Node, &Fill)>()
                .iter(world)
                .find(|(_, fill)| matches!(fill.0, Gauge::Reserve))
                .unwrap()
                .0
                .width
        };
        assert_eq!(reserve_width(&mut world), percent(100));
        world.resource_mut::<Race>().current.cars[0].physics.xtpower = 100;
        world.run_system_once(update).unwrap();
        assert_eq!(reserve_width(&mut world), percent(50));
        world.resource_mut::<Race>().current.cars[0].physics.xtpower = 0;
        world.run_system_once(update).unwrap();
        assert_eq!(world.get::<Node>(reserve).unwrap().display, Display::None);
        assert_eq!(world.query::<&Fill>().iter(&world).count(), 3);

        let damage_limit = world.resource::<Race>().definition.cars()[0].maximum_damage();
        for (damage, expected) in [
            (damage_limit - 1, "DAMAGE  99%"),
            (damage_limit, "DAMAGE  100%"),
        ] {
            world.resource_mut::<Race>().current.cars[0].physics.hitmag = damage;
            world.run_system_once(update).unwrap();
            let caption = world
                .query::<(&Text, &Label)>()
                .iter(&world)
                .find(|(_, label)| matches!(label.0, Gauge::Damage))
                .unwrap()
                .0;
            assert_eq!(caption.0, expected);
        }
    }
}
