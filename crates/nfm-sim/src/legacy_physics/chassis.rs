//! Chassis geometry at the Java boundary: supported orientation and reconstruction.
//! [Java reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427).
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
use super::{
    Geometry,
    trig::{cos, sin},
};

/// [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L853):
/// the squared magnitude is rounded to float before sqrt.
/// The resulting cosine can leave [-1, 1] by a few ULPs. Java then narrows
/// acos(NaN) to zero, mistaking reverse travel for a forward heading.
/// Keep that finite source result unless the independent numerical repair is on.
pub(super) fn motion_heading(x: f32, z: f32, java_bug_fixes: bool) -> f64 {
    let horizontal = libm::sqrt(f64::from(x * x + z * z));
    if horizontal == 0.0 {
        return 0.0;
    }
    let cosine = f64::from(z) / horizontal;
    if !java_bug_fixes && !(-1.0..=1.0).contains(&cosine) {
        return 0.0;
    }
    let sign = if x > 0.0 { -1.0 } else { 1.0 };
    libm::acos(cosine.clamp(-1.0, 1.0)) / 0.017_453_292_519_943_295 * sign
}

#[derive(Clone, Copy)]
pub(super) struct Orientation {
    pub heading: f32,
    pub roll: f32,
    pub pitch: f32,
}
pub(super) fn reconstruct(
    geometry: Geometry,
    grat: i32,
    orientation: Orientation,
    zyinv: bool,
    x: &[f32; 4],
    y: &[f32; 4],
    z: &[f32; 4],
) -> [f32; 3] {
    let Orientation {
        heading,
        roll,
        pitch,
    } = orientation;
    let reconstructed_y = mean(*y) - grat as f32 * cos(pitch) * cos(roll);
    let n115 = if zyinv { -1 } else { 1 };
    let mut xs = [0.0; 4];
    let mut zs = [0.0; 4];
    for k in 0..4 {
        xs[k] = geometry.keyx[k] as f32 * cos(heading);
        zs[k] = (n115 * geometry.keyz[k]) as f32 * sin(heading);
    }
    let bx =
        x[0] - xs[0] + zs[0] + x[1] - xs[1] + zs[1] + x[2] - xs[2] + zs[2] + x[3] - xs[3] + zs[3];
    let reconstructed_x =
        bx / 4.0 + grat as f32 * sin(roll) * cos(heading) - grat as f32 * sin(pitch) * sin(heading);
    for k in 0..4 {
        xs[k] = (n115 * geometry.keyz[k]) as f32 * cos(heading);
        zs[k] = geometry.keyx[k] as f32 * sin(heading);
    }
    let bz =
        z[0] - xs[0] - zs[0] + z[1] - xs[1] - zs[1] + z[2] - xs[2] - zs[2] + z[3] - xs[3] - zs[3];
    let reconstructed_z =
        bz / 4.0 + grat as f32 * sin(roll) * sin(heading) - grat as f32 * sin(pitch) * cos(heading);
    [reconstructed_x, reconstructed_y, reconstructed_z]
}

/// Invert Mad.drive's actual wheel construction. The model origin need not be
/// the wheel centroid (Tornado's front/rear anchors average to z=-46). Subtract
/// the complete rotated anchor centroid, not just its rest-frame coordinates.
/// This is a coordinate correction, not a force, damping term or tick multiplier.
/// It preserves the corrected centroid, not every corrected wheel position:
/// rebuilding the rigid anchors discards temporary probe deformation. See
/// docs/contact-reconstruction.md for the resulting per-wheel residual.
pub(super) fn reconstruct_origin(
    geometry: Geometry,
    grat: i32,
    orientation: Orientation,
    points: [[f32; 4]; 3],
) -> [f32; 3] {
    let [local_x, local_y, local_z] = wheel_offsets(geometry, grat, orientation);
    [
        mean(points[0]) - mean(local_x),
        mean(points[1]) - mean(local_y),
        mean(points[2]) - mean(local_z),
    ]
}

fn wheel_offsets(geometry: Geometry, grat: i32, orientation: Orientation) -> [[f32; 4]; 3] {
    let mut x = geometry.keyx.map(|v| v as f32);
    let mut y = [grat as f32; 4];
    let mut z = geometry.keyz.map(|v| v as f32);
    rot(&mut x, &mut y, 0.0, 0.0, orientation.roll);
    rot(&mut y, &mut z, 0.0, 0.0, orientation.pitch);
    rot(&mut x, &mut z, 0.0, 0.0, orientation.heading);
    [x, y, z]
}

/// Rebuilding a rigid car discards temporary probe deformation. The inverse
/// preserves their centroid, but does not preserve their floor inequalities.
/// Reapply an encountered floor to the rebuilt anchors with the minimum normal
/// translation. This is physical positional repair, independent of elapsed
/// time; reflection, damage and wheel channels remain in the source contact pass.
pub(super) fn constrain_floor(body: &mut super::Body, grat: i32, orientation: Orientation) {
    let points = wheel_points(body.geometry, grat, orientation, [body.x, body.y, body.z]);
    let overlap = points[1].into_iter().fold(250.0_f32, f32::max) - 250.0;
    body.y -= overlap;
}

