//! Coordinate contracts, independent of the angular response chosen by the solver.
use super::{Geometry, Orientation, mean, reconstruct, reconstruct_origin, wheel_points};

// Independent scalar rotation equations, evaluated in f64. Integer angles in
// these fixtures avoid interpolation error from the runtime's degree table.
fn offset(lateral: i32, longitudinal: i32, grat: i32, pose: Orientation) -> [f64; 3] {
    let (sr, cr) = f64::from(pose.roll).to_radians().sin_cos();
    let (sp, cp) = f64::from(pose.pitch).to_radians().sin_cos();
    let (sh, ch) = f64::from(pose.heading).to_radians().sin_cos();
    let x = f64::from(lateral) * cr - f64::from(grat) * sr;
    let y = f64::from(lateral) * sr + f64::from(grat) * cr;
    let z = f64::from(longitudinal);
    [
        x * ch - (y * sp + z * cp) * sh,
        y * cp - z * sp,
        x * sh + (y * sp + z * cp) * ch,
    ]
}

#[test]
fn reconstruction_applies_translation_and_partial_projection_once() {
    let geometry = Geometry {
        keyx: [-60, 80, -60, 80],
        keyz: [90, 90, -150, -150],
        grat: 44,
    };
    let initial = Orientation {
        heading: 37.0,
        roll: 30.0,
        pitch: 20.0,
    };
    let final_pose = Orientation {
        heading: 40.0,
        roll: 26.0,
        pitch: 22.0,
    };
    for grat in [44, -50] {
        for contacts in [[true, false, false, false], [true, false, true, false]] {
            let origin = [100.0, -200.0, 300.0];
            let travel = [3.0, 8.0, -4.0];
            let start = wheel_points(geometry, grat, initial, origin);
            // An existing repair and travel-induced projection are both geometric
            // distances here. Neither is multiplied by a duration a second time.
            let repair = contacts.map(|hit| if hit { -5.0 } else { 0.0 });
            let motion = contacts.map(|hit| if hit { -7.0 } else { 0.0 });
            let corrected = std::array::from_fn(|axis| {
                std::array::from_fn(|k| {
                    start[axis][k]
                        + travel[axis]
                        + if axis == 1 {
                            repair[k] + motion[k]
                        } else {
                            0.0
                        }
                })
            });
            let rebuilt_origin = reconstruct_origin(geometry, grat, final_pose, corrected);
            let rebuilt = wheel_points(geometry, grat, final_pose, rebuilt_origin);
            for axis in 0..3 {
                let before = offset(10, -30, grat, initial)[axis];
                let after = offset(10, -30, grat, final_pose)[axis];
                let projection = if axis == 1 {
                    mean(repair) + mean(motion)
                } else {
                    0.0
                };
                let expected = f64::from(origin[axis] + travel[axis] + projection) + before - after;
                assert!((f64::from(rebuilt_origin[axis]) - expected).abs() < 0.0002);
                assert!((mean(rebuilt[axis]) - mean(corrected[axis])).abs() < 0.0002);
                for k in 0..4 {
                    let local_before =
                        offset(geometry.keyx[k], geometry.keyz[k], grat, initial)[axis];
                    let local_after =
                        offset(geometry.keyx[k], geometry.keyz[k], grat, final_pose)[axis];
                    let correction = if axis == 1 {
                        repair[k] + motion[k]
                    } else {
                        0.0
                    };
                    // Rigid rebuilding discards only zero-mean deformation.
                    let expected_residual = local_after - local_before - (after - before)
                        + f64::from(projection - correction);
                    let residual = f64::from(rebuilt[axis][k] - corrected[axis][k]);
                    assert!((residual - expected_residual).abs() < 0.0002);
                }
            }
            // A fresh rigid layout is an identity under reconstruction. There
            // is no second application of the preceding angular correction.
            let again = reconstruct_origin(geometry, grat, final_pose, rebuilt);
            for axis in 0..3 {
                assert!((again[axis] - rebuilt_origin[axis]).abs() < 0.0002);
            }
        }
    }
}

#[test]
fn partial_projection_can_reappear_as_overlap_in_both_source_and_experimental_rebuilding() {
    let geometry = Geometry {
        keyx: [-40, 40, -40, 40],
        keyz: [60, 60, -60, -60],
        grat: 12,
    };
    let pose = Orientation {
        heading: 0.0,
        roll: 0.0,
        pitch: 0.0,
    };
    // Flat points descend eight cm into a plane. Isolate positional rebuilding:
    // do not invoke compression, reflection, support fitting or flat snapping.
    for count in [1, 2, 4] {
        let mut corrected = wheel_points(geometry, 12, pose, [10.0, 246.0, -20.0]);
        for height in corrected[1].iter_mut().take(count) {
            *height = 250.0;
        }
        for origin in [
            reconstruct_origin(geometry, 12, pose, corrected),
            reconstruct(
                geometry,
                12,
                pose,
                false,
                &corrected[0],
                &corrected[1],
                &corrected[2],
            ),
        ] {
            let rebuilt = wheel_points(geometry, 12, pose, origin);
            let expected_height = match count {
                1 => 256.0_f32,
                2 => 254.0,
                4 => 250.0,
                _ => unreachable!(),
            };
            for height in rebuilt[1] {
                assert_eq!(height.to_bits(), expected_height.to_bits());
            }
        }
    }
}
