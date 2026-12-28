//! Local camera input and disposable view state; no camera data enters rollback.
//! Java behavior references (functional guidance, not a source port):
//! [controls](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L3585),
//! [follow](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L618),
//! [around/watch](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L270).
mod look;
use super::{camera_shake::ImpactShake, interpolated_position};
use crate::race::Race;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use nfm_config::CameraView;
use nfm_sim::race::{LEGACY_UPDATES_PER_SECOND, PlayerId};

const DEFAULT_VERTICAL_FOV: f32 = 75.0_f32.to_radians();
const FOLLOW_DISTANCE: f32 = 8.0;
const FOLLOW_HEIGHT: f32 = 2.5;
const FOLLOW_PITCH_DEGREES: f32 = 10.0;
const TRANSITION_SECONDS: f32 = 0.3;

#[derive(Resource, Default)]
pub(crate) struct CameraSettings {
    pub view: CameraView,
    pub spectated_player: Option<PlayerId>,
    round: Option<u32>,
}

pub(super) fn vertical_fov(scale_factor: f32) -> f32 {
    // Sublinear DPI response keeps high-scale displays from tightly
    // cropping the track while still enlarging gameplay with system scaling.
    2.0 * ((DEFAULT_VERTICAL_FOV / 2.0).tan() / scale_factor.sqrt()).atan()
}

impl CameraSettings {
    pub(crate) fn new(view: CameraView) -> Self {
        Self { view, ..default() }
    }
    pub(super) fn label(&self) -> &'static str {
        match self.view {
            CameraView::Chase => "Chase",
            CameraView::Orbit => "Orbit",
            CameraView::Trackside => "Trackside",
        }
    }
}

/// Apply OS scaling before Bevy computes this frame's projection and UI positions.
/// Keep camera distance/pose unchanged: scaling is optical, local to presentation.
pub(super) fn scale_projection(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut projections: Query<&mut Projection, With<RaceCamera>>,
) {
    let scale_factor = windows.single().map_or(1.0, Window::scale_factor);
    let fov = vertical_fov(scale_factor);
    for mut projection in &mut projections {
        if let Projection::Perspective(current) = &*projection
            && current.fov.to_bits() != fov.to_bits()
        {
            *projection = Projection::Perspective(PerspectiveProjection {
                fov,
                ..current.clone()
            });
        }
    }
}
#[derive(Resource, Default)]
pub(super) struct LookInput(f32);

pub(super) fn controls(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<crate::input::ControllerInput>,
    race: Option<Res<Race>>,
    mut settings: ResMut<CameraSettings>,
    mut look: ResMut<LookInput>,
    ui: Res<crate::race::RaceUi>,
) {
    if ui.is_open() {
        look.0 = 0.0;
        return;
    }
    let round = race.as_ref().map(|race| race.current.race.restart.round);
    let wasted = race
        .as_ref()
        .is_some_and(|race| race.local_wasted() || race.is_spectator());
    if round != settings.round || !wasted {
        settings.spectated_player = None;
        settings.round = round;
    }
    if let Some(race) = race.as_ref().filter(|_| wasted)
        && (crate::input::tab_just_pressed(&keys)
            || controller.just_pressed_action(crate::input::PromptAction::Navigation))
    {
        let local = race.mode.player().unwrap_or(0);
        let next = (race.viewed_player(settings.spectated_player) + 1) % race.current.cars.len();
        settings.spectated_player = (next != local).then_some(race.current.cars[next].id);
    }
    if keys.just_pressed(KeyCode::KeyV)
        || controller.just_pressed_action(crate::input::PromptAction::Camera)
    {
        settings.view = match settings.view {
            CameraView::Chase => CameraView::Orbit,
            CameraView::Orbit => CameraView::Trackside,
            CameraView::Trackside => CameraView::Chase,
        };
    }
    look.0 = match (
        keys.pressed(KeyCode::KeyZ)
            || controller.pressed_action(crate::input::PromptAction::LookLeft),
        keys.pressed(KeyCode::KeyX)
            || controller.pressed_action(crate::input::PromptAction::LookRight),
    ) {
        (true, false) => 1.0,
        (false, true) => -1.0,
        _ => 0.0,
    };
}
struct Subject {
    key: (PlayerId, u32),
    position: Vec3,
    heading: f32,
    initial_heading: f32,
    motion_weight: f32,
}

