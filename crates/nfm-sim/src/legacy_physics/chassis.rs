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
    supporting_wheels(points, None, trackers).any(|supported| supported)
}

/// Grip needs current, non-separating support. Geometric overlap repair can
/// still run while a rebounding point is moving away from the surface.
pub(super) fn supported(
    points: [[f32; 4]; 3],
    previous: [[f32; 4]; 3],
    trackers: &[super::Tracker],
) -> bool {
    supporting_wheels(points, Some(previous), trackers).any(|supported| supported)
}

/// The same geometric support query for each wheel, with optional separating-motion rejection.
pub(super) fn supporting_wheels(
    points: [[f32; 4]; 3],
    previous: Option<[[f32; 4]; 3]>,
    trackers: &[super::Tracker],
) -> impl Iterator<Item = bool> + '_ {
    let [x, y, z] = points;
    let reached = |depth: f32, before: Option<f32>, reach: f32| {
        depth > -reach && before.is_none_or(|before| depth >= before)
    };
    (0..4).map(move |k| {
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

/// Follow the physical orientation over elapsed authored time. Java halves
/// the remaining error and removes another two degrees per update. Writing
/// that as `remaining + 4 = (error + 4) * 2^-time` preserves its easing while
/// avoiding a whole update's visual correction at every high-frequency tick.
/// Contact does not bypass this follower. Angles use the closest full turn.
/// [Source follower](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1438).
pub(super) fn follow_orientation(current: f32, target: f32, elapsed: f32) -> f32 {
    let error = (target - current + 180.0).rem_euclid(360.0) - 180.0;
    let remaining = ((error.abs() + 4.0) * libm::exp2f(-elapsed) - 4.0).max(0.0);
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
    experimental: bool,
) -> bool {
    height > surface - 5.0 && (!experimental || height >= surface || !separating)
}

#[derive(Clone, Copy)]
pub(super) struct AlignmentFrame {
    pub orientation: Orientation,
    /// Map source candidates onto physical pitch/roll, including inverted poses.
    pub signs: [f32; 2],
    /// Vertical wheel rates used for free integration, before contact/grip.
    pub free_velocity: [f32; 4],
    /// A continuing full patch projected onto one support plane, without walls.
    pub support_normal: Option<[f32; 3]>,
}

// Velocities retain authored-update units. Evaluate the same response curve
// for both prediction and final alignment, independently of the actual step.
fn free_pair_radians(
    geometry: Geometry,
    velocity: [f32; 4],
    orientation: Orientation,
    pair: [usize; 2],
    rest: f64,
) -> f64 {
    let [i, j] = pair;
    let dy_rate = f64::from(velocity[j]) - f64::from(velocity[i]);
    let dx = f64::from(geometry.keyx[j]) - f64::from(geometry.keyx[i]);
    let dz = f64::from(geometry.keyz[j]) - f64::from(geometry.keyz[i]);
    let dy = dx * f64::from(sin(orientation.roll)) * f64::from(cos(orientation.pitch))
        - dz * f64::from(sin(orientation.pitch));
    compression_radians(
        1.0 - (dx * dx + dz * dz + 2.0 * dy * dy_rate + dy_rate * dy_rate) / (rest * rest),
    )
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

/// Predict the passive angular increment used by `experimental_alignment`.
/// Contact tests need the same free pose; predicting it does not commit rotation.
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
        let angle =
            free_pair_radians(geometry, velocity, orientation, [i, j], rest).to_degrees() as f32;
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

/// Fit an eligible full support patch; otherwise retain the authored free
/// angular rate and impact/compression response with its square-root clock.
/// The impact branch preserves source pair signs, weak response and selection.
/// See docs/support-plane-fit.md and docs/authored-angular-rate.md.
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
    if let Some(normal) = frame.support_normal {
        let (pitch, roll) = supported_alignment(frame.orientation, normal);
        return (pitch * frame.signs[0], roll * frame.signs[1]);
    }
    let ratio_squared = |points: [[f32; 4]; 3], i: usize, j: usize, rest: f64| {
        points
            .into_iter()
            .map(|axis| {
                let difference = f64::from(axis[i]) - f64::from(axis[j]);
                difference * difference
            })
            .sum::<f64>()
            / (rest * rest)
    };
    let (sh, ch) = (
        f64::from(sin(frame.orientation.heading)),
        f64::from(cos(frame.orientation.heading)),
    );
    let (sp, cp) = (
        f64::from(sin(frame.orientation.pitch)),
        f64::from(cos(frame.orientation.pitch)),
    );
    let axes = [[ch, 0.0, sh], [-cp * sh, -sp, cp * ch]];
    let candidate = |i: usize, j: usize, key: [i32; 4], axis: usize| {
        if vertical_velocity[i] == vertical_velocity[j] {
            return 0.0;
        }
        let rest = f64::from(key[i].abs() + key[j].abs());
        let free_ratio = ratio_squared(free, i, j, rest);
        let corrected_ratio = ratio_squared(corrected, i, j, rest);
        let h = f64::from(elapsed);
        let projection_shortening = free_ratio - corrected_ratio;
        let free_rate = free_pair_radians(
            geometry,
            frame.free_velocity,
            frame.orientation,
            [i, j],
            rest,
        );
        // Subtract the unconstrained response from the projected response. This
        // geometric change is observed in the actual step, not extrapolated from
        // the authored rate curve. At h=1 this recovers the combined response.
        let contact_change = if corrected_ratio == free_ratio {
            0.0
        } else {
            compression_radians(1.0 - corrected_ratio) - compression_radians(1.0 - free_ratio)
        };
        // Motion-generated shortening is O(h), while Phi(shortening) is O(sqrt(h)).
        // This restores an O(h) turn near zero strain. Existing-overlap and
        // recovery behavior still need qualification; see coupled-contact-rotation.md.
        let contact_change = libm::sqrt(h) * contact_change;
        let rotation = h * free_rate + contact_change;
        let magnitude = ((rotation / 0.017_453_292_519_943_295) as f32)
            .max(weak_pair_rate(vertical_velocity, i, j, rest) * elapsed);
        let mut sign = if vertical_velocity[j] < vertical_velocity[i] {
            -1.0
        } else {
            1.0
        };
        if projection_shortening > 0.0 {
            let direction = projection_direction(free, corrected, i, j, axes[axis]);
            if direction != 0.0 {
                sign = direction.signum() as f32 * frame.signs[axis];
            }
        }
        #[cfg(test)]
        super::contact_trace::record_alignment(super::contact_trace::AlignmentSample {
            axis,
            pair: [i, j],
            free: (h * free_rate).to_degrees() * f64::from(sign * frame.signs[axis]),
            contact: contact_change.to_degrees() * f64::from(sign * frame.signs[axis]),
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
fn projection_direction(
    free: [[f32; 4]; 3],
    corrected: [[f32; 4]; 3],
    i: usize,
    j: usize,
    axis: [f64; 3],
) -> f64 {
    let edge = free.map(|a| f64::from(a[j]) - f64::from(a[i]));
    let change = std::array::from_fn::<_, 3, _>(|a| {
        f64::from(corrected[a][j]) - f64::from(corrected[a][i]) - edge[a]
    });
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
    let pitch = if pitch_b.abs() > pitch_a.abs() {
        pitch_b
    } else {
        pitch_a
    };
    let roll = if roll_b.abs() > roll_a.abs() {
        roll_b
    } else {
        roll_a
    };
    (pitch, roll)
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

/// Preserve the authored state when the contact pass changed only geometry.
/// A genuine velocity response retains the source-shaped point response. The
/// authored channels and rigid predictor are not linear coordinates of one
/// another, so adding their per-component difference is not an inverse mapping.
#[allow(
    clippy::float_cmp,
    reason = "Exact identity distinguishes no velocity response without suppressing small impulses"
)]
pub(super) fn resolved_vertical_velocity(
    integrated: [f32; 4],
    incoming: [f32; 4],
    outgoing: [f32; 4],
) -> [f32; 4] {
    if outgoing == incoming {
        integrated
    } else {
        outgoing
    }
}

/// Dynamic point motion from the authored passive angular law, relative to
/// the wheel-anchor centroid. Rates are centimetres per authored update.
fn angular_vertical_velocity(
    geometry: Geometry,
    pose: Orientation,
    velocity: [f32; 4],
) -> [f64; 4] {
    let inverted = |angle: f32| {
        let mut angle = angle.abs();
        while angle > 270.0 {
            angle -= 360.0;
        }
        angle.abs() > 90.0
    };
    let pitch_inverted = inverted(pose.pitch);
    let roll_inverted = inverted(pose.roll) ^ pitch_inverted;
    let (pitch, roll) = free_alignment(geometry, velocity, pose, 1.0);
    let pitch_rate = f64::from(pitch * if pitch_inverted { -1.0 } else { 1.0 }).to_radians();
    let roll_rate = f64::from(roll * if roll_inverted { -1.0 } else { 1.0 }).to_radians();
    let (sr, cr) = (f64::from(sin(pose.roll)), f64::from(cos(pose.roll)));
    let (sp, cp) = (f64::from(sin(pose.pitch)), f64::from(cos(pose.pitch)));
    let mean_x = geometry.keyx.into_iter().map(f64::from).sum::<f64>() / 4.0;
    let mean_z = geometry.keyz.into_iter().map(f64::from).sum::<f64>() / 4.0;
    std::array::from_fn(|k| {
        let x = f64::from(geometry.keyx[k]) - mean_x;
        let z = f64::from(geometry.keyz[k]) - mean_z;
        // d(R_pitch * R_roll * anchor).y/dt, relative to the anchor centroid.
        x * cr * cp * roll_rate - (x * sr * sp + z * cp) * pitch_rate
    })
}

/// Satisfy reflected floor-point motion using translation plus dynamic rotation.
/// Position repair is not angular velocity. This boundary deliberately accepts
/// neither a previous pose nor a timestep: uniform translation leaves the
/// authored angular rate (which uses wheel-rate differences) unchanged.
/// This is an experimental arcade closure, not an inertia solver.
pub(super) fn reconcile_floor_rebound(
    geometry: Geometry,
    pose: Orientation,
    impacts: [bool; 4],
    reflected_velocity: [f32; 4],
    velocity: &mut [f32; 4],
) {
    let count = impacts.into_iter().filter(|&hit| hit).count();
    if count == 0 {
        return;
    }
    let angular = angular_vertical_velocity(geometry, pose, *velocity);
    let target = (0..4)
        .filter(|&k| impacts[k])
        .map(|k| f64::from(reflected_velocity[k]) - angular[k])
        .sum::<f64>()
        / count as f64;
    let current = velocity.iter().copied().map(f64::from).sum::<f64>() / 4.0;
    // A floor reaction can push upward; never add downward adhesion.
    let shift = (target - current).min(0.0) as f32;
    for rate in velocity {
        *rate += shift;
    }
}

#[cfg(test)]
#[path = "compression_tests.rs"]
mod compression_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "characterize the authored weak angular branch near rest"]
    fn report_weak_rotation_limit() {
        let geometry = Geometry {
            keyx: [100, -100, 100, -100],
            keyz: [150, 150, -150, -150],
            grat: 40,
        };
        let pose = Orientation {
            heading: 0.0,
            roll: 0.0,
            pitch: -25.0,
        };
        for epsilon in [0.0, 0.1, 0.001, 0.00001] {
            let velocity = [-epsilon, -epsilon, -2.0 * epsilon, -2.0 * epsilon];
            let (pitch, roll) = free_alignment(geometry, velocity, pose, 1.0);
            let angular = angular_vertical_velocity(geometry, pose, velocity);
            println!(
                "epsilon={epsilon:.5} pitch_rate={pitch:.5} roll_rate={roll:.5} front_vertical_rate={:.5}",
                angular[0]
            );
        }
    }

    #[test]
    fn dynamic_point_rates_match_independent_rigid_rotation_derivatives() {
        // Deliberately asymmetric: the model origin is not the anchor centroid.
        let geometry = Geometry {
            keyx: [87, -103, 87, -103],
            keyz: [111, 111, -203, -203],
            grat: 42,
        };
        // Source inversion signs, including the exact 90/270-degree boundaries.
        for (roll, pitch, roll_sign, pitch_sign) in [
            (0.0, 0.0, 1.0, 1.0),
            (-30.0, 25.0, 1.0, 1.0),
            (90.0, -90.0, 1.0, 1.0),
            (100.0, 45.0, -1.0, 1.0),
            (-135.0, -120.0, 1.0, -1.0),
            (270.0, 270.0, 1.0, -1.0),
            (280.0, 280.0, 1.0, 1.0),
            (-450.0, 0.0, 1.0, 1.0),
        ] {
            let pose = Orientation {
                heading: 37.0,
                roll,
                pitch,
            };
            for velocity in [
                [100.0; 4],
                [-40.0, -45.0, -40.0, -45.0],
                [-20.0, 15.0, 60.0, -35.0],
            ] {
                let actual = angular_vertical_velocity(geometry, pose, velocity);
                let (dp, dr) = free_alignment(geometry, velocity, pose, 1.0);
                let offsets = |time: f64| {
                    let roll = (f64::from(roll) + f64::from(dr) * roll_sign * time).to_radians();
                    let pitch = (f64::from(pitch) + f64::from(dp) * pitch_sign * time).to_radians();
                    // Independently rotate each full anchor, then subtract the
                    // moving centroid. No production derivative helper is used.
                    let y = std::array::from_fn::<_, 4, _>(|k| {
                        let after_roll = f64::from(geometry.keyx[k]) * roll.sin()
                            + f64::from(geometry.grat) * roll.cos();
                        after_roll * pitch.cos() - f64::from(geometry.keyz[k]) * pitch.sin()
                    });
                    let center = y.into_iter().sum::<f64>() / 4.0;
                    y.map(|y| y - center)
                };
                let epsilon = 1.0e-5;
                let before = offsets(-epsilon);
                let after = offsets(epsilon);
                for k in 0..4 {
                    let expected = (after[k] - before[k]) / (2.0 * epsilon);
                    // The production trig table interpolates degree samples;
                    // the independent check uses full-precision sin/cos.
                    assert!(
                        (actual[k] - expected).abs() < 0.001 * expected.abs().max(1.0),
                        "roll={roll} pitch={pitch} wheel={k}: {} != {expected}",
                        actual[k]
                    );
                }
            }
        }
    }

    #[test]
    fn rebound_satisfies_mean_contact_rate_without_changing_angular_channels() {
        let geometry = Geometry {
            keyx: [87, -103, 87, -103],
            keyz: [111, 111, -203, -203],
            grat: 42,
        };
        for (roll, pitch) in [(-30.0, 0.0), (40.0, 25.0), (135.0, -120.0), (0.0, 0.0)] {
            let pose = Orientation {
                heading: 0.0,
                roll,
                pitch,
            };
            for impacts in [
                [true, false, true, false],
                [false, true, false, true],
                [true; 4],
            ] {
                let reflected = [-35.0, 80.0, -25.0, 80.0];
                let mut velocity = reflected;
                reconcile_floor_rebound(geometry, pose, impacts, reflected, &mut velocity);
                let angular = angular_vertical_velocity(geometry, pose, velocity);
                let count = impacts.into_iter().filter(|hit| *hit).count() as f64;
                let desired = (0..4)
                    .filter(|&k| impacts[k])
                    .map(|k| f64::from(reflected[k]))
                    .sum::<f64>()
                    / count;
                let realized = (0..4)
                    .filter(|&k| impacts[k])
                    .map(|k| f64::from(mean(velocity)) + angular[k])
                    .sum::<f64>()
                    / count;
                assert!(
                    realized <= desired + 0.001,
                    "floor response did not satisfy reflected motion: {realized} > {desired}"
                );
                assert!(mean(velocity) <= mean(reflected));
                if mean(velocity) < mean(reflected) {
                    assert!(
                        (realized - desired).abs() < 0.001,
                        "an active rebound correction must meet the reflected rate: {realized} != {desired}"
                    );
                }
                for k in 1..4 {
                    assert!(
                        ((velocity[k] - velocity[0]) - (reflected[k] - reflected[0])).abs()
                            < 0.0001,
                        "shared translation changed relative wheel response"
                    );
                }
            }
        }
    }

    #[test]
    fn per_wheel_support_distinguishes_landing_separation_and_clearance() {
        let before = [[0.0; 4], [250.0, 249.0, 230.0, 250.0], [0.0; 4]];
        let after = [[0.0; 4], [250.0, 250.0, 231.0, 249.0], [0.0; 4]];
        let support: Vec<_> = supporting_wheels(after, Some(before), &[]).collect();
        assert_eq!(support, [true, true, false, false]);
        assert!(supported(after, before, &[]));
        let rising = [[0.0; 4], [249.0; 4], [0.0; 4]];
        assert!(near_support(rising, &[]));
        assert!(!supported(rising, [[0.0; 4], [250.0; 4], [0.0; 4]], &[]));
    }

    #[test]
    fn body_following_has_the_same_elapsed_response_when_subdivided() {
        for (start, target) in [(30.0, 0.0), (-90.0, 45.0), (359.0, 5.0)] {
            let one = follow_orientation(start, target, 1.0);
            let mut divided = start;
            for _ in 0..12 {
                divided = follow_orientation(divided, target, 1.0 / 12.0);
            }
            assert!((one - divided).abs() < 0.001, "{one} vs {divided}");
        }
        assert_eq!(follow_orientation(30.0, 0.0, 1.0), 13.0);
        assert_eq!(follow_orientation(2.0, 0.0, 1.0), 0.0);
        assert_eq!(follow_orientation(30.0, 0.0, 0.0), 30.0);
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
    fn experimental_clock_keeps_projection_geometric_and_equal_velocity_guarded() {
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
        // a free-motion contribution. Rate conversion must not weaken this event.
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
            support_normal: None,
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
            assert!((actual.1 - reference.1).abs() < 0.001);
            assert_eq!(
                experimental_alignment(geometry, [10.0; 4], free, projected, dt, frame),
                (0.0, 0.0)
            );
            assert_eq!(
                experimental_alignment(geometry, [10.0, -10.0, 10.0, -10.0], free, free, dt, frame),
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
                    support_normal: None,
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
