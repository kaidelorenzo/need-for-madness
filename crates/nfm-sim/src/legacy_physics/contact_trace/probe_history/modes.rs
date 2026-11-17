//! Diagnostic least-squares split of centered residual into rigid angular travel
//! and its orthogonal deformation. No runtime angular response is replaced.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Component {
    All,
    Rigid,
    Deformation,
}
type Points = [[f32; 4]; 3];
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn tangent(points: Points, residual: Points) -> [[f64; 3]; 4] {
    let mean: [f64; 3] = points.map(|a| a.into_iter().map(f64::from).sum::<f64>() / 4.0);
    let arms: [[f64; 3]; 4] =
        std::array::from_fn(|k| std::array::from_fn(|a| f64::from(points[a][k]) - mean[a]));
    // Normal equations for min sum |omega x arm_i - residual_i|².
    // A non-collinear rigid layout makes the inertia-shaped Gram matrix invertible.
    let matrix: [[f64; 3]; 3] = std::array::from_fn(|a| {
        std::array::from_fn(|b| {
            arms.iter()
                .map(|r| {
                    if a == b {
                        dot(*r, *r) - r[a] * r[b]
                    } else {
                        -r[a] * r[b]
                    }
                })
                .sum()
        })
    });
    let rhs: [f64; 3] = std::array::from_fn(|a| {
        arms.iter()
            .enumerate()
            .map(|(k, r)| cross(*r, std::array::from_fn(|b| f64::from(residual[b][k])))[a])
            .sum()
    });
    let determinant = dot(matrix[0], cross(matrix[1], matrix[2]));
    assert!(
        determinant.is_finite() && determinant > 0.0,
        "non-collinear probe layout required"
    );
    let omega = [
        dot(rhs, cross(matrix[1], matrix[2])) / determinant,
        dot(matrix[0], cross(rhs, matrix[2])) / determinant,
        dot(matrix[0], cross(matrix[1], rhs)) / determinant,
    ];
    arms.map(|r| cross(omega, r))
}
#[expect(
    clippy::cast_possible_truncation,
    reason = "Diagnostic projection returns to existing f32 probe storage"
)]
pub(crate) fn filter(points: Points, residual: Points, component: Component) -> Points {
    if matches!(component, Component::All) {
        return residual;
    }
    let rigid = tangent(points, residual);
    std::array::from_fn(|a| {
        std::array::from_fn(|k| match component {
            Component::All => unreachable!(),
            Component::Rigid => rigid[k][a] as f32,
            Component::Deformation => (f64::from(residual[a][k]) - rigid[k][a]) as f32,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const POINTS: Points = [
        [-100.0, 100.0, -100.0, 100.0],
        [0.0; 4],
        [150.0, 150.0, -150.0, -150.0],
    ];
    #[test]
    fn probe_modes_retain_rotational_tangents_and_remove_axial_and_diagonal_strain() {
        for residual in [
            [[0.0; 4], [30.0, -30.0, 30.0, -30.0], [0.0; 4]],
            [[0.0; 4], [30.0, 30.0, -30.0, -30.0], [0.0; 4]],
            [
                [15.0, 15.0, -15.0, -15.0],
                [0.0; 4],
                [10.0, -10.0, 10.0, -10.0],
            ],
        ] {
            let rigid = filter(POINTS, residual, Component::Rigid);
            let deformation = filter(POINTS, residual, Component::Deformation);
            for a in 0..3 {
                for k in 0..4 {
                    assert!((rigid[a][k] - residual[a][k]).abs() < 1e-5);
                    assert!(deformation[a][k].abs() < 1e-5);
                }
            }
        }
        for residual in [POINTS, [[0.0; 4], [30.0, -30.0, -30.0, 30.0], [0.0; 4]]] {
            let rigid = filter(POINTS, residual, Component::Rigid);
            assert!(rigid.into_iter().flatten().all(|v| v.abs() < 1e-5));
        }
    }
    #[test]
    fn probe_modes_are_an_orthogonal_complete_split() {
        let residual: Points = [
            [12.0, -30.0, 21.0, -3.0],
            [60.0, -15.0, -30.0, -15.0],
            [-7.0, 20.0, -16.0, 3.0],
        ];
        let rigid = filter(POINTS, residual, Component::Rigid);
        let deformation = filter(POINTS, residual, Component::Deformation);
        let mut product = 0.0_f64;
        for a in 0..3 {
            for k in 0..4 {
                assert!((rigid[a][k] + deformation[a][k] - residual[a][k]).abs() < 1e-5);
                product += f64::from(rigid[a][k]) * f64::from(deformation[a][k]);
            }
        }
        assert!(product.abs() < 1e-3);
    }

    #[test]
    fn probe_modes_do_not_depend_on_world_orientation_or_origin() {
        // An orthonormal rotation with no world-axis-aligned face.
        let rotation = [[0.6, -0.8, 0.0], [0.64, 0.48, -0.6], [0.48, 0.36, 0.8]];
        let rotate = |p: Points| -> Points {
            std::array::from_fn(|a| {
                std::array::from_fn(|k| (0..3).map(|b| rotation[a][b] * p[b][k]).sum())
            })
        };
        let mut transformed = rotate(POINTS);
        for (axis, shift) in transformed.iter_mut().zip([500.0, -300.0, 200.0]) {
            for p in axis {
                *p += shift;
            }
        }
        let residual = [
            [12.0, -30.0, 21.0, -3.0],
            [60.0, -15.0, -30.0, -15.0],
            [-7.0, 20.0, -16.0, 3.0],
        ];
        for component in [Component::Rigid, Component::Deformation] {
            let expected = rotate(filter(POINTS, residual, component));
            let actual = filter(transformed, rotate(residual), component);
            for a in 0..3 {
                for k in 0..4 {
                    assert!((actual[a][k] - expected[a][k]).abs() < 0.0001);
                }
            }
        }
    }
}