fn horizontal_speed(car: &nfm_sim::race::CarSnapshot) -> f32 {
    let [x, _, z] = car.physics.motion_velocity();
    x.hypot(z) * super::LEGACY_SCALE * LEGACY_UPDATES_PER_SECOND
}

const MIN_CHASE_SPEED: f32 = 0.6;

fn motion_weight(speed: f32) -> f32 {
    // Wheel contact impulses can dominate the travel heading at a crawl.
    (speed - MIN_CHASE_SPEED).clamp(0.0, 1.0)
}
#[derive(Default)]
enum ViewState {
    #[default]
    Chase,
    Orbit {
        angle: f32,
        height_phase: f32,
    },
    Trackside {
        position: Vec3,
    },
}
impl ViewState {
    fn new(view: CameraView, subject: &Subject) -> Self {
        match view {
            CameraView::Chase => Self::Chase,
            CameraView::Orbit => Self::Orbit {
                angle: subject.initial_heading,
                height_phase: 0.0,
            },
            CameraView::Trackside => Self::Trackside {
                position: trackside_position(subject),
            },
        }
    }
    fn mode(&self) -> CameraView {
        match self {
            Self::Chase => CameraView::Chase,
            Self::Orbit { .. } => CameraView::Orbit,
            Self::Trackside { .. } => CameraView::Trackside,
        }
    }
    fn pose(&mut self, subject: &Subject, yaw: f32, look: f32, dt: f32) -> Transform {
        match self {
            Self::Chase => follow_transform(subject.position, yaw + look),
            Self::Orbit {
                angle,
                height_phase,
            } => {
                // Java's 2 degrees per update becomes angular velocity; height is
                // a gentle bounded oscillation rather than mutable frame counters.
                *angle = (*angle + 2.0_f32.to_radians() * LEGACY_UPDATES_PER_SECOND * dt)
                    .rem_euclid(std::f32::consts::TAU);
                *height_phase = (*height_phase + std::f32::consts::TAU / 40.0 * dt)
                    .rem_euclid(std::f32::consts::TAU);
                let height = 5.0 + 4.0 * height_phase.sin();
                let radius = (5.0 + height).max(10.0);
                let offset = Quat::from_rotation_y(*angle) * Vec3::Z * radius + Vec3::Y * height;
                Transform::from_translation(subject.position + offset)
                    .looking_at(subject.position + Vec3::Y * 0.5, Vec3::Y)
            }
            Self::Trackside { position } => {
                // Watch from a fixed point until the car is 60 metres away, then
                // cut ahead. A fixed height avoids borrowing simulation randomness.
                if position.distance_squared(subject.position) > 60.0 * 60.0 {
                    *position = trackside_position(subject);
                }
                Transform::from_translation(*position)
                    .looking_at(subject.position + Vec3::Y * 0.8, Vec3::Y)
            }
        }
    }
}
fn trackside_position(subject: &Subject) -> Vec3 {
    let heading = Quat::from_rotation_y(subject.heading);
    subject.position + heading * Vec3::new(4.0, 8.5, -50.0)
}
struct Transition {
    from: Transform,
    elapsed: f32,
}
#[derive(Component, Default)]
pub(crate) struct RaceCamera {
    subject: Option<(PlayerId, u32)>,
    yaw: f32,
    look: look::Motion,
    view: ViewState,
    base: Option<Transform>,
    transition: Option<Transition>,
}
impl RaceCamera {
    fn pose(&mut self, subject: Subject, mode: CameraView, look: f32, dt: f32) -> Transform {
        if self.subject == Some(subject.key) {
            self.yaw = follow_motion_yaw(self.yaw, subject.heading, dt * subject.motion_weight);
            if self.view.mode() != mode {
                self.view = ViewState::new(mode, &subject);
                self.look = look::Motion::default();
                self.transition = self.base.map(|from| Transition { from, elapsed: 0.0 });
            }
        } else {
            *self = Self {
                subject: Some(subject.key),
                yaw: subject.initial_heading,
                view: ViewState::new(mode, &subject),
                ..default()
            };
        }
        let input = if mode == CameraView::Chase { look } else { 0.0 };
        let angle = self.look.advance(input, dt);
        let mut pose = self.view.pose(&subject, self.yaw, angle, dt);
        if let Some(transition) = &mut self.transition {
            transition.elapsed += dt;
            let t = (transition.elapsed / TRANSITION_SECONDS).clamp(0.0, 1.0);
            let weight = t * t * (3.0 - 2.0 * t);
            pose.translation = transition.from.translation.lerp(pose.translation, weight);
            pose.rotation = transition.from.rotation.slerp(pose.rotation, weight);
            if transition.elapsed >= TRANSITION_SECONDS {
                self.transition = None;
            }
        }
        self.base = Some(pose);
        pose
    }
}
pub(super) fn update(
    race: Res<Race>,
    time: Res<Time>,
    settings: Res<CameraSettings>,
    look: Res<LookInput>,
    mut cameras: Query<(&mut Transform, &mut RaceCamera, &mut ImpactShake)>,
) {
    let id = race.viewed_player(settings.spectated_player);
    let Some(current) = race.current.cars.get(id) else {
        return;
    };
    let previous = race.previous.cars.get(id).unwrap_or(current);
    let alpha = race.interpolation();
    let dt = time.delta_secs().clamp(0.0, 0.1);
    let motion_weight = motion_weight(horizontal_speed(current));
    let heading = current.physics.mxz.to_radians();
    let heading = if horizontal_speed(previous) > MIN_CHASE_SPEED {
        lerp_angle(previous.physics.mxz.to_radians(), heading, alpha)
    } else {
        heading
    };
    for (mut camera, mut rig, mut shake) in &mut cameras {
        let subject = Subject {
            key: (current.id, race.current.race.restart.round),
            position: interpolated_position(previous, current, alpha),
            heading,
            initial_heading: lerp_angle(
                current.continuous_world_angles()[0].to_radians(),
                current.world_motion_yaw().to_radians(),
                motion_weight,
            ),
            motion_weight,
        };
        if rig.subject != Some(subject.key) {
            *shake = ImpactShake::default();
        }
        *camera = rig.pose(subject, settings.view, look.0, dt);
        shake.apply(
            &mut camera,
            current.id,
            current.physics.damage_magnitude(),
            dt,
        );
    }
}
fn lerp_angle(from: f32, to: f32, amount: f32) -> f32 {
    let difference =
        (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    from + difference * amount
}

fn follow_motion_yaw(from: f32, to: f32, delta_seconds: f32) -> f32 {
    let difference =
        (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    let legacy_steps = delta_seconds.clamp(0.0, 0.1) * nfm_sim::race::LEGACY_UPDATES_PER_SECOND;
    let change = if difference.abs() < 30.0_f32.to_radians() {
        difference * (1.0 - 0.75_f32.powf(legacy_steps))
    } else {
        difference.signum() * (10.0_f32.to_radians() * legacy_steps).min(difference.abs())
    };
    from + change
}

pub(crate) fn follow_transform(target: Vec3, yaw: f32) -> Transform {
    let forward = Quat::from_rotation_y(yaw) * -Vec3::Z;
    Transform::from_translation(target + Vec3::Y * FOLLOW_HEIGHT - forward * FOLLOW_DISTANCE)
        .with_rotation(
            Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-FOLLOW_PITCH_DEGREES.to_radians()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn subject(position: Vec3) -> Subject {
        Subject {
            key: (PlayerId(0), 0),
            position,
            heading: 0.0,
            initial_heading: 0.0,
            motion_weight: 1.0,
        }
    }

    #[test]
    fn stopping_holds_chase_heading_until_motion_resumes() {
        let mut camera = RaceCamera::default();
        let mut moving = subject(Vec3::ZERO);
        moving.initial_heading = 90_f32.to_radians();
        moving.heading = moving.initial_heading;
        camera.pose(moving, CameraView::Chase, 0.0, 0.01);
        let heading = camera.yaw;
        for frame in 0..240 {
            let mut stopped = subject(Vec3::ZERO);
            stopped.heading = if frame % 2 == 0 { 0.0 } else { -1.0 };
            stopped.motion_weight = motion_weight(0.3);
            camera.pose(stopped, CameraView::Chase, 0.0, 1.0 / 120.0);
        }
        assert_eq!(camera.yaw, heading);
        camera.pose(subject(Vec3::ZERO), CameraView::Chase, 0.0, 0.1);
        assert!(camera.yaw < heading);
    }

    #[test]
    fn held_look_is_symmetric_returns_forward_and_is_independent_of_render_rate() {
        let mut baseline: Option<f32> = None;
        for hz in [30_u16, 60, 120, 144, 240] {
            let dt = 1.0 / f32::from(hz);
            let mut left = RaceCamera::default();
            let mut right = RaceCamera::default();
            for _ in 0..hz / 2 {
                left.pose(subject(Vec3::ZERO), CameraView::Chase, 1.0, dt);
                right.pose(subject(Vec3::ZERO), CameraView::Chase, -1.0, dt);
            }
            assert!(
                left.look.radians() > 55.0_f32.to_radians()
                    && left.look.radians() < 75.0_f32.to_radians()
            );
            assert!((left.look.radians() + right.look.radians()).abs() < 0.0001);
            if let Some(angle) = baseline {
                assert!((left.look.radians() - angle).abs() < 0.0001);
            } else {
                baseline = Some(left.look.radians());
            }
            for _ in 0..hz * 2 {
                left.pose(subject(Vec3::ZERO), CameraView::Chase, 0.0, dt);
            }
            assert_eq!(left.look.radians(), 0.0);
            let expected = follow_transform(Vec3::ZERO, 0.0);
            assert!(
                left.base
                    .unwrap()
                    .translation
                    .distance(expected.translation)
                    < 0.0001
            );
        }
    }

    #[test]
    fn orbit_covers_equal_angles_and_heights_over_equal_elapsed_time() {
        let mut reference: Option<Transform> = None;
        for hz in [30_u16, 60, 144, 240] {
            let mut rig = RaceCamera::default();
            let dt = 1.0 / f32::from(hz);
            for _ in 0..hz * 2 {
                rig.pose(subject(Vec3::ZERO), CameraView::Orbit, 0.0, dt);
            }
            let actual = rig.base.unwrap();
            assert!(actual.translation.y > 5.0 && actual.translation.y < 9.0);
            if let Some(reference) = reference {
                assert!(actual.translation.distance(reference.translation) < 0.002);
                assert!(actual.rotation.angle_between(reference.rotation) < 0.002);
            } else {
                reference = Some(actual);
            }
        }
    }

    #[test]
    fn trackside_stays_in_world_space_until_the_car_leaves_its_range() {
        let mut rig = RaceCamera::default();
        let first = rig.pose(subject(Vec3::ZERO), CameraView::Trackside, 0.0, 0.0);
        let passed = rig.pose(subject(Vec3::NEG_Z * 40.0), CameraView::Trackside, 0.0, 0.0);
        assert_eq!(first.translation, passed.translation);
        assert!(first.rotation.angle_between(passed.rotation) > 0.1);
        let cut = rig.pose(
            subject(Vec3::NEG_Z * 120.0),
            CameraView::Trackside,
            0.0,
            0.0,
        );
        assert!(cut.translation.distance(first.translation) > 100.0);
        assert!(cut.translation.distance(Vec3::NEG_Z * 120.0) < 60.0);
    }

    #[test]
    fn changing_view_blends_but_spectating_or_restarting_snaps_to_the_new_subject() {
        let mut rig = RaceCamera::default();
        let initial = rig.pose(subject(Vec3::ZERO), CameraView::Chase, 0.0, 0.0);
        let switched = rig.pose(subject(Vec3::ZERO), CameraView::Orbit, 0.0, 0.0);
        assert_eq!(initial, switched);
        for _ in 0..4 {
            rig.pose(subject(Vec3::ZERO), CameraView::Orbit, 0.0, 0.1);
        }
        assert!(rig.transition.is_none());
        for key in [(PlayerId(1), 0), (PlayerId(1), 1)] {
            let mut next = subject(Vec3::X * 1000.0);
            next.key = key;
            let pose = rig.pose(next, CameraView::Trackside, 0.0, 0.0);
            assert!(pose.translation.distance(Vec3::X * 1000.0) < 60.0);
            assert!(rig.transition.is_none());
            assert_eq!(rig.look.radians(), 0.0);
            assert!(pose.rotation.is_finite());
        }
    }

    #[test]
    fn local_controls_cycle_views_and_opposing_look_keys_cancel() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<CameraSettings>()
            .init_resource::<LookInput>()
            .init_resource::<crate::input::ControllerInput>()
            .init_resource::<crate::race::RaceUi>()
            .add_systems(Update, controls);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyZ);
            keys.press(KeyCode::KeyX);
        }
        app.update();
        assert_eq!(app.world().resource::<LookInput>().0, 0.0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyX);
        app.update();
        assert_eq!(app.world().resource::<LookInput>().0, 1.0);
        for expected in [CameraView::Orbit, CameraView::Trackside, CameraView::Chase] {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset(KeyCode::KeyV);
            keys.press(KeyCode::KeyV);
            app.update();
            assert_eq!(app.world().resource::<CameraSettings>().view, expected);
        }
    }

    #[test]
    fn tab_after_wasting_cycles_every_car_and_resets_each_round() {
        use crate::race::{Mode, StartSequence};
        use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
        use std::sync::Arc;
        let definition = Arc::new(RaceDefinition::practice(PlayerCount::new(3).unwrap()));
        let simulation = Simulation::from_definition(&definition);
        let mut snapshot = simulation.snapshot();
        snapshot.race.standings = vec![PlayerId(2), PlayerId(1), PlayerId(0)];
        snapshot.cars[2].physics.dest = true;
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<CameraSettings>()
            .init_resource::<LookInput>()
            .init_resource::<crate::input::ControllerInput>()
            .init_resource::<crate::race::RaceUi>()
            .insert_resource(Race {
                mode: Mode::offline(simulation),
                previous: snapshot.clone(),
                current: snapshot,
                definition,
                start: StartSequence::Running,
                error: None,
            })
            .add_systems(Update, controls);
        let tab = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::Tab);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
        };
        let viewed = |app: &App| {
            app.world()
                .resource::<Race>()
                .viewed_player(app.world().resource::<CameraSettings>().spectated_player)
        };
        tab(&mut app);
        assert_eq!(
            viewed(&app),
            0,
            "Tab cannot select a car before being wasted"
        );
        app.world_mut().resource_mut::<Race>().current.cars[0]
            .physics
            .dest = true;
        app.update();
        assert_eq!(viewed(&app), 0, "a wreck stays at your car until Tab");
        for next in [1, 2, 0] {
            tab(&mut app);
            assert_eq!(viewed(&app), next, "cycle includes wrecks and your own car");
        }
        tab(&mut app);
        app.world_mut()
            .resource_mut::<Race>()
            .current
            .race
            .standings
            .swap(0, 1);
        app.update();
        assert_eq!(viewed(&app), 1, "standings do not change the selected car");
        app.world_mut().resource_mut::<Race>().current.cars[0]
            .physics
            .dest = false;
        app.update();
        app.world_mut().resource_mut::<Race>().current.cars[0]
            .physics
            .dest = true;
        app.update();
        assert_eq!(viewed(&app), 0, "a new wreck requires another Tab press");
        tab(&mut app);
        app.world_mut()
            .resource_mut::<Race>()
            .current
            .race
            .restart
            .round += 1;
        app.update();
        assert_eq!(viewed(&app), 0, "restart clears the selection");
    }

    #[test]
    fn chase_camera_queries_are_disjoint() {
        use bevy::{ecs::system::IntoSystem, prelude::*};
        let mut world = World::new();
        let mut system = IntoSystem::into_system(update);
        system.initialize(&mut world);
    }

    #[test]
    fn movement_heading_uses_the_original_response_over_elapsed_time() {
        let legacy_step = 1.0 / nfm_sim::race::LEGACY_UPDATES_PER_SECOND;
        let far = follow_motion_yaw(0.0, 90.0_f32.to_radians(), legacy_step);
        let near = follow_motion_yaw(0.0, 20.0_f32.to_radians(), legacy_step);
        assert!((far.to_degrees() - 10.0).abs() < 0.001);
        assert!((near.to_degrees() - 5.0).abs() < 0.001);
    }

    #[test]
    fn original_follow_pose_tracks_motion_heading_without_extra_lag() {
        use bevy::prelude::*;
        let target = Vec3::new(3.0, 2.0, 7.0);
        for yaw in [0.0, 90_f32.to_radians(), 179_f32.to_radians()] {
            let camera = follow_transform(target, yaw);
            let heading = Quat::from_rotation_y(yaw) * -Vec3::Z;
            let offset = camera.translation - target - Vec3::Y * FOLLOW_HEIGHT;
            assert!((offset.length() - FOLLOW_DISTANCE).abs() < 1e-5);
            assert!((offset.dot(heading) + FOLLOW_DISTANCE).abs() < 1e-5);

            let view = camera.rotation * -Vec3::Z;
            let horizontal_view = Vec3::new(view.x, 0.0, view.z).normalize();
            assert!(horizontal_view.dot(heading) > 0.999_99);
            assert!((view.y + FOLLOW_PITCH_DEGREES.to_radians().sin()).abs() < 1e-5);
        }
    }
}