pub(super) fn wheel_points(
    geometry: Geometry,
    grat: i32,
    orientation: Orientation,
    origin: [f32; 3],
) -> [[f32; 4]; 3] {
    let local = wheel_offsets(geometry, grat, orientation);
    std::array::from_fn(|axis| local[axis].map(|v| v + origin[axis]))
}

/// The same geometric support query for each wheel, with optional separating-motion rejection.
pub(super) fn supporting_wheels(
    points: [[f32; 4]; 3],
    previous: Option<[[f32; 4]; 3]>,
    trackers: &[super::Tracker],
) -> [bool; 4] {
    let [x, y, z] = points;
    let reached = |depth: f32, before: Option<f32>, reach: f32| {
        depth > -reach && before.is_none_or(|before| depth >= before)
    };
    std::array::from_fn(|k| {
        reached(y[k] - 250.0, previous.map(|p| p[1][k] - 250.0), 5.0)
            || trackers.iter().any(|t| {
                if t.xy.abs() == 90
                    || t.zy.abs() == 90
                    || x[k] <= (t.x - t.radx) as f32
                    || x[k] >= (t.x + t.radx) as f32
                    || z[k] <= (t.z - t.radz) as f32
                    || z[k] >= (t.z + t.radz) as f32
                    || y[k] <= (t.y - t.rady) as f32
                    || y[k] >= (t.y + t.rady) as f32
                {
                    return false;
                }
                if t.xy == 0 && t.zy == 0 {
                    return reached(
                        y[k] - t.y as f32,
                        previous.map(|p| p[1][k] - t.y as f32),
                        5.0,
                    );
                }
                let plane_depth = |point: [[f32; 4]; 3], axis: usize, angle: i32, center: i32| {
                    (point[1][k] - t.y as f32) * cos(angle as f32)
                        - (point[axis][k] - center as f32) * sin(angle as f32)
                };
                (t.zy != 0
                    && reached(
                        plane_depth(points, 2, t.zy, t.z),
                        previous.map(|p| plane_depth(p, 2, t.zy, t.z)),
                        30.0,
                    ))
                    || (t.xy != 0
                        && reached(
                            plane_depth(points, 0, t.xy, t.x),
                            previous.map(|p| plane_depth(p, 0, t.xy, t.x)),
                            30.0,
                        ))
            })
    })
}

/// Follow the physical angle using Java's authored-time response. The source
/// recurrence is `e_next = max(e/2 - 2, 0)`, so `e+4` retains one half per authored
/// update until it reaches zero. Extending that affine recurrence gives
/// `e(h) = max((e+4)*2^(-h)-4, 0)`, with no fitted smoothing constant.
/// Nearest-turn correction is the existing independent Java coordinate repair.
/// This saved body pose also supplies damage/collision geometry.
/// [Source follower](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1438).
pub(super) fn follow_orientation(current: f32, target: f32, elapsed: f32) -> f32 {
    let error = (target - current + 180.0).rem_euclid(360.0) - 180.0;
    target - follow_error(error, elapsed)
}

/// Signed remaining angle. Callers retaining Java's unwrapped-angle policy use
/// this directly; the elapsed-time conversion does not require a bug-fix flag.
pub(super) fn follow_error(error: f32, elapsed: f32) -> f32 {
    let remaining = ((error.abs() + 4.0) * super::rates::retention(0.5, elapsed) - 4.0).max(0.0);
    error.signum() * remaining
}

/// Java's geometric five-unit horizontal contact skin. Preserve its settling
/// behavior for separating as well as approaching probes.
pub(super) fn horizontal_contact(height: f32, surface: f32) -> bool {
    height > surface - 5.0
}

#[derive(Clone, Copy)]
pub(super) struct AlignmentFrame {
    pub wheel_rotation: super::WheelRotation,
    pub orientation: Orientation,
    /// Map source candidates onto physical pitch/roll, including inverted poses.
    pub signs: [f32; 2],
    /// Vertical wheel rates used for free integration, before contact/grip.
    pub free_velocity: [f32; 4],
    /// Source-shaped points before travel, and their pre-existing contact repair.
    /// The latter follows only the planes actually encountered in this update.
    pub start: [[f32; 4]; 3],
    pub geometric: [[f32; 4]; 3],
    /// Source-rule repair: contact direction.
    /// These are independent of the experimental response clock.
    pub java_bug_fixes: bool,
}

