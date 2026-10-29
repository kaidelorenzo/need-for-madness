//! Disposable tire animation. Solver wheel velocities describe contact-point
//! translation, not tire RPM: use their rolling component while supported and
//! coast at the last spin rate in flight. Never feed this state into physics.
use super::{CarVisual, LEGACY_SCALE, rotation};
use crate::race::Race;
use bevy::prelude::*;
use nfm_sim::race::{CarSnapshot, LEGACY_UPDATES_PER_SECOND, PlayerId};

#[derive(Component)]
pub(crate) struct WheelVisual {
    pub(super) car: PlayerId,
    pub(super) index: usize,
    pub(super) steering: bool,
    pub(super) radius: f32,
    pub(super) roll: f32,
    pub(super) angular_speed: f32,
}

impl WheelVisual {
    fn advance(
        &mut self,
        old: &CarSnapshot,
        new: &CarSnapshot,
        alpha: f32,
        dt: f32,
        experimental: bool,
    ) {
        let before = self
            .rolling_speed(old, experimental)
            .unwrap_or(self.angular_speed);
        let after = self.rolling_speed(new, experimental).unwrap_or(before);
        self.angular_speed = before + (after - before) * alpha;
        self.roll = (self.roll + self.angular_speed * dt).rem_euclid(std::f32::consts::TAU);
    }

    fn rolling_speed(&self, car: &CarSnapshot, experimental: bool) -> Option<f32> {
        if !car.physics.wtouch || car.physics.capsized {
            return None;
        }
        let physics = &car.physics;
        let velocity = Vec3::from_array(nfm_sim::world::velocity(
            physics.wheel_motion_velocity(self.index, experimental),
        )) * LEGACY_SCALE
            * LEGACY_UPDATES_PER_SECOND;
        let steering = if self.steering { car.body.wxz } else { 0.0 };
        let forward = rotation(car) * Quat::from_rotation_y(steering.to_radians()) * Vec3::NEG_Z;
        Some(-velocity.dot(forward) / self.radius)
    }
}

pub(super) fn animate(
    race: Res<Race>,
    time: Res<Time>,
    fixed: Res<Time<Fixed>>,
    mut wheels: Query<(&mut WheelVisual, &mut Transform), Without<CarVisual>>,
) {
    let alpha = race.interpolation(fixed.overstep_fraction());
    for (mut wheel, mut transform) in &mut wheels {
        let id = usize::from(wheel.car.0);
        let Some(new) = race.current.cars.get(id) else {
            continue;
        };
        let old = race.previous.cars.get(id).unwrap_or(new);
        wheel.advance(
            old,
            new,
            alpha,
            time.delta_secs(),
            race.definition.experimental_scaling(),
        );
        let steering = old.body.wxz + (new.body.wxz - old.body.wxz) * alpha;
        transform.rotation = wheel_rotation(steering, wheel.roll, wheel.steering);
    }
}

pub(super) fn wheel_rotation(steering_degrees: f32, roll_radians: f32, steering: bool) -> Quat {
    let steering = if steering {
        Quat::from_rotation_y(steering_degrees.to_radians())
    } else {
        Quat::IDENTITY
    };
    steering
        * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        * Quat::from_rotation_y(roll_radians)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    fn car() -> CarSnapshot {
        let definition = RaceDefinition::practice(PlayerCount::default());
        let mut car = Simulation::from_definition(&definition).snapshot().cars[0].clone();
        car.body.xz = 0.0;
        car.body.zy = 0.0;
        car.body.xy = 0.0;
        car.physics.wtouch = true;
        car.physics.capsized = false;
        car
    }

    fn wheel(index: usize, steering: bool) -> WheelVisual {
        WheelVisual {
            car: PlayerId(0),
            index,
            steering,
            radius: 0.5,
            roll: 0.0,
            angular_speed: 0.0,
        }
    }

    #[test]
    fn wheel_spin_follows_signed_contact_velocity_not_driving_speed_or_power() {
        let mut car = car();
        car.physics.speed = 300.0;
        car.physics.power = 98.0;
        let tire = wheel(0, false);
        assert_eq!(tire.rolling_speed(&car, false), Some(0.0));
        car.physics.scz[0] = 100.0;
        let forward = tire.rolling_speed(&car, false).unwrap();
        assert!((forward + LEGACY_UPDATES_PER_SECOND / tire.radius).abs() < 1e-5);
        car.physics.speed = 0.0;
        car.physics.power = 0.0;
        assert_eq!(tire.rolling_speed(&car, false), Some(forward));
        car.physics.scz[0] = -100.0;
        assert_eq!(tire.rolling_speed(&car, false), Some(-forward));
        assert_eq!(wheel(1, false).rolling_speed(&car, false), Some(0.0));
    }

    #[test]
    fn stored_gravity_offset_does_not_spin_stationary_tilted_wheels() {
        let mut car = car();
        car.body.zy = 45.0;
        for index in 0..4 {
            assert_eq!(wheel(index, index < 2).rolling_speed(&car, true), Some(0.0));
        }
    }

    #[test]
    fn sideways_sliding_does_not_spin_straight_wheels_but_steered_wheels_roll() {
        let mut car = car();
        car.physics.scx = [-100.0; 4];
        car.body.wxz = 90.0;
        assert_eq!(wheel(0, false).rolling_speed(&car, false), Some(0.0));
        let steered = wheel(0, true).rolling_speed(&car, false).unwrap();
        assert!((steered + LEGACY_UPDATES_PER_SECOND / 0.5).abs() < 1e-5);
        // Rotating the whole car and its velocity together preserves tire RPM.
        car.body.xz = 90.0;
        car.body.wxz = 0.0;
        assert!((wheel(0, false).rolling_speed(&car, false).unwrap() - steered).abs() < 1e-5);
    }

    #[test]
    fn grounded_spin_interpolates_velocity_between_simulation_ticks() {
        let old = car();
        let mut new = old.clone();
        new.physics.scz = [100.0; 4];
        let mut tire = wheel(0, false);
        tire.advance(&old, &new, 0.25, 0.01, false);
        let expected = -LEGACY_UPDATES_PER_SECOND / tire.radius * 0.25;
        assert!((tire.angular_speed - expected).abs() < 1e-5);
        assert!((tire.roll - (expected * 0.01).rem_euclid(std::f32::consts::TAU)).abs() < 1e-5);
    }

    #[test]
    fn takeoff_retains_spin_despite_airborne_motion_and_render_rate() {
        let mut ground = car();
        ground.physics.scz = [100.0; 4];
        let mut air = ground.clone();
        air.physics.wtouch = false;
        air.physics.scz = [-200.0; 4];
        air.body.zy = 180.0;
        let mut final_angles = Vec::new();
        for frames in [30_u16, 60, 120, 240] {
            let mut tire = wheel(0, false);
            tire.advance(&ground, &air, 0.5, 0.0, false);
            let takeoff_speed = tire.angular_speed;
            for _ in 0..frames {
                tire.advance(&air, &air, 0.5, 1.0 / f32::from(frames), false);
            }
            assert_eq!(tire.angular_speed, takeoff_speed);
            final_angles.push(tire.roll);
            let before_pause = tire.roll;
            tire.advance(&air, &air, 0.5, 0.0, false);
            assert_eq!(tire.roll, before_pause);
        }
        for angle in final_angles {
            assert!(
                (angle - (-LEGACY_UPDATES_PER_SECOND / 0.5).rem_euclid(std::f32::consts::TAU))
                    .abs()
                    < 0.0001
            );
        }
    }
}
