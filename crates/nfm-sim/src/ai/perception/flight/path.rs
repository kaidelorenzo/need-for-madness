//! Fixed-pose ballistic motion with a bounded direct-input hold. The same curve
//! serves landing, interception and obstacle checks; it never advances physics.
use crate::{race::Track, world};

pub(in crate::ai) struct Trajectory {
    origin: [f32; 3],
    velocity: [f32; 3],
    shift: [f32; 3],
    hold: f32,
}
impl Trajectory {
    pub fn new(origin: [f32; 3], velocity: [f32; 3], shift: [f32; 3], hold: f32) -> Self {
        Self {
            origin,
            velocity,
            shift,
            hold,
        }
    }
    pub fn at(&self, seconds: f32) -> [f32; 3] {
        let time = seconds * crate::race::LEGACY_UPDATES_PER_SECOND;
        let held = seconds.min(self.hold.max(0.0)) * crate::race::LEGACY_UPDATES_PER_SECOND;
        std::array::from_fn(|axis| {
            self.origin[axis] + self.velocity[axis] * time
                - if axis == 1 { 3.5 * time * time } else { 0.0 }
                + self.shift[axis] * held
        })
    }
    /// Horizontal plane crossings, before/after input release. The horizontal
    /// motion is linear on each segment; no timestep samples can miss a gate.
    pub fn crossings(
        &self,
        point: [f32; 3],
        normal: [f32; 3],
        seconds: f32,
    ) -> [Option<[f32; 3]>; 2] {
        let split = self.hold.clamp(0.0, seconds);
        [(0.0, split, self.shift), (split, seconds, [0.0; 3])].map(|(start, end, shift)| {
            if end <= start {
                return None;
            }
            let position = self.at(start);
            let distance: f32 = [0, 2]
                .into_iter()
                .map(|axis| (position[axis] - point[axis]) * normal[axis])
                .sum();
            let speed: f32 = [0, 2]
                .into_iter()
                .map(|axis| (self.velocity[axis] + shift[axis]) * normal[axis])
                .sum::<f32>()
                * crate::race::LEGACY_UPDATES_PER_SECOND;
            if speed.abs() <= f32::EPSILON {
                return None;
            }
            let time = start - distance / speed;
            (time >= start && time <= end).then(|| self.at(time))
        })
    }
    /// Analytic intersection: horizontal slab interval, then the complete
    /// concave vertical range over that interval. Split at input release.
    /// Endpoint-only or coarse sample checks can miss a thin wall or an apex.
    pub fn is_clear(&self, track: &Track, seconds: f32, margin: f32) -> bool {
        let split = self.hold.clamp(0.0, seconds);
        for (start, end, shift) in [(0.0, split, self.shift), (split, seconds, [0.0; 3])] {
            if end <= start {
                continue;
            }
            let origin = self.at(start).map(f64::from);
            let elapsed = f64::from(start * crate::race::LEGACY_UPDATES_PER_SECOND);
            let duration = f64::from((end - start) * crate::race::LEGACY_UPDATES_PER_SECOND);
            let velocity = std::array::from_fn::<_, 3, _>(|axis| {
                f64::from(self.velocity[axis] + shift[axis])
                    - if axis == 1 { 7.0 * elapsed } else { 0.0 }
            });
            for wall in &track.trackers {
                if !super::super::terrain::approaches_wall(
                    wall,
                    origin,
                    velocity,
                    f64::from(margin),
                ) {
                    continue;
                }
                let center = world::position([wall.x, wall.y, wall.z]).map(f64::from);
                let extent =
                    [wall.radx, wall.rady, wall.radz].map(|v| f64::from(v) + f64::from(margin));
                let (mut enter, mut exit) = (0.0_f64, duration);
                for axis in [0, 2] {
                    let relative = origin[axis] - center[axis];
                    if velocity[axis].abs() <= f64::EPSILON {
                        if relative.abs() > extent[axis] {
                            exit = -1.0;
                            break;
                        }
                    } else {
                        let a = (-extent[axis] - relative) / velocity[axis];
                        let b = (extent[axis] - relative) / velocity[axis];
                        enter = enter.max(a.min(b));
                        exit = exit.min(a.max(b));
                    }
                }
                if enter > exit {
                    continue;
                }
                let height = |t: f64| origin[1] + velocity[1] * t - 3.5 * t * t;
                let low = height(enter).min(height(exit));
                let high = height((velocity[1] / 7.0).clamp(enter, exit));
                if low <= center[1] + extent[1] && high >= center[1] - extent[1] {
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{legacy_physics::Tracker, race::LEGACY_UPDATES_PER_SECOND};
    fn track(z: i32, center_y: i32, height: i32) -> Track {
        Track {
            trackers: vec![Tracker {
                source_object: None,
                x: 0,
                y: 250 - center_y,
                z,
                radx: 500,
                rady: height,
                radz: 1,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            ..Track::default()
        }
    }
    #[test]
    fn plane_crossings_include_input_release_and_changes_of_direction() {
        let clock = LEGACY_UPDATES_PER_SECOND;
        let path = Trajectory::new(
            [0.0, 500.0, 0.0],
            [0.0, 0.0, -100.0],
            [0.0, 0.0, 200.0],
            2.0 / clock,
        );
        let hits = path.crossings([0.0, 0.0, 100.0], [0.0, 0.0, 1.0], 5.0 / clock);
        let first = hits[0].unwrap();
        let second = hits[1].unwrap();
        assert!((first[1] - 496.5).abs() < 0.001);
        assert!((second[1] - 468.5).abs() < 0.001);
        for hit in [first, second] {
            assert!((hit[2] - 100.0).abs() < 0.001);
        }
        let parallel = path.crossings([200.0, 0.0, 0.0], [1.0, 0.0, 0.0], 5.0 / clock);
        assert!(parallel.into_iter().all(|hit| hit.is_none()));
    }

    #[test]
    fn complete_arc_detects_thin_wall_and_apex_contacts() {
        let path = Trajectory::new([0., 400., 0.], [0., 0., -100.], [0.; 3], 0.0);
        assert!(!path.is_clear(&track(500, 313, 1), 10.0 / LEGACY_UPDATES_PER_SECOND, 0.0));
        let arc = Trajectory::new([0.; 3], [0., 70., -100.], [0.; 3], 0.0);
        assert!(!arc.is_clear(&track(1000, 350, 5), 20.0 / LEGACY_UPDATES_PER_SECOND, 0.0));
    }
    #[test]
    fn wall_clearance_uses_height_at_crossing_and_input_release() {
        let path = Trajectory::new([0., 400., 0.], [0., 0., -100.], [0.; 3], 0.0);
        assert!(path.is_clear(&track(500, 150, 150), 10.0 / LEGACY_UPDATES_PER_SECOND, 0.0));
        assert!(!path.is_clear(&track(800, 150, 150), 10.0 / LEGACY_UPDATES_PER_SECOND, 0.0));
        let held = Trajectory::new(
            [0., 250., 0.],
            [0., 0., -100.],
            [0., 40., 0.],
            2.0 / LEGACY_UPDATES_PER_SECOND,
        );
        assert!(!held.is_clear(&track(1000, -25, 25), 15.0 / LEGACY_UPDATES_PER_SECOND, 0.0));
    }
}