// Squared shortening over h is -(2*dy*u*h + u*u*h*h)/L². Normalize that
// measured scalar by h before evaluating the response. At h=1 this is the
// unrounded source curve. Finer ticks retain compression which extrapolating
// a virtual edge a full authored update can skip.
fn free_pair_shortening(
    geometry: Geometry,
    velocity: [f32; 4],
    orientation: Orientation,
    pair: [usize; 2],
    rest: f64,
    elapsed: f64,
) -> f64 {
    let [i, j] = pair;
    let dy_rate = f64::from(velocity[j]) - f64::from(velocity[i]);
    let dx = f64::from(geometry.keyx[j]) - f64::from(geometry.keyx[i]);
    let dz = f64::from(geometry.keyz[j]) - f64::from(geometry.keyz[i]);
    let dy = dx * f64::from(sin(orientation.roll)) * f64::from(cos(orientation.pitch))
        - dz * f64::from(sin(orientation.pitch));
    1.0 - (dx * dx + dz * dz + 2.0 * dy * dy_rate + dy_rate * dy_rate * elapsed) / (rest * rest)
}

/// Evaluate the passive authored increment in isolation for rate/clock tests.
/// Runtime composition uses the same pair curve inside `experimental_alignment`.
#[cfg(test)]
#[allow(clippy::float_cmp)] // Preserve the source's exact equal-velocity guard.
pub(super) fn free_alignment(
    geometry: Geometry,
    velocity: [f32; 4],
    orientation: Orientation,
    elapsed: f32,
) -> (f32, f32) {
    let candidate = |i: usize, j: usize, key: [i32; 4]| {
        if velocity[i] == velocity[j] {
            return 0.0;
        }
        let rest = f64::from(key[i].abs() + key[j].abs());
        let angle = compression_radians(free_pair_shortening(
            geometry,
            velocity,
            orientation,
            [i, j],
            rest,
            f64::from(elapsed),
        ))
        .to_degrees() as f32;
        angle.max(1.0) * elapsed * if velocity[j] < velocity[i] { -1.0 } else { 1.0 }
    };
    let strongest = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
    (
        strongest(
            candidate(0, 2, geometry.keyz),
            candidate(1, 3, geometry.keyz),
        ),
        strongest(
            candidate(0, 1, geometry.keyx),
            candidate(2, 3, geometry.keyx),
        ),
    )
}

pub(super) fn physical_axes(orientation: Orientation) -> [[f64; 3]; 2] {
    let (sh, ch) = (
        f64::from(sin(orientation.heading)),
        f64::from(cos(orientation.heading)),
    );
    let (sp, cp) = (
        f64::from(sin(orientation.pitch)),
        f64::from(cos(orientation.pitch)),
    );
    [[ch, 0.0, sh], [-cp * sh, -sp, cp * ch]]
}

/// Retain the authored free angular response and contact contribution in
/// squared-shortening units; do not fit a replacement support orientation.
/// The impact branch retains its velocity guard, weak response, pair selection
/// and existing geometric-direction policy. Magnitude and its shortening gate
/// share the same scalar clock; direction stays geometric. Optional tension uses
/// the reciprocal-length continuation of that curve, then the same clock and
/// existing transverse/contact admissibility limit. Compression is unchanged.
/// See docs/grapefruit-playtest.md and docs/stretch-response.md.
#[allow(
    clippy::float_cmp,
    reason = "Source velocity guard and exact identity when projection changes no edge"
)]
pub(super) fn experimental_alignment(
    geometry: Geometry,
    vertical_velocity: [f32; 4],
    free: [[f32; 4]; 3],
    corrected: [[f32; 4]; 3],
    elapsed: f32,
    frame: AlignmentFrame,
) -> (f32, f32) {
    let axes = physical_axes(frame.orientation);
    let candidate = |i: usize, j: usize, key: [i32; 4], axis: usize| {
        if vertical_velocity[i] == vertical_velocity[j] {
            return 0.0;
        }
        let rest = f64::from(key[i].abs() + key[j].abs());
        let h = f64::from(elapsed);
        let free_shortening = free_pair_shortening(
            geometry,
            frame.free_velocity,
            frame.orientation,
            [i, j],
            rest,
            h,
        );
        #[cfg(test)]
        let free_shortening = super::contact_trace::probe_history::actual_shortening(
            frame.start,
            free,
            [i, j],
            rest,
            h,
        )
        .unwrap_or(free_shortening);
        let free_rate = compression_radians(free_shortening);
        // Free motion and contact share the squared-shortening clock.
        // Projection stays geometric; its angular response advances over time.
        // At h=1 this composes the unrounded source magnitude. It is not a pose fit.
        let contact = contact_pair_response([i, j], rest, free, corrected, h, frame, axes[axis]);
        let total_rate = contact
            .as_ref()
            .map_or(free_rate, |c| compression_radians(c.shortening));
        #[cfg(test)]
        let contact_change = h * (total_rate - free_rate);
        let rotation = h * total_rate;
        let magnitude = ((rotation / 0.017_453_292_519_943_295) as f32).max(elapsed);
        let mut sign = if vertical_velocity[j] < vertical_velocity[i] {
            -1.0
        } else {
            1.0
        };
        if let Some(c) = &contact
            && c.shortening > free_shortening
            && c.direction != 0.0
        {
            sign = c.direction.signum() as f32 * frame.signs[axis];
        }
        let combined_shortening = contact.as_ref().map_or(free_shortening, |c| c.shortening);
        let source = magnitude * sign;
        let stretch_enabled = frame.wheel_rotation == super::WheelRotation::CompressionWithStretch;
        #[cfg(test)]
        let stretch_enabled = stretch_enabled
            && super::contact_trace::simple_stretch::pair_allowed(
                vertical_velocity[i],
                vertical_velocity[j],
            );
        let applied = if stretch_enabled {
            let edge = |points: [[f32; 4]; 3]| points.map(|p| f64::from(p[j]) - f64::from(p[i]));
            let allowed = super::wheel_rotation::transverse_limit(
                source,
                combined_shortening,
                edge(frame.start),
                edge(free),
                edge(corrected),
                axes[axis],
                frame.signs[axis],
            );
            super::wheel_rotation::stretch_response(source, combined_shortening, elapsed, allowed)
        } else {
            source
        };
        #[cfg(test)]
        super::contact_trace::record_alignment(super::contact_trace::AlignmentSample {
            axis,
            pair: [i, j],
            free: (h * free_rate).to_degrees() * f64::from(sign * frame.signs[axis]),
            contact: contact_change.to_degrees() * f64::from(sign * frame.signs[axis]),
            geometric: (h * contact.as_ref().map_or(0.0, |c| c.geometric_rate)).to_degrees()
                * f64::from(sign * frame.signs[axis]),
            motion: (contact_change - h * contact.as_ref().map_or(0.0, |c| c.geometric_rate))
                .to_degrees()
                * f64::from(sign * frame.signs[axis]),
            stretch: f64::from((applied - source) * frame.signs[axis]),
            applied: f64::from(applied * frame.signs[axis]),
            free_shortening,
            combined_shortening,
        });
        applied
    };
    let strongest = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
    (
        strongest(
            candidate(0, 2, geometry.keyz, 0),
            candidate(1, 3, geometry.keyz, 0),
        ),
        strongest(
            candidate(0, 1, geometry.keyx, 1),
            candidate(2, 3, geometry.keyx, 1),
        ),
    )
}

