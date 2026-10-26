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

/// Inverse of the wheel construction in Mad.drive. The wheel layout is not
/// centered on the model origin, so its complete rotated offset must be removed
/// from the projected centroid. Omitting it creates pose-dependent translation
/// on every tick even when every horizontal wheel velocity is zero.
pub(super) fn reconstruct_rigid(
    geometry: Geometry,
    grat: i32,
    orientation: Orientation,
    points: [[f32; 4]; 3],
) -> [f32; 3] {
    let mut x = geometry.keyx.map(|v| v as f32);
    let mut y = [grat as f32; 4];
    let mut z = geometry.keyz.map(|v| v as f32);
    rot(&mut x, &mut y, 0.0, 0.0, orientation.roll);
    rot(&mut y, &mut z, 0.0, 0.0, orientation.pitch);
    rot(&mut x, &mut z, 0.0, 0.0, orientation.heading);
    [
        mean(points[0]) - mean(x),
        mean(points[1]) - mean(y),
        mean(points[2]) - mean(z),
    ]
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

/// Original Mad.drive compression/minimum-degree candidates, shared by gameplay
/// and source checks. These are geometric corrections, including Java's
/// minimum one-degree correction; they are not angular velocities.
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

/// Signed orientation change caused by wheel motion and contact. Measure directions,
/// not axle shortening: compression alone has no rotation direction.
/// Movement already integrates velocity over time; this correction is not a rate.
pub(super) fn geometry_alignment(
    heading: f32,
    before: [[f32; 4]; 3],
    after: [[f32; 4]; 3],
) -> (f32, f32) {
    if before == after {
        return (0.0, 0.0);
    }
    let Some((before_pitch, before_roll)) = wheel_orientation(heading, before) else {
        return (0.0, 0.0);
    };
    let Some((after_pitch, after_roll)) = wheel_orientation(heading, after) else {
        // A collapsed axle cannot define an orientation. Leave the current pose
        // alone rather than invent a turn from atan2(0, 0).
        return (0.0, 0.0);
    };
    // Contact defines axle lines, not a new front/rear identity. A wall can
    // compress a span through zero and reverse its endpoints; that is not a
    // half-turn of the rigid chassis. Choose the closest line orientation.
    let difference = |a: f64, b: f64| ((b - a + 90.0).rem_euclid(180.0) - 90.0) as f32;
    (
        difference(before_pitch, after_pitch),
        difference(before_roll, after_roll),
    )
}

fn wheel_orientation(heading: f32, points: [[f32; 4]; 3]) -> Option<(f64, f64)> {
    // Front 0/1, rear 2/3, left 0/2, right 1/3. Axle centers reduce the
    // influence of a single wheel while retaining unequal/oblique support.
    let forward: [f64; 3] = points
        .map(|p| (f64::from(p[0]) + f64::from(p[1]) - f64::from(p[2]) - f64::from(p[3])) * 0.5);
    let lateral: [f64; 3] = points
        .map(|p| (f64::from(p[1]) + f64::from(p[3]) - f64::from(p[0]) - f64::from(p[2])) * 0.5);
    let c = f64::from(cos(heading));
    let s = f64::from(sin(heading));
    let forward_z = forward[2] * c - forward[0] * s;
    if forward[1] == 0.0 && forward_z == 0.0 {
        return None;
    }
    let pitch = libm::atan2(-forward[1], forward_z);
    // Undo heading, then pitch, in the reverse of Mad.drive's wheel rotations.
    let lateral_x = lateral[0] * c + lateral[2] * s;
    let lateral_z = lateral[2] * c - lateral[0] * s;
    let lateral_y = lateral[1] * libm::cos(pitch) + lateral_z * libm::sin(pitch);
    if lateral_x == 0.0 && lateral_y == 0.0 {
        return None;
    }
    Some((
        pitch.to_degrees(),
        libm::atan2(lateral_y, lateral_x).to_degrees(),
    ))
}

/// Fit contact displacement about the chassis origin, retaining the wheel
/// offset's moment arm. An axle direction alone cannot describe contact torque
/// when its span is vertical: compressing that span leaves its direction intact.
pub(super) fn singular_contact_alignment(
    orientation: Orientation,
    origin: [f32; 3],
    before: [[f32; 4]; 3],
    after: [[f32; 4]; 3],
) -> (f32, f32) {
    if before == after {
        return (0.0, 0.0);
    }
    let local = |points: [[f32; 4]; 3]| {
        let [mut x, mut y, mut z] =
            std::array::from_fn(|axis| points[axis].map(|point| point - origin[axis]));
        rot(&mut x, &mut z, 0.0, 0.0, -orientation.heading);
        rot(&mut y, &mut z, 0.0, 0.0, -orientation.pitch);
        [x, y, z]
    };
    let [mut bx, mut by, mut bz] = local(before);
    let [ax, mut ay, mut az] = local(after);
    let lateral =
        |p: [f32; 4]| f64::from(p[1]) + f64::from(p[3]) - f64::from(p[0]) - f64::from(p[2]);
    // Direction fitting loses the contact rotation only when a vertical span
    // shortens without gaining a transverse component. Use the chassis moment
    // arm to resolve that rank-deficient constraint; ordinary directional
    // alignment remains responsible for all nondegenerate spans.
    let roll_singular =
        lateral(bx) == 0.0 && lateral(ax) == 0.0 && lateral(ay).abs() < lateral(by).abs();
    let fit = |x: [f32; 4], y: [f32; 4], u: [f32; 4], v: [f32; 4]| {
        let mut cross = 0.0;
        let mut dot = 0.0;
        for k in 0..4 {
            cross += f64::from(x[k]) * f64::from(v[k]) - f64::from(y[k]) * f64::from(u[k]);
            dot += f64::from(x[k]) * f64::from(u[k]) + f64::from(y[k]) * f64::from(v[k]);
        }
        libm::atan2(cross, dot).to_degrees() as f32
    };
    let roll = if roll_singular {
        fit(bx, by, ax, ay)
    } else {
        0.0
    };
    rot(&mut bx, &mut by, 0.0, 0.0, roll);
    rot(&mut by, &mut bz, 0.0, 0.0, orientation.pitch);
    rot(&mut ay, &mut az, 0.0, 0.0, orientation.pitch);
    let forward =
        |p: [f32; 4]| f64::from(p[0]) + f64::from(p[1]) - f64::from(p[2]) - f64::from(p[3]);
    let pitch_singular =
        forward(bz) == 0.0 && forward(az) == 0.0 && forward(ay).abs() < forward(by).abs();
    (
        if pitch_singular {
            fit(by, bz, ay, az)
        } else {
            0.0
        },
        roll,
    )
}

// Retain the source's wheel indices and arithmetic names for parity review.
#[allow(
    clippy::too_many_arguments,
    clippy::many_single_char_names,
    clippy::float_cmp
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
    let sign = if a < b { -1 } else { 1 };
    let dx = x[i] - x[j];
    let dy = y[i] - y[j];
    let dz = z[i] - z[j];
    let ratio =
        libm::sqrt(f64::from(dz * dz + dy * dy + dx * dx)) / f64::from(key[i].abs() + key[j].abs());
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
mod tests {
    use super::*;

    fn points(heading: f32, pitch: f32, roll: f32) -> [[f32; 4]; 3] {
        let mut x = [-65.0, 65.0, -65.0, 65.0];
        let mut y = [0.0; 4];
        let mut z = [55.0, 55.0, -147.0, -147.0];
        rot(&mut x, &mut y, 0.0, 0.0, roll);
        rot(&mut y, &mut z, 0.0, 0.0, pitch);
        rot(&mut x, &mut z, 0.0, 0.0, heading);
        [x, y, z]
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
    fn contact_geometry_can_remove_excess_tilt_at_any_heading_or_inversion() {
        for heading in [0.0, 35.0, 90.0, 179.0] {
            for pitch in [17.0, 80.0, 123.0, 180.0] {
                for roll in [-35.0, 0.0, 140.0] {
                    let before = points(heading, pitch, roll);
                    let after = points(heading, pitch - 5.0, roll + 3.0);
                    let (dp, dr) = geometry_alignment(heading, before, after);
                    assert!(
                        (dp + 5.0).abs() < 0.001,
                        "pitch {heading}/{pitch}/{roll}: {dp}"
                    );
                    assert!(
                        (dr - 3.0).abs() < 0.001,
                        "roll {heading}/{pitch}/{roll}: {dr}"
                    );
                    assert_eq!(geometry_alignment(heading, before, before), (0.0, 0.0));
                }
            }
        }
    }

    #[test]
    fn compressed_collapsed_or_reversed_level_axles_do_not_invent_a_flip() {
        let before = points(0.0, 0.0, 0.0);
        for scale in [0.5, 0.0, -0.5] {
            let mut after = before;
            after[2] = after[2].map(|z| z * scale);
            assert_eq!(geometry_alignment(0.0, before, after), (0.0, 0.0));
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
}
