//! Transient race feedback from confirmed simulation boundaries, never prediction.
use super::{AuxiliaryHud, RacePresentation, identity};
use crate::race::{Mode, Race, RaceSettings, RaceSystems};
use bevy::prelude::*;
use nfm_sim::{legacy_physics::VehicleDynamics, race::Snapshot};
use std::collections::VecDeque;

#[derive(Resource, Default)]
pub(super) struct Announcements {
    round: Option<u32>,
    frame: Option<u32>,
    previous: Vec<CarStatus>,
    trick: Option<Notice>,
    checkpoint: Option<Notice>,
    wasted: VecDeque<Notice>,
}
#[derive(Clone, Copy)]
struct CarStatus {
    wasted: bool,
    awarded: bool,
    progress: (u8, usize),
}
impl CarStatus {
    fn from_car(car: &nfm_sim::race::CarSnapshot) -> Self {
        Self {
            wasted: car.physics.is_destroyed() || car.progress.eliminated_at.is_some(),
            awarded: car.physics.trcnt == 10,
            progress: (car.progress.completed_laps, car.progress.next_checkpoint),
        }
    }
}
struct Notice {
    text: String,
    remaining: f32,
}
impl Notice {
    fn new(text: String) -> Self {
        Self {
            text,
            remaining: 4.0,
        }
    }
}
#[derive(Component)]
pub(super) enum Line {
    Checkpoint,
    Trick,
    Wasted,
    LowPower,
    AirControl,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<crate::input::LocalInput>().add_systems(
        FixedUpdate,
        observe
            .after(RaceSystems::Step)
            .run_if(resource_exists::<Race>)
            .run_if(resource_exists::<Announcements>),
    );
}
pub(super) fn spawn(commands: &mut Commands) {
    commands.insert_resource(Announcements::default());
    commands
        .spawn((
            RacePresentation,
            AuxiliaryHud,
            Node {
                position_type: PositionType::Absolute,
                // Clear the top-center navigation arrow and its target label.
                top: px(180),
                left: percent(10),
                width: percent(80),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|parent| {
            for (line, color) in [
                (Line::Checkpoint, Color::srgb(0.4, 1.0, 0.6)),
                (Line::Trick, Color::srgb(0.4, 0.8, 1.0)),
                (Line::Wasted, Color::srgb(1.0, 0.5, 0.3)),
                (Line::LowPower, Color::srgb(1.0, 0.82, 0.2)),
                (Line::AirControl, Color::srgba(0.8, 0.84, 0.88, 0.75)),
            ] {
                let font_size = if matches!(&line, Line::AirControl) {
                    16.0
                } else {
                    24.0
                };
                parent.spawn((
                    line,
                    Text::new(""),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(font_size),
                        ..default()
                    },
                    TextColor(color),
                    TextLayout::justify(Justify::Center),
                    TextShadow {
                        offset: Vec2::splat(2.0),
                        color: Color::BLACK,
                    },
                ));
            }
        });
}

impl Announcements {
    fn observe(
        &mut self,
        snapshot: &Snapshot,
        local: Option<usize>,
        label: impl Fn(usize) -> String,
    ) {
        let round = snapshot.race.restart.round;
        if self.round != Some(round) {
            *self = Self {
                round: Some(round),
                ..default()
            };
        }
        if self.frame.is_some_and(|frame| snapshot.frame <= frame) {
            return;
        }
        for (slot, car) in snapshot.cars.iter().enumerate() {
            let status = CarStatus::from_car(car);
            if let Some(old) = self.previous.get(slot) {
                if Some(slot) == local
                    && status.progress != old.progress
                    && !status.wasted
                    && car.progress.finished_at.is_none()
                    && !snapshot.race.outcome.is_finished()
                {
                    self.checkpoint = Some(Notice {
                        text: "Checkpoint!".into(),
                        remaining: 2.0,
                    });
                }
                if Some(slot) == local
                    && status.awarded
                    && !old.awarded
                    && !status.wasted
                    && let Some(text) = trick_name(&car.physics)
                {
                    self.trick = Some(Notice::new(text));
                }
                if Some(slot) != local && status.wasted && !old.wasted {
                    if self.wasted.len() == 3 {
                        self.wasted.pop_front();
                    }
                    let name = label(slot);
                    let text = if car
                        .progress
                        .wasted_by
                        .is_some_and(|player| Some(usize::from(player.0)) == local)
                    {
                        format!("You wasted {name}!")
                    } else {
                        format!("{name} has been wasted!")
                    };
                    self.wasted.push_back(Notice::new(text));
                }
            }
        }
        self.previous = snapshot.cars.iter().map(CarStatus::from_car).collect();
        self.frame = Some(snapshot.frame);
    }
    fn elapse(&mut self, seconds: f32) {
        for notice in [&mut self.trick, &mut self.checkpoint] {
            if let Some(active) = notice {
                active.remaining -= seconds;
                if active.remaining <= 0.0 {
                    *notice = None;
                }
            }
        }
        self.wasted.retain_mut(|notice| {
            notice.remaining -= seconds;
            notice.remaining > 0.0
        });
    }
}

fn observe(race: Res<Race>, settings: Res<RaceSettings>, mut notices: ResMut<Announcements>) {
    if race.error.is_some() {
        return;
    }
    let local = race.mode.player();
    let label =
        |slot| identity::roster_label(&race.definition, slot, &settings.options.cars).to_owned();
    if notices.frame.is_none() && race.previous.frame == 0 {
        notices.observe(&race.previous, local, label);
    }
    if matches!(race.mode, Mode::Offline(_)) || race.is_spectator() {
        if let Mode::Offline(worker) = &race.mode {
            for snapshot in worker.history() {
                if notices.frame.is_none_or(|frame| snapshot.frame > frame) {
                    notices.observe(snapshot, local, label);
                }
            }
        }
        notices.observe(&race.current, local, label);
    } else if let Some(session) = race.mode.session()
        && let Some(confirmed) = session.confirmed_through()
    {
        let end = confirmed.saturating_add(1);
        let start = notices
            .frame
            .map_or(end.saturating_sub(255), |frame| frame.saturating_add(1))
            .max(end.saturating_sub(255));
        for frame in start..=end {
            if let Some(snapshot) = session.confirmed_snapshot(frame) {
                notices.observe(&snapshot, local, label);
            }
        }
    }
}

pub(super) fn update(
    race: Res<Race>,
    time: Res<Time>,
    mut notices: ResMut<Announcements>,
    input: Res<crate::input::LocalInput>,
    mut lines: Query<(&Line, &mut Text)>,
) {
    notices.elapse(time.delta_secs());
    let car = &race.current.cars[race.mode.player().unwrap_or(0)];
    let prompt = low_power_prompt(&car.physics)
        && !race.is_finished()
        && race.start_label().is_none()
        && race.error.is_none();
    let air_control = if !race.is_finished()
        && race.start_label().is_none()
        && race.error.is_none()
        && !race.is_spectator()
    {
        air_control_prompt(car, input.0)
    } else {
        None
    };
    for (line, mut text) in &mut lines {
        let value = match line {
            Line::Checkpoint if !race.is_finished() => notices
                .checkpoint
                .as_ref()
                .map_or_else(String::new, |notice| notice.text.clone()),
            Line::Trick => notices
                .trick
                .as_ref()
                .map_or_else(String::new, |notice| notice.text.clone()),
            Line::Wasted => notices
                .wasted
                .iter()
                .map(|notice| notice.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            Line::LowPower if prompt && notices.trick.is_none() => {
                "Power low, perform a stunt!".into()
            }
            Line::AirControl => air_control.unwrap_or_default().into(),
            Line::Checkpoint | Line::LowPower => String::new(),
        };
        text.set_if_neq(Text::new(value));
    }
}

// A quiet live state indicator, following Mad.drive's aerial-control gates.
// In particular, a ground-held trick button can leave `pushed` latched until
// release; free flight alone must not advertise that trick entry is ready.
fn air_control_prompt(
    car: &nfm_sim::race::CarSnapshot,
    input: nfm_sim::input::Input,
) -> Option<&'static str> {
    use nfm_sim::{air_control::AerialControl, input::Input};
    match AerialControl::for_vehicle(&car.physics, car.body.y) {
        AerialControl::Ready => Some("Airborne"),
        AerialControl::Recovery { allowed } if allowed != 0 => {
            let held = input.bits() & (Input::UP | Input::DOWN | Input::LEFT | Input::RIGHT);
            let usable = held & allowed;
            let roll = usable & (Input::LEFT | Input::RIGHT);
            let pitch = usable & (Input::UP | Input::DOWN);
            // Existing inertia is not permission to grow a held, latched input.
            // Opposing pairs cancel rotation; recovery has no flying boost.
            (held == 0
                || roll == Input::LEFT
                || roll == Input::RIGHT
                || pitch == Input::UP
                || pitch == Input::DOWN)
                .then_some("Recovery")
        }
        _ => None,
    }
}

fn low_power_prompt(car: &VehicleDynamics) -> bool {
    car.power < 45.0 && car.mtouch && car.capcnt == 0 && !car.is_destroyed()
}

/// Java xtGraphics.stat L8155–8280 classifies loops, rolls and yaw rotations.
/// Read the accumulators without Java's presentation-side mutation of physics.
/// <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L8155>
fn trick_name(car: &VehicleDynamics) -> Option<String> {
    let mut parts = Vec::new();
    let pitch = revolutions(car.travzy, 225.0);
    if pitch > 0 {
        parts.push(multiple(pitch, "Forward loop"));
    } else if pitch < 0 {
        parts.push(multiple(-pitch, "Backloop"));
    } else if car.ftab && car.btab {
        parts.push("Tabletop and reversed tabletop".into());
    } else if car.ftab || car.btab {
        parts.push("Tabletop".into());
    }
    let roll = revolutions(car.travxy.abs(), 270.0);
    if roll > 0 {
        parts.push(multiple(roll, "Rollspin"));
    } else if car.rtab {
        parts.push(
            if parts.is_empty() {
                "Tabletop"
            } else {
                "Flipside"
            }
            .into(),
        );
    }
    let yaw = ((car.travxz.abs() - 90.0) / 180.0).ceil().clamp(0.0, 6.0) * 180.0;
    if yaw > 0.0 {
        parts.push(format!("{yaw:.0} spin"));
    }
    if car.surfer {
        parts.push("Surfer".into());
    }
    (!parts.is_empty()).then(|| parts.join(" + "))
}
fn revolutions(angle: f32, threshold: f32) -> i32 {
    // Bounds protect formatting from pathological input; the solver's travel is finite.
    #[allow(clippy::cast_possible_truncation)]
    let count = ((angle.abs() - threshold) / 360.0).ceil().clamp(0.0, 99.0) as i32;
    if angle < 0.0 { -count } else { count }
}
fn multiple(count: i32, name: &str) -> String {
    match count {
        1 => name.into(),
        2 => format!("Double {name}"),
        3 => format!("Triple {name}"),
        _ => format!("Massive {name}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    fn snapshot() -> Snapshot {
        Simulation::from_definition(&RaceDefinition::practice(PlayerCount::new(4).unwrap()))
            .snapshot()
    }

    #[test]
    fn checkpoints_announce_once_for_the_local_car_except_the_race_finish() {
        let mut state = snapshot();
        let mut notices = Announcements::default();
        let label = |slot| format!("Driver {slot}");
        notices.observe(&state, Some(0), label);
        state.frame = 1;
        state.cars[1].progress.next_checkpoint += 1;
        notices.observe(&state, Some(0), label);
        assert!(notices.checkpoint.is_none());
        state.frame = 2;
        state.cars[0].progress.next_checkpoint += 1;
        notices.observe(&state, Some(0), label);
        assert_eq!(notices.checkpoint.as_ref().unwrap().text, "Checkpoint!");
        notices.elapse(1.0);
        notices.observe(&state, Some(0), label);
        assert_eq!(notices.checkpoint.as_ref().unwrap().remaining, 1.0);
        notices.elapse(1.1);
        assert!(notices.checkpoint.is_none());
        state.frame = 1; // Older rollback boundary must not re-announce.
        notices.observe(&state, Some(0), label);
        assert!(notices.checkpoint.is_none());
        state.frame = 3;
        state.cars[0].progress.completed_laps += 1;
        state.cars[0].progress.next_checkpoint = 0;
        notices.observe(&state, Some(0), label);
        assert!(notices.checkpoint.is_some());
        state.frame = 4;
        state.race.restart.round += 1;
        notices.observe(&state, Some(0), label);
        assert!(notices.checkpoint.is_none());
        state.frame = 5;
        state.cars[0].progress.next_checkpoint += 1;
        state.cars[0].progress.finished_at = Some(state.frame);
        notices.observe(&state, Some(0), label);
        assert!(notices.checkpoint.is_none());
    }

    #[test]
    fn trick_names_preserve_java_thresholds_and_combine_axes_without_mutating_physics() {
        let mut car = snapshot().cars.remove(0).physics;
        car.travzy = 225.0;
        car.travxy = 270.0;
        car.travxz = 90.0;
        assert_eq!(trick_name(&car), None);
        car.travzy = 360.0;
        car.travxy = 720.0;
        car.travxz = 180.0;
        car.surfer = true;
        let before = car.clone();
        assert_eq!(
            trick_name(&car).as_deref(),
            Some("Forward loop + Double Rollspin + 180 spin + Surfer")
        );
        assert_eq!(car, before);
        car.travzy = -720.0;
        car.travxy = 0.0;
        car.travxz = 0.0;
        car.surfer = false;
        assert_eq!(trick_name(&car).as_deref(), Some("Double Backloop"));
        car.travzy = 0.0;
        car.ftab = true;
        car.btab = true;
        assert_eq!(
            trick_name(&car).as_deref(),
            Some("Tabletop and reversed tabletop")
        );
    }

    #[test]
    fn confirmed_announcements_do_not_repeat_and_restart_rebaselines_all_cars() {
        let mut state = snapshot();
        let mut notices = Announcements::default();
        let label = |slot| format!("Driver {slot}");
        notices.observe(&state, Some(0), label);
        // A jump is not announced while airborne; wait for the settled award.
        state.frame = 1;
        state.cars[0].physics.trcnt = 1;
        state.cars[0].physics.travzy = 360.0;
        notices.observe(&state, Some(0), label);
        assert!(notices.trick.is_none());
        state.frame = 2;
        state.cars[0].physics.trcnt = 10;
        state.cars[0].physics.dest = true; // Local wasting uses the existing result overlay.
        for car in state.cars.iter_mut().skip(1) {
            car.physics.dest = true;
        }
        notices.observe(&state, Some(0), label);
        assert!(notices.trick.is_none());
        assert_eq!(notices.wasted.len(), 3);
        assert_eq!(notices.wasted[0].text, "Driver 1 has been wasted!");
        notices.elapse(1.0);
        notices.observe(&state, Some(0), label);
        state.frame = 1; // Older replay must not refresh timers or emit messages.
        notices.observe(&state, Some(0), label);
        assert_eq!(notices.wasted.len(), 3);
        assert_eq!(notices.wasted[0].remaining, 3.0);
        state.frame = 3;
        state.race.restart.round += 1;
        for car in &mut state.cars {
            car.physics.dest = false;
            car.physics.trcnt = 0;
        }
        notices.observe(&state, Some(0), label);
        assert!(notices.wasted.is_empty());
        state.frame = 4;
        state.cars[0].physics.trcnt = 10;
        notices.observe(&state, Some(0), label);
        assert_eq!(notices.trick.as_ref().unwrap().text, "Forward loop");
        notices.elapse(4.1);
        assert!(notices.trick.is_none());
        assert!(notices.wasted.is_empty());
    }

    #[test]
    fn recovery_hint_does_not_advertise_a_held_latched_direction() {
        use nfm_sim::input::Input;
        let mut car = snapshot().cars.remove(0);
        car.physics.mtouch = false;
        car.physics.wtouch = false;
        car.physics.loop_state = -1;
        car.body.y = 90.0;
        car.physics.pu = true;
        let up = Input::from_bits(Input::UP).unwrap();
        assert_eq!(air_control_prompt(&car, up), None);
        car.physics.lcomp = 5.0;
        assert_eq!(
            air_control_prompt(&car, up),
            None,
            "unrelated inertia does not unlock Up"
        );
        car.physics.lcomp = 0.0;
        let fly = Input::from_bits(Input::UP | Input::DOWN).unwrap();
        car.physics.pu = false;
        assert_eq!(
            air_control_prompt(&car, fly),
            None,
            "recovery cannot translate with balanced pitch"
        );
        car.physics.pu = true;
        assert_eq!(air_control_prompt(&car, Input::NEUTRAL), Some("Recovery"));
        car.physics.pu = false;
        assert_eq!(air_control_prompt(&car, up), Some("Recovery"));
    }

    #[test]
    fn recovery_hint_appears_only_above_the_recovery_rotation_threshold() {
        let mut car = snapshot().cars.remove(0);
        car.physics.mtouch = false;
        car.physics.wtouch = false;
        car.physics.loop_state = 0;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            Some("Airborne")
        );
        car.physics.loop_state = 2;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.loop_state = -1;
        car.body.y = 100.0;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.body.y = 99.0;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            Some("Recovery")
        );
        car.physics.pu = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            Some("Recovery")
        );
        car.physics.wtouch = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.wtouch = false;
        car.physics.mtouch = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.mtouch = false;
        car.physics.dest = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
    }

    #[test]
    fn trick_hint_follows_takeoff_button_release_and_touchdown() {
        let mut car = snapshot().cars.remove(0);
        car.physics.loop_state = 0;
        car.physics.mtouch = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.mtouch = false;
        car.physics.wtouch = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.wtouch = false;
        car.physics.pushed = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.pushed = false;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            Some("Airborne")
        );
        // Normal flight has no recovery-height gate.
        car.body.y = 101.0;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            Some("Airborne")
        );
        for state in [1, 2] {
            car.physics.loop_state = state;
            assert_eq!(
                air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
                None
            );
        }
        car.physics.wtouch = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
        car.physics.wtouch = false;
        car.physics.dest = true;
        assert_eq!(
            air_control_prompt(&car, nfm_sim::input::Input::NEUTRAL),
            None
        );
    }

    #[test]
    fn low_power_prompt_requires_a_live_grounded_car_below_java_threshold() {
        let mut car = snapshot().cars.remove(0).physics;
        car.mtouch = true;
        car.power = 45.0;
        assert!(!low_power_prompt(&car));
        car.power = 44.9;
        assert!(low_power_prompt(&car));
        car.mtouch = false;
        assert!(!low_power_prompt(&car));
        car.mtouch = true;
        car.capcnt = 1;
        assert!(!low_power_prompt(&car));
        car.capcnt = 0;
        car.dest = true;
        assert!(!low_power_prompt(&car));
    }
}