/// Extend contact through its observed squared shortening before applying Phi.
/// Position projection is geometric; its arcade angular response is a rate.
struct ContactResponse {
    /// Observed squared shortening, normalized over elapsed authored time.
    shortening: f64,
    /// Geometric direction; the caller enables it only for shortening.
    /// Zero retains the source velocity-order sign.
    direction: f64,
    /// Diagnostic decomposition; this too is an authored angular rate.
    #[cfg(test)]
    geometric_rate: f64,
}

#[allow(
    clippy::float_cmp,
    reason = "Exact identity of edge corrections is an unmodified-response shortcut"
)]
fn contact_pair_response(
    pair: [usize; 2],
    rest: f64,
    free: [[f32; 4]; 3],
    corrected: [[f32; 4]; 3],
    h: f64,
    frame: AlignmentFrame,
    axis: [f64; 3],
) -> Option<ContactResponse> {
    let [i, j] = pair;
    let edge = |points: [[f32; 4]; 3]| points.map(|a| f64::from(a[j]) - f64::from(a[i]));
    let start = edge(frame.start);
    let geometric = edge(frame.geometric);
    let free_edge = edge(free);
    let corrected_edge = edge(corrected);
    // Exact edge identity is a valid no-contact shortcut. Equal lengths at the
    // actual duration are not: normalization can separate their reference
    // lengths, even when projection merely reorients the shorter-step edge.
    if free_edge == corrected_edge && start == geometric {
        return None;
    }
    let squared = |edge: [f64; 3]| edge.into_iter().map(|v| v * v).sum::<f64>();
    let shortening = |edge: [f64; 3]| 1.0 - squared(edge) / (rest * rest);
    // Normalize the scalar shortening measured during this tick. Extrapolating
    // a displacement vector by 1/h can cross the pair's shortest length and
    // report stretch, erasing a compression that actually occurred.
    let contact_shortening =
        shortening(geometric) + (shortening(corrected_edge) - shortening(geometric)) / h;
    // Classify shortening with the same scalar as the magnitude, then choose
    // direction from the actual projected edge rather than an extrapolated one.
    let direction = if frame.java_bug_fixes {
        // The angular increment is applied to the saved rigid pose, not the
        // deformed free probes. Those probes can cross past the contact target
        // during travel; their tangent would then reverse the body's correction.
        projection_direction(start, corrected_edge, axis)
    } else {
        0.0
    };
    Some(ContactResponse {
        shortening: contact_shortening,
        direction,
        #[cfg(test)]
        geometric_rate: compression_radians(shortening(geometric))
            - compression_radians(shortening(start)),
    })
}

