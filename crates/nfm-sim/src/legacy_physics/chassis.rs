//! Chassis geometry at the Java boundary: supported orientation and reconstruction.
//! [Java reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427).
#![allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
use super::{
    Geometry,
    trig::{cos, sin},
};

const MAX_INTEGRATION_ANGLE_DEGREES: f64 = 10.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Orientation {
    pub heading: f32,
    pub roll: f32,
    pub pitch: f32,
}
impl Orientation {
    fn at(self, other: Self, fraction: f32) -> Self {
        Self {
            heading: self.heading + (other.heading - self.heading) * fraction,
            roll: self.roll + (other.roll - self.roll) * fraction,
            pitch: self.pitch + (other.pitch - self.pitch) * fraction,
        }
    }
    fn inverted(self) -> bool {
        let pitch = self.pitch.abs().rem_euclid(360.0);
        pitch > 90.0 && pitch <= 270.0
    }
}

/// Integrate the reconstruction's authored translation rate over the angular
/// path, splitting its discontinuity at each inversion boundary. Contact
/// projection stays immediate; callers retain the original source-step path.
pub(super) fn drift_correction(
    geometry: Geometry,
    grat: i32,
    reconstruction_inverted: bool,
    before: Orientation,
    after: Orientation,
    dt: f32,
) -> [f32; 3] {
    let actual = drift(geometry, after, grat, reconstruction_inverted);
    if before == after {
        return actual.map(|value| value * (dt - 1.0));
    }
    let mut average = [0.0; 3];
    let delta_pitch = f64::from(after.pitch) - f64::from(before.pitch);
    let direction = delta_pitch.signum();
    let phase = (f64::from(before.pitch) - 90.0) / 180.0;
    let mut boundary = 90.0
        + 180.0
            * if delta_pitch > 0.0 {
                libm::floor(phase) + 1.0
            } else {
                libm::ceil(phase) - 1.0
            };
    // Bound numerical quadrature error, including unusually fast custom cars.
    // This is an angular integration subdivision, not a physics/event clock.
    let angular_span = f64::from((after.heading - before.heading).abs())
        + f64::from((after.roll - before.roll).abs())
        + delta_pitch.abs();
    let max_fraction = (MAX_INTEGRATION_ANGLE_DEGREES / angular_span).min(1.0);
    let mut start = 0.0;
    while start < 1.0 {
        let crossing = if delta_pitch == 0.0 {
            f64::INFINITY
        } else {
            ((boundary - f64::from(before.pitch)) / delta_pitch).max(start)
        };
        let end = crossing.min(start + max_fraction).min(1.0);
        let middle = start.midpoint(end);
        // Use one-sided endpoint values at discontinuities, chosen from the
        // interval interior, rather than giving a boundary an arbitrary weight.
        let inverted = before.at(after, middle as f32).inverted();
        let a = drift(geometry, before.at(after, start as f32), grat, inverted);
        let b = drift(geometry, before.at(after, middle as f32), grat, inverted);
        let c = drift(geometry, before.at(after, end as f32), grat, inverted);
        for axis in 0..3 {
            average[axis] += (a[axis] + 4.0 * b[axis] + c[axis]) * ((end - start) / 6.0) as f32;
        }
        start = end;
        if crossing <= end {
            boundary += 180.0 * direction;
        }
    }
    let first = drift(geometry, before, grat, before.inverted());
    let last = drift(geometry, after, grat, after.inverted());
    std::array::from_fn(|axis| average[axis] * dt + (last[axis] - first[axis]) * 0.5 - actual[axis])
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

/// Fit the projected wheel geometry directly. These are positional constraints,
/// already based on this tick's displacement, rather than angular rates.
pub(super) fn support_correction(orientation: Orientation, points: [[f32; 4]; 3]) -> (f32, f32) {
    let Orientation {
        heading,
        roll,
        pitch,
    } = orientation;
    let [x, y, z] = points;
    let forward: [f32; 3] = [x, y, z].map(|axis| (axis[0] - axis[2] + axis[1] - axis[3]) * 0.5);
    let right: [f32; 3] = [x, y, z].map(|axis| (axis[1] - axis[0] + axis[3] - axis[2]) * 0.5);
    let forward_z = forward[2] * cos(heading) - forward[0] * sin(heading);
    let target_pitch =
        libm::atan2(f64::from(-forward[1]), f64::from(forward_z)).to_degrees() as f32;
    let right_x = right[0] * cos(heading) + right[2] * sin(heading);
    let right_z = right[2] * cos(heading) - right[0] * sin(heading);
    let target_roll = libm::atan2(
        f64::from(right[1] * cos(target_pitch) + right_z * sin(target_pitch)),
        f64::from(right_x),
    )
    .to_degrees() as f32;
    (
        (target_pitch - pitch + 180.0).rem_euclid(360.0) - 180.0,
        (target_roll - roll + 180.0).rem_euclid(360.0) - 180.0,
    )
}

fn drift(geometry: Geometry, orientation: Orientation, grat: i32, inverted: bool) -> [f32; 3] {
    let Orientation {
        heading,
        roll,
        pitch,
    } = orientation;
    let mut x = geometry.keyx.map(|value| value as f32);
    let mut y = [grat as f32; 4];
    let mut z = geometry.keyz.map(|value| value as f32);
    rot(&mut x, &mut y, 0.0, 0.0, roll);
    rot(&mut y, &mut z, 0.0, 0.0, pitch);
    rot(&mut x, &mut z, 0.0, 0.0, heading);
    reconstruct(geometry, grat, orientation, inverted, &x, &y, &z)
}

/// Original Mad.drive length-compression/minimum-degree response, retained for
/// [Source-step comparisons](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1270).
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

    const GEOMETRY: Geometry = Geometry {
        keyx: [-65, 65, -65, 65],
        keyz: [55, 55, -147, -147],
        grat: 44,
    };

    #[test]
    fn reconstruction_inversion_crossings_are_independent_of_partitioning() {
        for (start, finish) in [
            (80.0, 100.0),
            (100.0, 80.0),
            (-80.0, -100.0),
            (-100.0, -80.0),
            (260.0, 280.0),
            (0.0, 720.0),
        ] {
            let before = Orientation {
                heading: 30.0,
                roll: 5.0,
                pitch: start,
            };
            let after = Orientation {
                heading: 60.0,
                roll: 35.0,
                pitch: finish,
            };
            let reference = integrated_path(before, after, 1);
            for count in [2_u16, 3, 6, 12] {
                let actual = integrated_path(before, after, count);
                for (actual, expected) in actual.into_iter().zip(reference) {
                    assert!(
                        (actual - expected).abs() < 0.01,
                        "{start}→{finish}, {count} parts: {actual} != {expected}"
                    );
                }
            }
        }
    }

    fn integrated_path(before: Orientation, after: Orientation, count: u16) -> [f32; 3] {
        let mut sum = [0.0; 3];
        for index in 0..count {
            let a = before.at(after, f32::from(index) / f32::from(count));
            let b = before.at(after, f32::from(index + 1) / f32::from(count));
            let point = drift(GEOMETRY, b, 44, a.inverted());
            let correction =
                drift_correction(GEOMETRY, 44, a.inverted(), a, b, 1.0 / f32::from(count));
            for axis in 0..3 {
                sum[axis] += point[axis] + correction[axis];
            }
        }
        sum
    }

    #[test]
    fn support_alignment_follows_the_plane_at_arbitrary_headings() {
        for heading in [0.0, 45.0, 90.0, -135.0] {
            let mut x = GEOMETRY.keyx.map(|value| value as f32);
            let mut z = GEOMETRY.keyz.map(|value| value as f32);
            let y = z.map(|value| -value * sin(30.0) / cos(30.0));
            rot(&mut x, &mut z, 0.0, 0.0, heading);
            // A large world offset must not alter the measured support angle.
            for offset in [0.0, 50_000.0] {
                let points = [x.map(|v| v + offset), y, z.map(|v| v + offset)];
                let (pitch, roll) = support_correction(
                    Orientation {
                        heading,
                        pitch: 0.0,
                        roll: 0.0,
                    },
                    points,
                );
                assert!((pitch - 30.0).abs() < 0.01, "{heading}: {pitch}");
                assert!(roll.abs() < 0.01, "{heading}: {roll}");
            }
        }
    }
}
