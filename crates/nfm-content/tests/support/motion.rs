//! Test-only motion alarms. Bounds describe visible glitches, not cross-Hz parity.
use nfm_sim::{
    input::Input,
    race::{CarSnapshot, LEGACY_UPDATES_PER_SECOND, Snapshot},
};
use std::collections::VecDeque;

#[derive(Clone, Debug)]
struct Sample {
    tick: u32,
    input: u8,
    position: [f64; 3],
    angles: [f32; 3],
    physical_angles: [f32; 2],
    rotation: [f64; 4],
    physical_rotation: [f64; 4],
    velocity: f64,
    support: (bool, bool),
    loop_state: i32,
    capsized: bool,
    capcnt: i32,
    repairs: u32,
    round: u32,
}
impl std::fmt::Display for Sample {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "tick={} input={:#04x} pos={:?} angles={:?} physical_pitch_roll={:?} speed={:.1} support={:?} loop={} capsized={} capcnt={} repairs={} round={}",
            self.tick,
            self.input,
            self.position,
            self.angles,
            self.physical_angles,
            self.velocity,
            self.support,
            self.loop_state,
            self.capsized,
            self.capcnt,
            self.repairs,
            self.round
        )
    }
}
impl Sample {
    fn new(snapshot: &Snapshot, car: &CarSnapshot, input: Input) -> Self {
        let velocity = (0..4)
            .map(|k| {
                let [x, y, z] =
                    [car.physics.scx[k], car.physics.scy[k], car.physics.scz[k]].map(f64::from);
                (x * x + y * y + z * z).sqrt()
            })
            .fold(0.0_f64, |max, value| {
                if max.is_finite() && value.is_finite() {
                    max.max(value)
                } else {
                    f64::NAN
                }
            });
        let angles = car.continuous_world_angles();
        Self {
            tick: snapshot.frame,
            input: input.bits(),
            position: car.continuous_world_position().map(f64::from),
            angles,
            physical_angles: [car.physics.pzy, car.physics.pxy],
            rotation: orientation(angles),
            physical_rotation: orientation([car.body.xz, car.physics.pzy, -car.physics.pxy]),
            velocity,
            support: (car.physics.wtouch, car.physics.mtouch),
            loop_state: car.physics.loop_state,
            capsized: car.physics.capsized,
            capcnt: car.physics.capcnt,
            repairs: car.progress.repair.repairs,
            round: snapshot.race.restart.round,
        }
    }
    fn finite(&self) -> bool {
        self.position.iter().all(|v| v.is_finite())
            && self.angles.iter().all(|v| v.is_finite())
            && self.physical_angles.iter().all(|v| v.is_finite())
            && self.velocity.is_finite()
    }
}

