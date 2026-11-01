//! Bug-fixed cardinal-wall geometry (`java_bug_fixes`). Impact strength remains in Mad.drive.
//! Each face is one-sided and finite, like its authored tracker. Only entries
//! from its front side establish constraints; a back-side arrival stays free.
use super::{Body, Tracker, chassis};

#[derive(Clone, Copy)]
struct Face {
    z_axis: bool,
    sign: f32,
    boundary: f32,
    tracker: usize,
}

pub(super) struct WallStep {
    previous: [[f32; 4]; 3],
    incoming: [[f32; 4]; 2],
    contacts: Vec<Face>,
}

impl WallStep {
    pub fn new(previous: [[f32; 4]; 3]) -> Self {
        Self {
            previous,
            incoming: [[0.0; 4]; 2],
            contacts: Vec::new(),
        }
    }

    /// Capture momentum before this update's tyre/drive velocity correction.
    /// Resting drive pressure is a force to constrain, not a new impact.
    pub fn before_grip(&mut self, x: [f32; 4], z: [f32; 4]) {
        self.incoming = [x, z];
    }
    pub fn incoming(&self, k: usize, z_axis: bool) -> f32 {
        self.incoming[usize::from(z_axis)][k]
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "Authored trackers use the solver's f32 coordinate space"
    )]
    pub fn project(
        &mut self,
        tracker: usize,
        t: &Tracker,
        k: usize,
        positions: &mut [f32; 4],
        z_axis: bool,
    ) -> bool {
        let (angle, center, radius) = if z_axis {
            (t.zy, t.z, t.radz)
        } else {
            (t.xy, t.x, t.radx)
        };
        if angle.abs() != 90 {
            return false;
        }
        let sign = if angle < 0 { -1.0 } else { 1.0 };
        let boundary = center as f32 - sign * radius as f32;
        let previous = self.previous[if z_axis { 2 } else { 0 }][k];
        if sign * (previous - boundary) > 0.0 || sign * (positions[k] - boundary) <= 0.0 {
            return false;
        }
        // Translate the complete patch, retaining relative wheel geometry.
        // The source moves only selected other wheels, which distorts it.
        let penetration = positions[k] - boundary;
        for position in positions {
            *position -= penetration;
        }
        if !self
            .contacts
            .iter()
            .any(|f| f.tracker == tracker && f.z_axis == z_axis)
        {
            self.contacts.push(Face {
                z_axis,
                sign,
                boundary,
                tracker,
            });
        }
        true
    }

    /// Rebuilding/rotating the rigid shape must not undo the wall projection.
    /// Apply the same finite face to front-side probes only; uncontacted faces
    /// and back-side arrivals must not turn into infinite wall constraints.
    #[expect(
        clippy::cast_precision_loss,
        reason = "Authored tracker extents use the solver's f32 coordinate space"
    )]
    pub fn constrain(
        &self,
        body: &mut Body,
        grat: i32,
        pitch: f32,
        roll: f32,
        trackers: &[Tracker],
    ) {
        let orientation = chassis::Orientation {
            heading: body.xz,
            roll,
            pitch,
        };
        for face in &self.contacts {
            let t = &trackers[face.tracker];
            let points =
                chassis::wheel_points(body.geometry, grat, orientation, [body.x, body.y, body.z]);
            let axis = if face.z_axis { 2 } else { 0 };
            let mut correction = 0.0_f32;
            for (k, previous) in self.previous[axis].iter().copied().enumerate() {
                let transverse = if face.z_axis {
                    points[0][k]
                } else {
                    points[2][k]
                };
                let center = if face.z_axis { t.x } else { t.z };
                let radius = if face.z_axis { t.radx } else { t.radz };
                if face.sign * (previous - face.boundary) <= 0.0
                    && (transverse - center as f32).abs() < radius as f32
                    && (points[1][k] - t.y as f32).abs() < t.rady as f32
                {
                    correction = correction.max(face.sign * (points[axis][k] - face.boundary));
                }
            }
            if face.z_axis {
                body.z -= face.sign * correction;
            } else {
                body.x -= face.sign * correction;
            }
        }
    }
}

/// Horizontal motion uses the mean wheel velocity, not the contacted wheel's
/// velocity. Finish the source impulse's shared translational response using
/// the same restitution factor. A common offset preserves all differences that
/// drive Java's collision yaw. Never undo a stronger existing outward response.
/// Call only for a genuine impact, not projection or resting drive pressure.
pub(super) fn rebound_translation(
    velocities: &mut [f32; 4],
    sign: f32,
    incoming_mean: f32,
    factor: f32,
) {
    let target = incoming_mean - incoming_mean.max(0.0) * factor;
    let change = sign * (target - sign * chassis::mean(*velocities)).min(0.0);
    for velocity in velocities {
        *velocity += change;
    }
}