/// Remove existing penetration from an initial probe using an encountered
/// source slope plane. This is positional repair, never divided by time.
/// The source's transform/project/inverse-transform order is retained.
/// [Source projections](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1182).
pub(super) fn project_initial_slope(
    points: &mut [[f32; 4]; 3],
    k: usize,
    tracker: &super::Tracker,
    axis: usize,
) {
    if !within_tracker(points, k, tracker) {
        return;
    }
    let angle = (90 + if axis == 2 { tracker.zy } else { tracker.xy }) as f32;
    let center = if axis == 2 { tracker.z } else { tracker.x } as f32;
    let y = points[1][k] - tracker.y as f32;
    let across = points[axis][k] - center;
    let depth = y * sin(angle) + across * cos(angle);
    if depth > 0.0 && depth < 200.0 {
        let tangent = y * cos(angle) - across * sin(angle);
        points[1][k] = tracker.y as f32 + tangent * cos(-angle);
        points[axis][k] = center + tangent * sin(-angle);
    }
}

/// A contact entered by motion from outside a finite tracker was not already
/// constrained at the start of the update. Do not classify its whole projection
/// as pre-existing overlap against an infinite extension of the surface.
pub(super) fn within_tracker(points: &[[f32; 4]; 3], k: usize, t: &super::Tracker) -> bool {
    [(t.x, t.radx), (t.y, t.rady), (t.z, t.radz)]
        .into_iter()
        .enumerate()
        .all(|(axis, (center, radius))| {
            points[axis][k] > (center - radius) as f32 && points[axis][k] < (center + radius) as f32
        })
}

/// Continuous form of Java's compression angle, before integer narrowing.
/// The weak unequal-velocity response is applied after composing rate/contact.
pub(super) fn compression_radians(shortening: f64) -> f64 {
    libm::asin(libm::sqrt(shortening.clamp(0.0, 1.0)))
}

/// An incremental turn changes an edge by `d_edge = axis × edge * d_angle`.
/// Choose the direction that reduces distance to the projected edge. Reflected
/// wheel velocities can disagree with this positional correction and must not
/// turn a separating contact into an increasing reconstruction penetration.
fn projection_direction(edge: [f64; 3], corrected: [f64; 3], axis: [f64; 3]) -> f64 {
    let change = std::array::from_fn::<_, 3, _>(|a| corrected[a] - edge[a]);
    let tangent = [
        axis[1] * edge[2] - axis[2] * edge[1],
        axis[2] * edge[0] - axis[0] * edge[2],
        axis[0] * edge[1] - axis[1] * edge[0],
    ];
    change.into_iter().zip(tangent).map(|(d, t)| d * t).sum()
}

/// Evaluate Java's four compression candidates and strongest-pair selection.
/// Keep the complete source candidate and its integer narrowing unchanged.
/// [Java calculation](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1270).
pub(super) fn source_alignment(
    geometry: Geometry,
    vertical_velocity: [f32; 4],
    points: [[f32; 4]; 3],
) -> (f32, f32) {
    strongest_candidates(source_candidates(geometry, vertical_velocity, points))
}

/// Source candidates with independently enabled direction repair and stretching.
/// The direction repair turns shortening contacts toward the projected edge;
/// its source fixture shows a rear pair projected up while channel order turns
/// it down. The optional stretch response handles only negative shortening.
/// Native source magnitudes, equality guard and pair selection remain intact
/// when the alternative response is disabled.
pub(super) fn corrected_source_alignment(
    geometry: Geometry,
    vertical_velocity: [f32; 4],
    free: [[f32; 4]; 3],
    corrected: [[f32; 4]; 3],
    frame: AlignmentFrame,
) -> (f32, f32) {
    let mut candidates = source_candidates(geometry, vertical_velocity, corrected);
    let axes = physical_axes(frame.orientation);
    for (candidate, (i, j, axis)) in
        candidates
            .iter_mut()
            .zip([(0, 2, 0), (1, 3, 0), (0, 1, 1), (2, 3, 1)])
    {
        let edge = |points: [[f32; 4]; 3]| points.map(|a| f64::from(a[j]) - f64::from(a[i]));
        let free_edge = edge(free);
        let corrected_edge = edge(corrected);
        let squared = |values: [f64; 3]| values.into_iter().map(|v| v * v).sum::<f64>();
        if frame.java_bug_fixes
            && candidate.abs() > 0.0
            && squared(corrected_edge) < squared(free_edge)
        {
            let direction = projection_direction(edge(frame.start), corrected_edge, axes[axis]);
            if direction != 0.0 {
                *candidate = candidate.abs() * direction.signum() as f32 * frame.signs[axis];
            }
        }
        let stretch_enabled = frame.wheel_rotation == super::WheelRotation::CompressionWithStretch;
        #[cfg(test)]
        let stretch_enabled = stretch_enabled
            && super::contact_trace::simple_stretch::pair_allowed(
                vertical_velocity[i],
                vertical_velocity[j],
            );
        if stretch_enabled && candidate.abs() > 0.0 {
            let key = if axis == 0 {
                geometry.keyz
            } else {
                geometry.keyx
            };
            let rest = f64::from(key[i].abs() + key[j].abs());
            let shortening = 1.0 - squared(corrected_edge) / (rest * rest);
            let allowed = super::wheel_rotation::transverse_limit(
                *candidate,
                shortening,
                edge(frame.start),
                free_edge,
                corrected_edge,
                axes[axis],
                frame.signs[axis],
            );
            *candidate =
                super::wheel_rotation::stretch_response(*candidate, shortening, 1.0, allowed);
        }
    }
    strongest_candidates(candidates)
}

