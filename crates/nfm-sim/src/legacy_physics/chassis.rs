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

/// Keep the rigid pose on the permitted side of the horizontal support planes
/// after alignment changes its shape relative to the projected wheel patch.
/// Source coordinates point down: each plane gives an upper bound on origin y.
/// Take the tightest bound, moving only as far as necessary. This does not
/// change wheel velocities, restitution, orientation or contact eligibility.
/// The base floor applies everywhere; an elevated surface constrains only the
/// wheel that contacted it in the source pass, not an infinite raised floor.
pub(super) fn supported_height(
    geometry: Geometry,
    grat: i32,
    orientation: Orientation,
    origin_y: f32,
    surfaces: [f32; 4],
) -> f32 {
    let [_, y, _] = wheel_offsets(geometry, grat, orientation);
    surfaces
        .into_iter()
        .zip(y)
        .fold(origin_y, |origin, (surface, offset)| {
            origin.min(surface - offset)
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

/// Convert constrained endpoint motion, not endpoint length, to the source
/// response interval. Only correction opposing this step's actual normal travel
/// enters that motion; excess correction remains positional.
/// Evaluate the closest pair separation over the interval so compression followed
/// by re-expansion is not missed. This changes neither wheel velocities nor RNG.
#[allow(
    clippy::float_cmp,
    reason = "Preserve Java's exact equal-wheel-velocity eligibility test"
)]
pub(super) fn motion_alignment(
    geometry: Geometry,
    velocity: [f32; 4],
    start: [[f32; 4]; 3],
    free: [[f32; 4]; 3],
    corrected: [[f32; 4]; 3],
    elapsed: f32,
) -> (f32, f32) {
    let mut authored = start;
    for wheel in 0..4 {
        let displacement: [f64; 3] =
            std::array::from_fn(|axis| f64::from(free[axis][wheel] - start[axis][wheel]));
        let correction: [f64; 3] =
            std::array::from_fn(|axis| f64::from(corrected[axis][wheel] - free[axis][wheel]));
        let length_squared = correction.into_iter().map(|v| v * v).sum::<f64>();
        // Only correction opposing this step's actual normal travel belongs
        // to its constrained motion. The remainder (including excess overlap
        // or speculative reach) stays positional, rather than becoming a large
        // velocity when divided by a small dt.
        let portion = if length_squared > 0.0 {
            (-displacement
                .into_iter()
                .zip(correction)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                / length_squared)
                .clamp(0.0, 1.0)
        } else {
            0.0
        };
        for axis in 0..3 {
            authored[axis][wheel] +=
                ((displacement[axis] + correction[axis] * portion) / f64::from(elapsed)) as f32;
        }
    }
    let candidate = |i: usize, j: usize, key: [i32; 4]| {
        if velocity[i] == velocity[j] {
            return 0.0;
        }
        let edge: [f64; 3] = std::array::from_fn(|axis| f64::from(start[axis][i] - start[axis][j]));
        let motion: [f64; 3] = std::array::from_fn(|axis| {
            f64::from(authored[axis][i] - authored[axis][j]) - edge[axis]
        });
        let dot = |a: [f64; 3], b: [f64; 3]| a.into_iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let speed_squared = dot(motion, motion);
        let closest = if speed_squared > 0.0 {
            (-dot(edge, motion) / speed_squared).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let separation = std::array::from_fn(|axis| edge[axis] + motion[axis] * closest);
        let ratio =
            libm::sqrt(dot(separation, separation)) / f64::from(key[i].abs() + key[j].abs());
        angle_response(velocity[j], velocity[i], ratio, elapsed)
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

/// Evaluate Java's four compression candidates and strongest-pair selection.
/// `elapsed=1` retains its exact source narrowing; configured responses integrate
/// the same authored-interval angle over elapsed time.
/// [Java calculation](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1270).
pub(super) fn source_alignment(
    geometry: Geometry,
    vertical_velocity: [f32; 4],
    points: [[f32; 4]; 3],
    elapsed: f32,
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
        elapsed,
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
        elapsed,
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
        elapsed,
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
        elapsed,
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
    elapsed: f32,
) -> f32 {
    if a == b {
        return 0.0;
    }
    let dx = x[i] - x[j];
    let dy = y[i] - y[j];
    let dz = z[i] - z[j];
    let ratio =
        libm::sqrt(f64::from(dz * dz + dy * dy + dx * dx)) / f64::from(key[i].abs() + key[j].abs());
    angle_response(a, b, ratio, elapsed)
}

#[allow(
    clippy::float_cmp,
    reason = "Java explicitly suppresses rotation when the two stored wheel velocities are equal"
)]
fn angle_response(a: f32, b: f32, ratio: f64, elapsed: f32) -> f32 {
    if a == b {
        return 0.0;
    }
    let sign = if a < b { -1 } else { 1 };
    if ratio >= 0.9998 {
        sign as f32 * elapsed
    } else {
        // Java narrows the double candidate directly, before selecting the
        // strongest pair. An intermediate float can round across an integer.
        ((libm::acos(ratio) / 0.017_453_292_519_943_295 * f64::from(sign)) as i32 as f32) * elapsed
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
            let correction = wheel_angle(a, b, &x, &y, &compressed, 0, 2, key, 1.0);
            let drift = wheel_angle(a, b, &x, &y, &rigid, 0, 2, key, 1.0);
            assert!((correction - sign).abs() < f32::EPSILON);
            assert!((drift - sign).abs() < f32::EPSILON);
        }
        assert_eq!(
            wheel_angle(1.0, 1.0, &x, &y, &compressed, 0, 2, key, 1.0),
            0.0
        );
    }

    #[test]
    fn constant_endpoint_velocity_has_the_same_authored_angular_response() {
        let geometry = crate::car::CarDefinition::tornado().geometry();
        let velocity = [143.0, -75.0, 143.0, -75.0];
        for roll in [8.0, 20.0, 40.0, 60.0, 85.0] {
            let start = wheel_offsets(
                geometry,
                geometry.grat,
                Orientation {
                    heading: 0.0,
                    pitch: 0.0,
                    roll,
                },
            );
            let moved = |dt| {
                let mut points = start;
                for (y, speed) in points[1].iter_mut().zip(velocity) {
                    *y += speed * dt;
                }
                points
            };
            let reference =
                motion_alignment(geometry, velocity, start, moved(1.0), moved(1.0), 1.0);
            for hz in [20, 21, 59, 60, 120, 144, 240] {
                let dt = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
                let free = moved(dt);
                let actual = motion_alignment(geometry, velocity, start, free, free, dt);
                assert!((actual.0 / dt - reference.0).abs() < 0.001);
                assert!((actual.1 / dt - reference.1).abs() < 0.001);
            }
        }
    }

    #[test]
    fn nearly_rigid_fallback_accumulates_over_time_instead_of_tick_count() {
        let x = [0.0; 4];
        let y = [0.0; 4];
        let rigid = [100.0, 0.0, -100.0, 0.0];
        let key = [100, 100, -100, -100];
        for hz in [20, 21, 59, 60, 120, 144, 240] {
            let dt = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
            let mut accumulated = 0.0;
            for _ in 0..hz * 4 {
                accumulated += wheel_angle(1.0, 0.0, &x, &y, &rigid, 0, 2, key, dt);
            }
            assert!(
                (accumulated - 4.0 * crate::race::LEGACY_UPDATES_PER_SECOND).abs() < 0.01,
                "{hz} Hz fallback accumulated {accumulated}"
            );
        }
    }

    /// Controlled free-flight pairs isolate normalization from contact timing,
    /// floor projection, origin reconstruction, restitution and visual lag.
    #[test]
    #[ignore = "local compression response analysis; values are observations, not parity targets"]
    fn report_between_contact_rotation_response() {
        let geometry = crate::car::CarDefinition::tornado().geometry();
        let velocity = [143.0, -75.0, 143.0, -75.0];
        for roll in [85.0, 60.0, 40.0, 20.0, 8.0] {
            let original = wheel_offsets(
                geometry,
                geometry.grat,
                Orientation {
                    heading: 0.0,
                    pitch: 0.0,
                    roll,
                },
            );
            let moved = |dt| {
                let mut points = original;
                for (y, speed) in points[1].iter_mut().zip(velocity) {
                    *y += speed * dt;
                }
                points
            };
            let authored = source_alignment(geometry, velocity, moved(1.0), 1.0).1;
            for hz in [21, 60, 120, 240] {
                let dt = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
                let points = moved(dt);
                let normalized =
                    motion_alignment(geometry, velocity, original, points, points, dt).1 / dt;
                let [x, y, z] = points;
                let distance = (x[0] - x[1]).hypot(y[0] - y[1]).hypot(z[0] - z[1]);
                let ratio = distance / (geometry.keyx[0].abs() + geometry.keyx[1].abs()) as f32;
                println!(
                    "PAIR_RESPONSE roll={roll} hz={hz} ratio={ratio:.6} motion_degrees_per_authored_update={normalized:.3} java_authored_displacement_response={authored:.3}"
                );
            }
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
