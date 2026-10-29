//! Layered cloud rings from [Medium.newclouds](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L992).
//! Java used Math.random; a separate visual seed makes previews reproducible
//! without consuming authoritative simulation randomness.
use super::{JavaRandom, snapped_color};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cloud {
    /// Cloud-layer coordinates, before expanding the source's 1:20 projection.
    pub center: [i32; 2],
    pub rings: [[[i32; 3]; 12]; 3],
    pub colors: [[[u8; 3]; 6]; 2],
    pub underside: [u8; 3],
}

#[allow(
    clippy::approx_constant,
    reason = "Retain the source cloud outline coefficients"
)]
const DIRECTIONS: [[f64; 2]; 12] = [
    [0.3826, 0.9238],
    [0.7071, 0.7071],
    [0.9238, 0.3826],
    [0.9238, -0.3826],
    [0.7071, -0.7071],
    [0.3826, -0.9238],
    [-0.3826, -0.9238],
    [-0.7071, -0.7071],
    [-0.9238, -0.3826],
    [-0.9238, 0.3826],
    [-0.7071, 0.7071],
    [-0.3826, 0.9238],
];

/// Bounds are `[min_x, max_x, min_z, max_z]` in source world centimetres.
#[must_use]
#[allow(
    clippy::needless_range_loop,
    reason = "Retain source in-place smoothing and layered coordinate order"
)]
pub fn clouds(
    seed: u32,
    bounds: [i32; 4],
    color: [u8; 3],
    sky: [u8; 3],
    sky_blend: u8,
    snap: [i16; 3],
) -> Vec<Cloud> {
    let [min_x, max_x, min_z, max_z] = bounds.map(|v| v / 20);
    let (min_x, max_x, min_z, max_z) = (
        min_x - 10_000,
        max_x + 10_000,
        min_z - 10_000,
        max_z + 10_000,
    );
    // Bound allocations for custom stages with extremely large coordinates.
    let count = ((i64::from(max_x - min_x) * i64::from(max_z - min_z)) / 16_666_667).clamp(0, 1024)
        as usize;
    let blend = i32::from(sky_blend.min(10));
    let underside = snapped_color(
        std::array::from_fn(|c| {
            ((i32::from(sky[c]) * blend + i32::from(color[c])) / (blend + 1)) as u8
        }),
        snap,
    );
    let mut random = JavaRandom::new(seed);
    (0..count)
        .map(|_| {
            let center = [
                (f64::from(min_x) + f64::from(max_x - min_x) * random.next()) as i32,
                (f64::from(min_z) + f64::from(max_z - min_z) * random.next()) as i32,
            ];
            let size = (0.25 + random.next() * 1.25) as f32;
            let mut rings = [[[0; 3]; 12]; 3];
            for (k, [x, z]) in DIRECTIONS.into_iter().enumerate() {
                let radius = ((200.0 + random.next() * 700.0) * f64::from(size)) as f32;
                rings[0][k] = [
                    (f64::from(radius) * x) as i32,
                    ((25.0 - random.next() * 50.0) * f64::from(size)) as i32,
                    (f64::from(radius) * z) as i32,
                ];
            }
            for k in 0..12 {
                for axis in 0..3 {
                    rings[0][k][axis] =
                        ((rings[0][(k + 11) % 12][axis] + rings[0][(k + 1) % 12][axis]) / 2
                            + rings[0][k][axis])
                            / 2;
                }
            }
            for k in 0..12 {
                let expand = (1.2 + 0.6 * random.next()) as f32;
                rings[1][k] = [
                    (rings[0][k][0] as f32 * expand) as i32,
                    (f64::from(rings[0][k][1]) - 100.0 * random.next()) as i32,
                    (rings[0][k][2] as f32 * expand) as i32,
                ];
                let expand = (1.1 + 0.3 * random.next()) as f32;
                rings[2][k] = [
                    (rings[1][k][0] as f32 * expand) as i32,
                    (f64::from(rings[1][k][1]) - 240.0 * random.next()) as i32,
                    (rings[1][k][2] as f32 * expand) as i32,
                ];
            }
            for k in 0..12 {
                for ring in &mut rings[1..] {
                    ring[k][1] =
                        ((ring[(k + 11) % 12][1] + ring[(k + 1) % 12][1]) / 2 + ring[k][1]) / 2;
                }
            }
            let mut colors = [[[0; 3]; 6]; 2];
            for face in 0..6 {
                let shade = [random.next(), random.next()];
                for c in 0..3 {
                    let base = f32::from(underside[c]);
                    let delta = base * 1.05 - base;
                    colors[0][face][c] =
                        (f64::from(base) + f64::from(delta) * shade[0]).clamp(0.0, 255.0) as u8;
                    colors[1][face][c] = (f64::from(base * 1.05) + f64::from(delta) * shade[1])
                        .clamp(0.0, 255.0) as u8;
                }
            }
            Cloud {
                center,
                rings,
                colors,
                underside,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_controls_color_without_removing_clouds_or_changing_their_geometry() {
        let generate = |blend| {
            clouds(
                7,
                [-15200, 4000, -8400, 39600],
                [255; 3],
                [100, 150, 200],
                blend,
                [0; 3],
            )
        };
        let white = generate(0);
        let blended = generate(3);
        assert_eq!(white.len(), 28);
        assert_eq!(blended.len(), white.len());
        assert_eq!(white[0].underside, [255; 3]);
        assert_eq!(blended[0].underside, [138, 176, 213]);
        for (a, b) in white.iter().zip(&blended) {
            assert_eq!(a.center, b.center);
            assert_eq!(a.rings, b.rings);
        }
        assert_eq!(blended, generate(3));
    }

    #[test]
    fn seeded_clouds_match_the_extracted_java_generator() {
        // Medium.newclouds, with Math.random's java.util.Random seeded to 7.
        // First and last clouds verify ordered smoothing and RNG consumption
        // through the whole field, independently of the Rust implementation.
        let field = clouds(
            7,
            [-15200, 4000, -8400, 39600],
            [255; 3],
            [100, 150, 200],
            3,
            [0; 3],
        );
        for (index, center, rings, colors) in [
            (
                0,
                [4555, 6361],
                [[115, 0, 430], [195, -51, 731], [240, -239, 902]],
                [[138, 176, 213], [147, 188, 228]],
            ),
            (
                27,
                [6707, 3943],
                [[79, -3, 259], [96, -30, 317], [128, -201, 422]],
                [[142, 181, 220], [149, 190, 230]],
            ),
        ] {
            let cloud = &field[index];
            assert_eq!(cloud.center, center);
            assert_eq!(cloud.rings.map(|ring| ring[0]), rings);
            assert_eq!(cloud.colors.map(|colors| colors[0]), colors);
        }
    }
}