fn strongest_candidates([pitch_a, pitch_b, roll_a, roll_b]: [f32; 4]) -> (f32, f32) {
    let strongest = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
    (strongest(pitch_a, pitch_b), strongest(roll_a, roll_b))
}

fn source_candidates(
    geometry: Geometry,
    vertical_velocity: [f32; 4],
    points: [[f32; 4]; 3],
) -> [f32; 4] {
    let [x, y, z] = points;
    let pitch_a = wheel_angle(
        vertical_velocity[2],
        vertical_velocity[0],
        &x,
        &y,
        &z,
        0,
        2,
        geometry.keyz,
    );
    let pitch_b = wheel_angle(
        vertical_velocity[3],
        vertical_velocity[1],
        &x,
        &y,
        &z,
        1,
        3,
        geometry.keyz,
    );
    let roll_a = wheel_angle(
        vertical_velocity[1],
        vertical_velocity[0],
        &x,
        &y,
        &z,
        0,
        1,
        geometry.keyx,
    );
    let roll_b = wheel_angle(
        vertical_velocity[3],
        vertical_velocity[2],
        &x,
        &y,
        &z,
        2,
        3,
        geometry.keyx,
    );
    [pitch_a, pitch_b, roll_a, roll_b]
}

#[allow(
    clippy::too_many_arguments,
    clippy::float_cmp,
    clippy::many_single_char_names
)]
fn wheel_angle(
    a: f32,
    b: f32,
    x: &[f32; 4],
    y: &[f32; 4],
    z: &[f32; 4],
    i: usize,
    j: usize,
    key: [i32; 4],
) -> f32 {
    if a == b {
        return 0.0;
    }
    let dx = x[i] - x[j];
    let dy = y[i] - y[j];
    let dz = z[i] - z[j];
    let ratio =
        libm::sqrt(f64::from(dz * dz + dy * dy + dx * dx)) / f64::from(key[i].abs() + key[j].abs());
    angle_response(a, b, ratio)
}

#[allow(
    clippy::float_cmp,
    reason = "Java explicitly suppresses rotation when the two stored wheel velocities are equal"
)]
fn angle_response(a: f32, b: f32, ratio: f64) -> f32 {
    if a == b {
        return 0.0;
    }
    let sign = if a < b { -1 } else { 1 };
    if ratio >= 0.9998 {
        sign as f32
    } else {
        // Java narrows the double candidate directly, before selecting the
        // strongest pair. An intermediate float can round across an integer.
        (libm::acos(ratio) / 0.017_453_292_519_943_295 * f64::from(sign)) as i32 as f32
    }
}

#[must_use]
pub(super) fn mean(a: [f32; 4]) -> f32 {
    (a[0] + a[1] + a[2] + a[3]) / 4.0
}

pub(super) fn rot(a: &mut [f32; 4], b: &mut [f32; 4], x: f32, y: f32, angle: f32) {
    if angle != 0.0 {
        for k in 0..4 {
            let n5 = a[k];
            let n6 = b[k];
            a[k] = x + ((n5 - x) * cos(angle) - (n6 - y) * sin(angle));
            b[k] = y + ((n5 - x) * sin(angle) + (n6 - y) * cos(angle));
        }
    }
}

#[cfg(test)]
#[path = "compression_tests.rs"]
mod compression_tests;
#[cfg(test)]
#[path = "shortening_tests.rs"]
mod shortening_tests;

