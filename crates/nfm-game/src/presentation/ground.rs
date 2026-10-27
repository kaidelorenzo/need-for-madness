//! Decorative ground patches, following Java's scattered octagon construction.
//! [Medium.newpolys/groundpolys](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L745).
//! Separate base, shoulder and center batches preserve painter ordering without
//! lifting geometry or leaving a grid of base-colored cell boundaries.
use super::stage_ground_palette;
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use nfm_sim::race::Track;

const SPACING: f32 = 12.0;

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn scenery_ground_mesh(center: Vec2, size: Vec2, track: &Track) -> [Mesh; 3] {
    let palette = stage_ground_palette(track);
    let min = center - size / 2.0;
    let columns = (size.x / SPACING).ceil().max(1.0) as u32;
    let rows = (size.y / SPACING).ceil().max(1.0) as u32;
    let mut random = fastrand::Rng::with_seed(u64::from(track.scenery.mountain_seed));
    // Scatter centers first, as in Java. Patches may overlap their neighbors:
    // the grid chooses their density, never their visible outlines.
    let centers = (0..rows)
        .flat_map(|z| (0..columns).map(move |x| (x, z)))
        .map(|(x, z)| {
            min + Vec2::new(
                x as f32 * SPACING + random.f32() * 10.0 - 5.0,
                z as f32 * SPACING + random.f32() * 10.0 - 5.0,
            )
        })
        .collect::<Vec<_>>();
    let mut outer = Vec::new();
    let mut inner = Vec::new();
    for center in centers {
        let scale = 0.3 + 1.6 * random.f32();
        let diagonal = std::f32::consts::FRAC_1_SQRT_2;
        let directions = [
            Vec2::Y,
            Vec2::splat(diagonal),
            Vec2::X,
            Vec2::new(diagonal, -diagonal),
            -Vec2::Y,
            Vec2::splat(-diagonal),
            -Vec2::X,
            Vec2::new(-diagonal, diagonal),
        ];
        let mut outline =
            directions.map(|direction| direction * (1.0 + random.f32() * 7.6) * scale);
        let mut expanded = outline;
        // Java smooths the outline in place, then expands each outer vertex
        // independently. There is no square boundary or gradient back to a cell.
        for k in 0..8 {
            outline[k] = (outline[(k + 7) % 8] + outline[(k + 1) % 8]) * 0.25 + outline[k] * 0.5;
            expanded[k] = outline[k] * (1.1 + random.f32() * 0.8);
        }
        append_patch(&mut outer, expanded.map(|p| p + center));
        append_patch(&mut inner, outline.map(|p| p + center));
    }
    let lo = min - Vec2::splat(20_000.0);
    let hi = min + Vec2::new(columns as f32, rows as f32) * SPACING + Vec2::splat(20_000.0);
    let base = vec![
        [lo.x, -0.05, lo.y],
        [lo.x, -0.05, hi.y],
        [hi.x, -0.05, hi.y],
        [lo.x, -0.05, lo.y],
        [hi.x, -0.05, hi.y],
        [hi.x, -0.05, lo.y],
    ];
    let shoulder = std::array::from_fn(|c| u8::midpoint(palette.base[c], palette.patch[c]));
    // Same-layer patches share a color, so overlapping coplanar triangles
    // cannot shimmer between slightly different random shades. Java's optional
    // 0–3% per-patch brightness noise is deliberately omitted.
    [
        (base, palette.base),
        (outer, shoulder),
        (inner, palette.patch),
    ]
    .map(|(positions, rgb)| {
        let color = Color::srgb_u8(rgb[0], rgb[1], rgb[2])
            .to_linear()
            .to_f32_array();
        let colors = vec![color; positions.len()];
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_computed_normals()
    })
}

fn append_patch(positions: &mut Vec<[f32; 3]>, outline: [Vec2; 8]) {
    let coordinates = outline
        .iter()
        .flat_map(|p| [f64::from(p.x), f64::from(p.y)])
        .collect::<Vec<_>>();
    let indices = earcutr::earcut(&coordinates, &[], 2).expect("finite ground octagon");
    for triangle in indices.as_chunks::<3>().0 {
        let [a, mut b, mut c] = triangle.map(|index| outline[index]);
        if (b - a).perp_dot(c - a) > 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        positions.extend([a, b, c].map(|p| [p.x, -0.05, p.y]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    #[test]
    fn scattered_patches_cross_density_cells_instead_of_preserving_grid_seams() {
        let [_, _, centers] =
            scenery_ground_mesh(Vec2::splat(100.0), Vec2::splat(200.0), &Track::default());
        let Some(VertexAttributeValues::Float32x3(positions)) =
            centers.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("patch positions");
        };
        let crosses_cell = positions.as_chunks::<3>().0.iter().any(|triangle| {
            let min = triangle.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
            let max = triangle
                .iter()
                .map(|p| p[0])
                .fold(f32::NEG_INFINITY, f32::max);
            let boundary = ((min / SPACING).floor() + 1.0) * SPACING;
            min < boundary - 0.01 && max > boundary + 0.01
        });
        assert!(crosses_cell, "patches must not be clipped to density cells");
    }
}