#[cfg(test)]
mod attribution_tests {
    use super::*;
    use nfm_sim::{
        definition::RaceDefinition,
        race::{PlayerId, Simulation},
        roster::PlayerCount,
    };

    #[test]
    fn wasting_uses_confirmed_credit_and_spectators_never_claim_a_kill() {
        for (local, credit, expected) in [
            (Some(0), Some(PlayerId(0)), "You wasted Tornado Shark!"),
            (Some(0), Some(PlayerId(1)), "Tornado Shark has been wasted!"),
            (Some(0), None, "Tornado Shark has been wasted!"),
            (None, Some(PlayerId(0)), "Tornado Shark has been wasted!"),
        ] {
            let mut state = Simulation::from_definition(&RaceDefinition::practice(
                PlayerCount::new(3).unwrap(),
            ))
            .snapshot();
            let mut notices = Announcements::default();
            notices.observe(&state, local, |_| "Tornado Shark".into());
            state.frame += 1;
            state.cars[2].physics.dest = true;
            state.cars[2].progress.wasted_by = credit;
            notices.observe(&state, local, |_| "Tornado Shark".into());
            assert_eq!(notices.wasted.back().unwrap().text, expected);
            if local.is_none() {
                state.frame += 1;
                state.cars[0].physics.dest = true;
                notices.observe(&state, local, |_| "Tornado Shark".into());
                assert_eq!(
                    notices.wasted.len(),
                    2,
                    "spectators also see slot zero wasted"
                );
            }
        }
    }
}