#[cfg(test)]
#[path = "reconstruction_tests.rs"]
mod reconstruction_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "legacy-oracle")]
    fn java_reverse_heading_roundoff_is_reproduced_and_repaired_independently() {
        let row = include_str!("../../tests/fixtures/car_contact_episode.csv")
            .lines()
            .find(|line| line.starts_with("13,4,1,"))
            .unwrap();
        let values = row
            .split(',')
            .skip(3)
            .take(48)
            .map(|v| f32::from_bits(u32::from_str_radix(v, 16).unwrap()))
            .collect::<Vec<_>>();
        let x = values[12..16].iter().copied().sum::<f32>();
        let z = values[20..24].iter().copied().sum::<f32>();
        assert!(z < 0.0);
        assert!(f64::from(z) / libm::sqrt(f64::from(x * x + z * z)) < -1.0);
        assert_eq!(values[10], 0.0, "original Java reports a forward heading");
        assert_eq!(motion_heading(x, z, false), 0.0);
        assert_eq!(motion_heading(x, z, true), 180.0);
    }

    #[test]
    fn per_wheel_support_distinguishes_landing_separation_and_clearance() {
        let before = [[0.0; 4], [250.0, 249.0, 230.0, 250.0], [0.0; 4]];
        let after = [[0.0; 4], [250.0, 250.0, 231.0, 249.0], [0.0; 4]];
        let support: Vec<_> = supporting_wheels(after, Some(before), &[])
            .into_iter()
            .collect();
        assert_eq!(support, [true, true, false, false]);
        assert!(
            supporting_wheels(after, Some(before), &[])
                .into_iter()
                .any(|s| s)
        );
        let rising = [[0.0; 4], [249.0; 4], [0.0; 4]];
        assert!(supporting_wheels(rising, None, &[]).into_iter().any(|s| s));
        assert!(
            !supporting_wheels(rising, Some([[0.0; 4], [250.0; 4], [0.0; 4]]), &[])
                .into_iter()
                .any(|s| s)
        );
    }

    #[test]
    fn body_following_converges_per_update_without_overshooting_or_long_way_turns() {
        for (start, target) in [(30.0, 0.0), (-90.0, 45.0), (359.0, 5.0)] {
            let mut current = start;
            let mut previous = f32::INFINITY;
            for _ in 0..12 {
                current = follow_orientation(current, target, 1.0);
                let error = ((target - current + 180.0).rem_euclid(360.0) - 180.0).abs();
                assert!(error <= previous);
                previous = error;
            }
            assert_eq!(current, target);
        }
        assert_eq!(follow_orientation(30.0, 0.0, 1.0), 13.0);
        assert_eq!(follow_orientation(2.0, 0.0, 1.0), 0.0);
        assert_eq!(follow_orientation(359.0, 5.0, 1.0), 4.0);
    }

    #[test]
    fn body_following_preserves_the_authored_response_when_time_is_subdivided() {
        for (start, target) in [(30.0, 0.0), (-90.0, 45.0), (359.0, 5.0), (2.0, 0.0)] {
            for duration in [0.25_f32, 0.75, 1.0, 2.0] {
                let expected = follow_orientation(start, target, duration);
                for divisions in [2_u16, 6, 12, 24] {
                    let mut actual = start;
                    for _ in 0..divisions {
                        actual =
                            follow_orientation(actual, target, duration / f32::from(divisions));
                    }
                    assert!((actual - expected).abs() < 0.0002);
                }
            }
        }
        // The old per-simulation-update path reached zero after three fine
        // ticks. Six substeps spanning one source update must still leave 13°.
        let mut current = 30.0;
        for _ in 0..6 {
            current = follow_orientation(current, 0.0, 1.0 / 6.0);
        }
        assert!((current - 13.0).abs() < 0.0001);
    }

    #[test]
    fn body_follower_zero_duration_and_small_errors_do_not_gain_a_tick_snap() {
        for error in [-90.0_f32, -3.0, -0.5, 0.0, 0.5, 3.0, 90.0] {
            assert_eq!(follow_error(error, 0.0), error);
            assert_eq!(
                follow_error(error, 1.0),
                error.signum() * (error.abs() * 0.5 - 2.0).max(0.0)
            );
            let fine = follow_error(error, 1.0 / 6.0);
            assert!(fine.abs() <= error.abs());
            assert!(fine == 0.0 || fine.signum() == error.signum());
        }
        assert!(follow_error(3.0, 1.0 / 6.0) > 0.0);
    }

    #[test]
    fn source_candidates_keep_the_signed_minimum_and_compression_narrowing() {
        let x = [0.0; 4];
        let y = [0.0; 4];
        let compressed = [99.965_73, 0.0, -99.965_73, 0.0];
        let rigid = [100.0, 0.0, -100.0, 0.0];
        let key = [100, 100, -100, -100];
        for (a, b, sign) in [(1.0, 0.0, 1.0), (0.0, 1.0, -1.0)] {
            let correction = wheel_angle(a, b, &x, &y, &compressed, 0, 2, key);
            let drift = wheel_angle(a, b, &x, &y, &rigid, 0, 2, key);
            assert!((correction - sign).abs() < f32::EPSILON);
            assert!((drift - sign).abs() < f32::EPSILON);
        }
        assert_eq!(wheel_angle(1.0, 1.0, &x, &y, &compressed, 0, 2, key), 0.0);
    }

    #[test]
    fn static_projection_keeps_its_authored_angular_rate_and_equal_velocity_guard() {
        let geometry = crate::car::CarDefinition::tornado().geometry();
        let free = wheel_points(
            geometry,
            geometry.grat,
            Orientation {
                heading: 0.0,
                roll: 0.0,
                pitch: 0.0,
            },
            [0.0; 3],
        );
        let mut projected = free;
        // Shorten both transverse pairs by the same geometric amount, without
        // a free-motion contribution. Projection itself is unchanged, while its
        // compression-driven angular response advances over authored time.
        projected[0][1] -= 20.0;
        projected[0][3] -= 20.0;
        let frame = AlignmentFrame {
            orientation: Orientation {
                heading: 0.0,
                pitch: 0.0,
                roll: 0.0,
            },
            signs: [1.0, 1.0],
            free_velocity: [0.0; 4],
            start: free,
            geometric: projected,
            java_bug_fixes: true,
            wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
        };
        let reference = experimental_alignment(
            geometry,
            [10.0, -10.0, 10.0, -10.0],
            free,
            projected,
            1.0,
            frame,
        );
        assert!(reference.1 < -20.0);
        for hz in [20, 21, 59, 60, 120, 144, 240] {
            let dt = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
            let actual = experimental_alignment(
                geometry,
                [10.0, -10.0, 10.0, -10.0],
                free,
                projected,
                dt,
                frame,
            );
            assert!((actual.1 - reference.1 * dt).abs() < 0.001);
            assert_eq!(
                experimental_alignment(geometry, [10.0; 4], free, projected, dt, frame),
                (0.0, 0.0)
            );
            assert_eq!(
                experimental_alignment(
                    geometry,
                    [10.0, -10.0, 10.0, -10.0],
                    free,
                    free,
                    dt,
                    AlignmentFrame {
                        geometric: free,
                        ..frame
                    },
                ),
                (0.0, -dt)
            );
        }
    }

    #[test]
    fn projected_corner_turns_toward_support_despite_outgoing_velocity_order() {
        let geometry = crate::car::CarDefinition::tornado().geometry();
        for heading in [0.0, 37.5, 90.0, 180.0, 271.25] {
            let orientation = Orientation {
                heading,
                roll: -25.0,
                pitch: -20.0,
            };
            let free = wheel_points(geometry, geometry.grat, orientation, [0.0; 3]);
            let mut projected = free;
            projected[1][0] -= 5.0;
            let (pitch, roll) = experimental_alignment(
                geometry,
                [-1.0, -8.0, -8.0, -8.0],
                free,
                projected,
                0.1,
                AlignmentFrame {
                    orientation,
                    signs: [1.0, 1.0],
                    free_velocity: [0.0; 4],
                    start: free,
                    geometric: projected,
                    java_bug_fixes: true,
                    wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
                },
            );
            assert!(
                pitch > 0.0 && roll > 0.0,
                "{heading}: projection turned away: pitch={pitch} roll={roll}"
            );
        }
    }

    #[test]
    fn origin_reconstruction_inverts_translated_and_rotated_asymmetric_wheel_layouts() {
        let geometry = Geometry {
            keyx: [-60, 80, -60, 80],
            keyz: [90, 90, -150, -150],
            grat: 44,
        };
        for origin in [[0.0; 3], [-3000.0, -1000.0, 5000.0]] {
            for heading in [0.0, 45.0, 123.0] {
                for pitch in [0.0, 30.0, 120.0, -85.0] {
                    for roll in [0.0, 20.0, 180.0] {
                        for grat in [44, -50] {
                            let mut x = geometry.keyx.map(|v| v as f32 + origin[0]);
                            let mut y = [grat as f32 + origin[1]; 4];
                            let mut z = geometry.keyz.map(|v| v as f32 + origin[2]);
                            rot(&mut x, &mut y, origin[0], origin[1], roll);
                            rot(&mut y, &mut z, origin[1], origin[2], pitch);
                            rot(&mut x, &mut z, origin[0], origin[2], heading);
                            let recovered = reconstruct_origin(
                                geometry,
                                grat,
                                Orientation {
                                    heading,
                                    roll,
                                    pitch,
                                },
                                [x, y, z],
                            );
                            for axis in 0..3 {
                                assert!(
                                    (recovered[axis] - origin[axis]).abs() < 0.002,
                                    "origin={origin:?} heading={heading} pitch={pitch} roll={roll} grat={grat}: {recovered:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod policy_tests {
    use super::*;

    fn frame(roll: f32) -> (Geometry, AlignmentFrame) {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let orientation = Orientation {
            heading: 0.0,
            pitch: 0.0,
            roll,
        };
        let start = wheel_points(geometry, 44, orientation, [0.0; 3]);
        (
            geometry,
            AlignmentFrame {
                orientation,
                signs: [1.0; 2],
                free_velocity: [0.0; 4],
                start,
                geometric: start,
                java_bug_fixes: false,
                wheel_rotation: crate::legacy_physics::WheelRotation::Compression,
            },
        )
    }

    #[test]
    fn scaling_alone_retains_the_source_weak_turn_minimum_as_a_rate() {
        let (geometry, mut frame) = frame(0.0);
        let velocities = [0.0, 0.001, 0.0, 0.001];
        frame.free_velocity = velocities;
        let h = 0.25;
        let mut free = frame.start;
        for (point, velocity) in free[1].iter_mut().zip(velocities) {
            *point += velocity * h;
        }
        for fixes in [false, true] {
            frame.java_bug_fixes = fixes;
            let (_, roll) = experimental_alignment(geometry, velocities, free, free, h, frame);
            assert!((roll - h).abs() < f32::EPSILON);
        }
    }
}
