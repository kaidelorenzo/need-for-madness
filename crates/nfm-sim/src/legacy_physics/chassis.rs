//! Chassis geometry at the Java boundary: supported orientation and reconstruction.
//! [Java reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427).
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
use super::{
    Geometry,
    trig::{cos, sin},
};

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

/// The source contact patch remains compliant while it is in a support band.
/// Outside those bands, its free motion must describe the rigid car instead.
/// These are the same floor/plane reaches and tracker envelopes as Mad.drive.
pub(super) fn near_support(points: [[f32; 4]; 3], trackers: &[super::Tracker]) -> bool {
    supporting_wheels(points, None, trackers)
        .into_iter()
        .any(|supported| supported)
}

/// Grip needs current, non-separating support. Geometric overlap repair can
/// still run while a rebounding point is moving away from the surface.
pub(super) fn supported(
    points: [[f32; 4]; 3],
    previous: [[f32; 4]; 3],
    trackers: &[super::Tracker],
) -> bool {
    supporting_wheels(points, Some(previous), trackers)
        .into_iter()
        .any(|supported| supported)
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

/// Apply one source-shaped body smoothing correction per simulation update.
/// This is pose smoothing, not angular inertia with a wall-clock time constant;
/// Bevy interpolates the resulting poses separately. Finer simulation updates
/// must not preserve an extra authored-frame delay behind their physical target.
/// Keep fractional angles and choose the closest full turn. This shared body
/// pose also supplies damage/collision geometry, so the policy is deterministic.
/// [Source follower](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1438).
pub(super) fn follow_orientation(current: f32, target: f32) -> f32 {
    let error = (target - current + 180.0).rem_euclid(360.0) - 180.0;
    let remaining = (error.abs() * 0.5 - 2.0).max(0.0);
    target - error.signum() * remaining
}

/// Java's speculative horizontal reach is geometric, not a contact constraint
/// on a probe already outside the surface and separating. Preserve actual
/// penetration even during outward motion. The ordinary path keeps its source
/// test exactly; no threshold is scaled or inferred from a configured rate.
pub(super) fn horizontal_contact(
    height: f32,
    surface: f32,
    separating: bool,
    java_bug_fixes: bool,
) -> bool {
    height > surface - 5.0 && (!java_bug_fixes || height >= surface || !separating)
}

#[derive(Clone, Copy)]
pub(super) struct AlignmentFrame {
    pub orientation: Orientation,
    /// Map source candidates onto physical pitch/roll, including inverted poses.
    pub signs: [f32; 2],
    /// Vertical wheel rates used for free integration, before contact/grip.
    pub free_velocity: [f32; 4],
    /// Source-shaped points before travel, and their pre-existing contact repair.
    /// The latter follows only the planes actually encountered in this update.
    pub start: [[f32; 4]; 3],
    pub geometric: [[f32; 4]; 3],
    /// A continuing full patch projected onto one support plane, without walls.
    pub support_normal: Option<[f32; 3]>,
    /// Source-rule repairs: contact direction, support fitting and weak fallback.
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

/// Java guarantees a one-degree turn when unequal wheel motion does not produce
/// enough pair compression. That gives arbitrarily small residual motion a
/// finite angular response. Instead use
/// the slope change from relative travel over an authored update and the source
/// pair spacing. One degree bounds this *weak fallback*, not the compression
/// response. No dead zone, new velocity scale or timestep-dependent threshold.
/// [Source fallback](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274).
fn weak_pair_rate(velocity: [f32; 4], i: usize, j: usize, rest: f64) -> f32 {
    libm::atan2(
        (f64::from(velocity[j]) - f64::from(velocity[i])).abs(),
        rest,
    )
    .to_degrees()
    .min(1.0) as f32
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
        angle.max(weak_pair_rate(velocity, i, j, rest))
            * elapsed
            * if velocity[j] < velocity[i] { -1.0 } else { 1.0 }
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

fn physical_axes(orientation: Orientation) -> [[f64; 3]; 2] {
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

/// Fit an eligible full support patch; otherwise retain the authored free
/// angular response and contact contribution in squared-shortening units.
/// The impact branch retains its velocity guard, weak response, pair selection
/// and existing geometric-direction policy. Magnitude and its shortening gate
/// share the same scalar clock; direction stays geometric. See
/// docs/grapefruit-playtest.md.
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
    if frame.java_bug_fixes
        && let Some(normal) = frame.support_normal
    {
        let (pitch, roll) = supported_alignment(frame.orientation, normal);
        return (pitch * frame.signs[0], roll * frame.signs[1]);
    }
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
        let magnitude = ((rotation / 0.017_453_292_519_943_295) as f32).max(
            if frame.java_bug_fixes {
                weak_pair_rate(vertical_velocity, i, j, rest)
            } else {
                1.0
            } * elapsed,
        );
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
            applied: f64::from(magnitude * sign * frame.signs[axis]),
            support_fit: false,
        });
        magnitude * sign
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

/// A continuing full patch on one plane constrains the body's normal. Preserve
/// heading and choose the plane orientation/Euler representation nearest the
/// current car, so roof support does not turn into an automatic upright reset.
/// This is positional fitting, not angular momentum or a timestep-dependent gain.
fn supported_alignment(orientation: Orientation, normal: [f32; 3]) -> (f32, f32) {
    let (sh, ch) = (
        f64::from(sin(orientation.heading)),
        f64::from(cos(orientation.heading)),
    );
    let (sr, cr) = (
        f64::from(sin(orientation.roll)),
        f64::from(cos(orientation.roll)),
    );
    let (sp, cp) = (
        f64::from(sin(orientation.pitch)),
        f64::from(cos(orientation.pitch)),
    );
    let [nx, ny, nz] = normal.map(f64::from);
    let local = [nx * ch + nz * sh, ny, -nx * sh + nz * ch];
    let current = [-sr, cr * cp, cr * sp];
    let polarity = if local
        .into_iter()
        .zip(current)
        .map(|(a, b)| a * b)
        .sum::<f64>()
        < 0.0
    {
        -1.0
    } else {
        1.0
    };
    let [x, y, z] = local.map(|v| v * polarity);
    let branch = if cr < 0.0 { -1.0 } else { 1.0 };
    let roll = libm::atan2(-x, branch * libm::hypot(y, z)).to_degrees();
    let pitch = libm::atan2(branch * z, branch * y).to_degrees();
    let delta = |target: f64, current: f32| {
        ((target - f64::from(current) + 180.0).rem_euclid(360.0) - 180.0) as f32
    };
    let result = (
        delta(pitch, orientation.pitch),
        delta(roll, orientation.roll),
    );
    #[cfg(test)]
    for (axis, pair, angle) in [(0, [0, 2], result.0), (1, [0, 1], result.1)] {
        super::contact_trace::record_alignment(super::contact_trace::AlignmentSample {
            axis,
            pair,
            free: 0.0,
            contact: f64::from(angle),
            geometric: f64::from(angle),
            motion: 0.0,
            applied: f64::from(angle),
            support_fit: true,
        });
    }
    result
}

/// Continuous form of Java's compression angle, before integer narrowing.
/// The weak unequal-velocity response is applied after composing rate/contact.
fn compression_radians(shortening: f64) -> f64 {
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

/// Preserve Java's candidate magnitude, equality guard and pair selection, but
/// choose contact direction toward the projected edge. This is a source bug
/// repair, not an angular clock conversion. The source fixture demonstrates a
/// rear pair being projected upward while its channel ordering turns it down.
/// Free motion and projections which do not shorten the pair keep their sign.
pub(super) fn corrected_source_alignment(
    geometry: Geometry,
    vertical_velocity: [f32; 4],
    free: [[f32; 4]; 3],
    corrected: [[f32; 4]; 3],
    frame: AlignmentFrame,
) -> (f32, f32) {
    if frame.java_bug_fixes
        && let Some(normal) = frame.support_normal
    {
        let (pitch, roll) = supported_alignment(frame.orientation, normal);
        return (pitch * frame.signs[0], roll * frame.signs[1]);
    }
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
        if candidate.abs() > 0.0 && squared(corrected_edge) < squared(free_edge) {
            let direction = projection_direction(edge(frame.start), corrected_edge, axes[axis]);
            if direction != 0.0 {
                *candidate = candidate.abs() * direction.signum() as f32 * frame.signs[axis];
            }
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
    fn per_wheel_support_distinguishes_landing_separation_and_clearance() {
        let before = [[0.0; 4], [250.0, 249.0, 230.0, 250.0], [0.0; 4]];
        let after = [[0.0; 4], [250.0, 250.0, 231.0, 249.0], [0.0; 4]];
        let support: Vec<_> = supporting_wheels(after, Some(before), &[])
            .into_iter()
            .collect();
        assert_eq!(support, [true, true, false, false]);
        assert!(supported(after, before, &[]));
        let rising = [[0.0; 4], [249.0; 4], [0.0; 4]];
        assert!(near_support(rising, &[]));
        assert!(!supported(rising, [[0.0; 4], [250.0; 4], [0.0; 4]], &[]));
    }

    #[test]
    fn body_following_converges_per_update_without_overshooting_or_long_way_turns() {
        for (start, target) in [(30.0, 0.0), (-90.0, 45.0), (359.0, 5.0)] {
            let mut current = start;
            let mut previous = f32::INFINITY;
            for _ in 0..12 {
                current = follow_orientation(current, target);
                let error = ((target - current + 180.0).rem_euclid(360.0) - 180.0).abs();
                assert!(error <= previous);
                previous = error;
            }
            assert_eq!(current, target);
        }
        assert_eq!(follow_orientation(30.0, 0.0), 13.0);
        assert_eq!(follow_orientation(2.0, 0.0), 0.0);
        assert_eq!(follow_orientation(359.0, 5.0), 4.0);
    }

    #[test]
    fn moving_body_target_lag_shrinks_with_simulation_resolution() {
        for rate in [20.0_f32, 60.0, 90.0] {
            for divisions in [1_u16, 2, 6, 12, 24] {
                let increment = rate / f32::from(divisions);
                let mut target = 0.0;
                let mut visual = 0.0;
                // e_next=max((e_previous+increment)/2-2,0), so a target
                // ramp starting at rest cannot exceed max(increment-4,0).
                // Unlike a time-constant servo, this pose discrepancy tends
                // to zero as the physical update gets finer.
                let bound = (increment - 4.0).max(0.0);
                for _ in 0..10 * divisions {
                    target += increment;
                    visual = follow_orientation(visual, target);
                    let error = ((target - visual + 180.0).rem_euclid(360.0) - 180.0).abs();
                    let roundoff = 8.0 * f32::EPSILON * (target.abs() + 360.0);
                    assert!(
                        error <= bound + roundoff,
                        "rate={rate} divisions={divisions}: body lag {error} exceeds the per-update bound {bound}"
                    );
                }
            }
        }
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
    fn experimental_passive_response_converges_to_rest_from_both_directions() {
        let geometry = Geometry {
            keyx: [100, -100, 100, -100],
            keyz: [150, 150, -150, -150],
            grat: 40,
        };
        for pitch in [-25.0, 0.0, 25.0, 180.0] {
            for direction in [-1.0, 1.0] {
                let pose = Orientation {
                    heading: 0.0,
                    roll: 0.0,
                    pitch,
                };
                let mut previous = f32::INFINITY;
                for epsilon in [0.1, 0.001, 0.00001, 0.000_000_1] {
                    let velocity = [0.0, 0.0, epsilon * direction, epsilon * direction];
                    let (response, roll) = free_alignment(geometry, velocity, pose, 1.0);
                    assert_eq!(roll, 0.0);
                    assert!(
                        response.abs() < previous,
                        "pitch={pitch} sign={direction} residual={epsilon}: response did not diminish: {response} versus {previous}"
                    );
                    previous = response.abs();
                }
                assert!(
                    previous < 0.01,
                    "vanishing relative motion retained a finite passive turn: {previous}"
                );
                assert_eq!(free_alignment(geometry, [0.0; 4], pose, 1.0), (0.0, 0.0));
            }
        }
    }

    #[test]
    fn weak_turn_uses_geometric_motion_instead_of_an_absolute_velocity_threshold() {
        let geometry = Geometry {
            keyx: [100, -100, 100, -100],
            keyz: [150, 150, -150, -150],
            grat: 40,
        };
        let pose = Orientation {
            heading: 0.0,
            roll: 0.0,
            pitch: 0.0,
        };
        // For a level, expanding edge the compression angle is zero. Its weak
        // turn is bounded by the edge's change in slope over an authored update.
        let velocity = [0.0, 0.0, 0.1, 0.1];
        let actual = free_alignment(geometry, velocity, pose, 1.0).0;
        let slope_angle = (0.1_f64 / 300.0).atan().to_degrees() as f32;
        assert!((actual - slope_angle).abs() < 0.00001);
        let large = Geometry {
            keyx: geometry.keyx.map(|v| v * 2),
            keyz: geometry.keyz.map(|v| v * 2),
            grat: geometry.grat * 2,
        };
        assert_eq!(
            free_alignment(large, velocity.map(|v| v * 2.0), pose, 1.0).0,
            actual
        );
        assert_eq!(
            free_alignment(geometry, [0.0, 0.0, 20.0, 20.0], pose, 1.0).0,
            1.0,
            "substantial motion must retain the source's one-degree weak response"
        );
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
            support_normal: None,
            java_bug_fixes: true,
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
                    support_normal: None,
                    java_bug_fixes: true,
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
    #[test]
    fn full_support_normal_fit_preserves_heading_and_the_existing_upside() {
        for heading in [0.0, 37.5, 90.0, 180.0, 271.25] {
            for (roll, pitch) in [
                (0.0, 22.0),
                (180.0, 0.0),
                (0.0, 180.0),
                (-175.0, 165.0),
                (35.0, 80.0),
                (-80.0, -60.0),
            ] {
                let frame = Orientation {
                    heading,
                    roll,
                    pitch,
                };
                for normal in [
                    [0.0, 1.0, 0.0],
                    [0.0, cos(30.0), sin(30.0)],
                    [-sin(15.0), cos(15.0), 0.0],
                ] {
                    let (dp, dr) = supported_alignment(frame, normal);
                    let axis = |r: f32, p: f32| {
                        let (sr, cr) = (
                            f64::from(r).to_radians().sin(),
                            f64::from(r).to_radians().cos(),
                        );
                        let (sp, cp) = (
                            f64::from(p).to_radians().sin(),
                            f64::from(p).to_radians().cos(),
                        );
                        let (sh, ch) = (
                            f64::from(heading).to_radians().sin(),
                            f64::from(heading).to_radians().cos(),
                        );
                        [-sr * ch - cr * sp * sh, cr * cp, -sr * sh + cr * sp * ch]
                    };
                    let before = axis(roll, pitch);
                    let after = axis(roll + dr, pitch + dp);
                    let dot = |a: [f64; 3], b: [f64; 3]| {
                        a.into_iter().zip(b).map(|(a, b)| a * b).sum::<f64>()
                    };
                    let normal = normal.map(f64::from);
                    let alignment = dot(after, normal) / libm::sqrt(dot(normal, normal));
                    assert!(
                        (alignment.abs() - 1.0).abs() < 0.00001,
                        "{heading} {roll} {pitch}: plane normal not fitted"
                    );
                    assert!(
                        dot(before, after) >= -0.00001,
                        "{heading} {roll} {pitch}: support flipped the car's upside"
                    );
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
                support_normal: None,
                java_bug_fixes: false,
            },
        )
    }

    #[test]
    fn scaling_alone_does_not_fit_a_support_plane() {
        let (geometry, mut frame) = frame(30.0);
        frame.support_normal = Some([0.0, 1.0, 0.0]);
        for fixes in [false, true] {
            frame.java_bug_fixes = fixes;
            let (pitch, roll) =
                experimental_alignment(geometry, [0.0; 4], frame.start, frame.start, 0.25, frame);
            assert!(pitch.abs() < 0.001);
            let expected = if fixes { -30.0 } else { 0.0 };
            assert!((roll - expected).abs() < 0.001);
        }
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
            if fixes {
                assert!(roll > 0.0 && roll < 0.001);
            } else {
                assert!((roll - h).abs() < f32::EPSILON);
            }
        }
    }
}
