//! Bug-fixed cardinal-wall geometry (`java_bug_fixes`). Impact strength remains in Mad.drive.
//! Each face is one-sided and finite, like its authored tracker. Only entries
//! from its front side establish constraints; a back-side arrival stays free.
use super::{Body, Tracker, chassis};

/// Latest solid contact in source coordinates, for presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallContact {
    pub point: [f32; 3],
    pub normal: [f32; 3],
}

impl WallContact {
    pub(super) fn at(point: [f32; 3], angle: i32, z_axis: bool) -> Self {
        let mut normal = [0.0; 3];
        normal[if z_axis { 2 } else { 0 }] = if angle < 0 { 1.0 } else { -1.0 };
        Self { point, normal }
    }
}

#[derive(Clone, Copy)]
struct Face {
    z_axis: bool,
    sign: f32,
    boundary: f32,
    tracker: usize,
    eligible: u8,
}

pub(super) struct WallStep {
    previous: [[f32; 4]; 3],
    rigid_previous: [[f32; 4]; 3],
    retained_query: bool,
    incoming: [[f32; 4]; 2],
    contacts: Vec<Face>,
    candidates: Vec<Face>,
}

impl WallStep {
    pub fn new(previous: [[f32; 4]; 3]) -> Self {
        Self {
            previous,
            rigid_previous: previous,
            retained_query: false,
            incoming: [[0.0; 4]; 2],
            contacts: Vec::new(),
            candidates: Vec::new(),
        }
    }
    /// A query outside a tracker's box can hide a later rigid-body crossing.
    /// The movement pass supplies its existing surface/ownership eligibility.
    #[expect(
        clippy::cast_precision_loss,
        reason = "Source tracker coordinates use f32 geometry"
    )]
    pub fn consider_rigid_face(&mut self, tracker: usize, t: &Tracker, eligible: u8) {
        if !self.retained_query || eligible == 0 {
            return;
        }
        for (z_axis, angle, center, radius) in
            [(false, t.xy, t.x, t.radx), (true, t.zy, t.z, t.radz)]
        {
            if angle.abs() != 90 {
                continue;
            }
            let sign = if angle < 0 { -1.0 } else { 1.0 };
            self.candidates.push(Face {
                tracker,
                z_axis,
                sign,
                boundary: center as f32 - sign * radius as f32,
                eligible,
            });
        }
    }
    /// Query trajectories can retain deformation, while the final chassis
    /// constraint must use the rigid body's own prior sidedness.
    pub fn with_query_previous(mut self, previous: Option<[[f32; 4]; 3]>) -> Self {
        if let Some(previous) = previous {
            self.previous = previous;
            self.retained_query = true;
        }
        self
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
        let rigid_previous = self.rigid_previous[if z_axis { 2 } else { 0 }][k];
        // Retained deformation must not make a rigid front-side contact look
        // like an open back-face arrival. Both representations must be behind
        // the face before we reject its sidedness.
        if (sign * (previous - boundary) > 0.0 && sign * (rigid_previous - boundary) > 0.0)
            || sign * (positions[k] - boundary) <= 0.0
        {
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
                eligible: 0b1111,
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
    ) -> Option<WallContact> {
        let orientation = chassis::Orientation {
            heading: body.xz,
            roll,
            pitch,
        };
        let mut contact = None;
        let mut constrain_face = |face: Face| {
            let t = &trackers[face.tracker];
            let points =
                chassis::wheel_points(body.geometry, grat, orientation, [body.x, body.y, body.z]);
            let axis = if face.z_axis { 2 } else { 0 };
            let mut correction = 0.0_f32;
            let mut wheel = 0;
            for (k, previous) in self.rigid_previous[axis].iter().copied().enumerate() {
                let transverse = if face.z_axis {
                    points[0][k]
                } else {
                    points[2][k]
                };
                let center = if face.z_axis { t.x } else { t.z };
                let radius = if face.z_axis { t.radx } else { t.radz };
                if face.eligible & (1 << k) != 0
                    && face.sign * (previous - face.boundary) <= 0.0
                    && (transverse - center as f32).abs() < radius as f32
                    && (points[1][k] - t.y as f32).abs() < t.rady as f32
                {
                    let penetration = face.sign * (points[axis][k] - face.boundary);
                    if penetration > correction {
                        correction = penetration;
                        wheel = k;
                    }
                }
            }
            if face.z_axis {
                body.z -= face.sign * correction;
            } else {
                body.x -= face.sign * correction;
            }
            if correction > 0.0 && !t.notwall && contact.is_none() {
                let mut point = points.map(|axis| axis[wheel]);
                point[axis] = face.boundary;
                contact = Some(WallContact::at(
                    point,
                    if face.z_axis { t.zy } else { t.xy },
                    face.z_axis,
                ));
            }
        };
        for face in &self.contacts {
            constrain_face(*face);
        }
        // A carried query can remain outside while rigid reconstruction crosses
        // a finite face. The chassis needs its own swept sidedness constraint;
        // no query impact or reflected velocity is fabricated here.
        for face in &self.candidates {
            if !self
                .contacts
                .iter()
                .any(|f| f.tracker == face.tracker && f.z_axis == face.z_axis)
            {
                constrain_face(*face);
            }
        }
        contact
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