pub struct MotionTrace {
    hz: u32,
    history: VecDeque<Sample>,
}
impl std::fmt::Display for MotionTrace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for sample in &self.history {
            writeln!(f, "{sample}")?;
        }
        Ok(())
    }
}
impl MotionTrace {
    pub fn new(hz: u32) -> Self {
        Self {
            hz,
            history: VecDeque::new(),
        }
    }
    pub fn observe(
        &mut self,
        snapshot: &Snapshot,
        car: &CarSnapshot,
        input: Input,
    ) -> Result<(), String> {
        let sample = Sample::new(snapshot, car, input);
        while self
            .history
            .front()
            .is_some_and(|old| sample.tick.saturating_sub(old.tick) > self.hz / 8)
        {
            self.history.pop_front();
        }
        let problem = self.check(&sample, f64::from(car.body.max_radius));
        if let Some(problem) = problem {
            return Err(format!(
                "{problem}; {} Hz, player {:?}\n{self}{sample}",
                self.hz, car.id
            ));
        }
        self.history.push_back(sample);
        Ok(())
    }
    fn check(&mut self, sample: &Sample, radius: f64) -> Option<String> {
        if !sample.finite() {
            return Some("non-finite motion".into());
        }
        let previous = self.history.back()?;
        // Explicit resets and the source self-right operation are intentional pose changes.
        // Ordinary contact/landing/collision never suppresses an alarm.
        let self_right = previous.capsized
            && previous.capcnt > 0
            && sample.capcnt == 0
            && f64::from(previous.capcnt)
                + 1.0
                + f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(self.hz)
                >= 30.0
            // The solver leaves its capsized flag set until the next movement
            // pass after the scripted half-roll. Natural recovery clears it.
            // Pose deltas also include this tick's ordinary body following, so
            // an exact 180-degree comparison misclassifies real self-righting.
            && sample.capsized
            && sample.support.0;
        if sample.round != previous.round || sample.repairs != previous.repairs || self_right {
            self.history.clear();
            return None;
        }
        let distance = sample
            .position
            .iter()
            .zip(previous.position)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f64>()
            .sqrt();
        // Permit integrated wheel motion plus one full model diameter of geometric
        // contact correction. This is a gross teleport alarm, not a smoothness target.
        let budget = previous.velocity.max(sample.velocity) * f64::from(LEGACY_UPDATES_PER_SECOND)
            / f64::from(self.hz)
            + 2.0 * radius;
        if distance > budget {
            return Some(format!(
                "position jump {distance:.1} > {budget:.1} solver units"
            ));
        }
        let rotation = rotation_distance(previous.rotation, sample.rotation);
        if rotation > 90.0 {
            return Some(format!("rotation jump {rotation:.1} degrees in one tick"));
        }
        let physical_rotation =
            rotation_distance(previous.physical_rotation, sample.physical_rotation);
        if physical_rotation > 90.0 {
            return Some(format!(
                "physical rotation jump {physical_rotation:.1} degrees in one tick"
            ));
        }
        // Without trick controls, going from upright to inverted in <=125ms is
        // suspicious even if each individual tick rotates less than 90 degrees.
        if self
            .history
            .iter()
            .all(|old| old.input & Input::HANDBRAKE == 0)
            && sample.input & Input::HANDBRAKE == 0
            && let Some(old) = self.history.front()
            && ((up(old.rotation) > 0.7 && up(sample.rotation) < -0.7)
                || (up(old.physical_rotation) > 0.7 && up(sample.physical_rotation) < -0.7))
        {
            return Some("uncommanded upright-to-inverted flip within 125ms".into());
        }
        None
    }
}
fn up([x, _, z, _]: [f64; 4]) -> f64 {
    1.0 - 2.0 * (x * x + z * z)
}
fn rotation_distance(a: [f64; 4], b: [f64; 4]) -> f64 {
    2.0 * a
        .iter()
        .zip(b)
        .map(|(x, y)| x * y)
        .sum::<f64>()
        .abs()
        .clamp(0.0, 1.0)
        .acos()
        .to_degrees()
}
// Y-X-Z, identical to presentation; equivalent Euler representations are allowed.
fn orientation([yaw, pitch, roll]: [f32; 3]) -> [f64; 4] {
    let (sy, cy) = (f64::from(yaw).to_radians() / 2.0).sin_cos();
    let (sx, cx) = (f64::from(pitch).to_radians() / 2.0).sin_cos();
    let (sz, cz) = (f64::from(roll).to_radians() / 2.0).sin_cos();
    [
        cy * sx * cz + sy * cx * sz,
        sy * cx * cz - cy * sx * sz,
        cy * cx * sz - sy * sx * cz,
        cy * cx * cz + sy * sx * sz,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::race::Simulation;
    #[test]
    fn alarms_detect_translation_rotation_and_multi_tick_flips() {
        let snapshot = Simulation::default().snapshot();
        let base = Sample::new(&snapshot, &snapshot.cars[0], Input::NEUTRAL);
        for kind in 0..4 {
            let mut trace = MotionTrace::new(120);
            trace.history.push_back(base.clone());
            let mut next = base.clone();
            next.tick += 1;
            match kind {
                0 => next.position[0] += 10_000.0,
                1 => next.rotation = orientation([0.0, 180.0, 0.0]),
                2 => {
                    next.rotation = orientation([0.0, 80.0, 0.0]);
                    assert!(trace.check(&next, 200.0).is_none());
                    trace.history.push_back(next.clone());
                    next.tick += 1;
                    next.rotation = orientation([0.0, 160.0, 0.0]);
                }
                _ => next.physical_rotation = orientation([0.0, 180.0, 0.0]),
            }
            assert!(trace.check(&next, 200.0).is_some(), "missing alarm {kind}");
        }
    }
    #[test]
    fn wraps_resets_and_commanded_smooth_tricks_are_not_snaps() {
        let snapshot = Simulation::default().snapshot();
        let mut trace = MotionTrace::new(120);
        let mut sample = Sample::new(&snapshot, &snapshot.cars[0], Input::NEUTRAL);
        sample.rotation = orientation([359.0, 0.0, 0.0]);
        trace.history.push_back(sample.clone());
        sample.rotation = orientation([1.0, 0.0, 0.0]);
        sample.tick += 1;
        assert!(trace.check(&sample, 200.0).is_none());
        sample.rotation = orientation([180.0, 180.0, 180.0]);
        assert!(
            trace.check(&sample, 200.0).is_none(),
            "equivalent Euler pose"
        );
        sample.round += 1;
        sample.position[0] += 10_000.0;
        assert!(trace.check(&sample, 200.0).is_none());
        assert!(trace.history.is_empty());
        sample.input = Input::HANDBRAKE;
        for pitch in [0.0, 60.0, 120.0, 180.0] {
            sample.rotation = orientation([0.0, pitch, 0.0]);
            sample.tick += 1;
            assert!(trace.check(&sample, 200.0).is_none());
            trace.history.push_back(sample.clone());
        }
    }
    #[test]
    fn repairs_and_self_righting_reset_history_but_ordinary_contact_does_not() {
        let snapshot = Simulation::default().snapshot();
        let base = Sample::new(&snapshot, &snapshot.cars[0], Input::NEUTRAL);
        for repair in [false, true] {
            let mut trace = MotionTrace::new(120);
            let mut before = base.clone();
            before.capsized = true;
            before.capcnt = 29;
            trace.history.push_back(before);
            let mut after = base.clone();
            after.position[1] += 10_000.0;
            if repair {
                after.repairs += 1;
            } else {
                // Capsized is intentionally still stale in the post-stunt snapshot.
                after.capsized = true;
                after.support.0 = true;
                // Ordinary following and the scripted half-roll share a tick.
                after.angles[2] = 179.7;
                after.rotation = orientation(after.angles);
            }
            assert!(trace.check(&after, 200.0).is_none());
            assert!(trace.history.is_empty());
        }
        let mut trace = MotionTrace::new(120);
        trace.history.push_back(base.clone());
        let mut after = base.clone();
        after.support = (true, true);
        after.rotation = orientation([0.0, 180.0, 0.0]);
        assert!(trace.check(&after, 200.0).is_some());
        after.rotation = base.rotation;
        after.velocity = f64::NAN;
        assert!(trace.check(&after, 200.0).is_some());
    }
    #[test]
    fn natural_capsize_clock_reset_does_not_exempt_a_motion_snap() {
        let snapshot = Simulation::default().snapshot();
        let mut before = Sample::new(&snapshot, &snapshot.cars[0], Input::NEUTRAL);
        before.capsized = true;
        before.capcnt = 29;
        let mut trace = MotionTrace::new(120);
        trace.history.push_back(before.clone());
        let mut after = before;
        after.tick += 1;
        after.capsized = false;
        after.capcnt = 0;
        after.rotation = orientation([0.0, 0.0, 180.0]);
        assert!(trace.check(&after, 200.0).is_some());
    }
}
