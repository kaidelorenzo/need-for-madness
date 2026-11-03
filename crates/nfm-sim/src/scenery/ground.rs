//! Renderer-independent reproduction of `Medium.newpolys`.
use super::{GroundPalette, JavaRandom, ground_palette};
use crate::{legacy_physics::Tracker, race::Track};

const CELL: i32 = 1_200;
const BORDER: i32 = 4_800;

#[derive(Clone, Debug, PartialEq)]
pub struct GroundPatch {
    /// Absolute Java world coordinates in centimetres.
    pub center: [i32; 2],
    /// Smoothed inner octagon offsets from `center`, in Java painter order.
    pub inner: [[i32; 2]; 8],
    /// Expanded outer octagon offsets from `center`, in Java painter order.
    pub outer: [[i32; 2]; 8],
    pub brightness: f32,
    pub max_radius: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroundField {
    pub origin: [i32; 2],
    pub columns: usize,
    pub rows: usize,
    pub palette: GroundPalette,
    /// Column-major within each row: `x + z * columns`, as in Java.
    pub patches: Vec<GroundPatch>,
}

/// Generate the decorative ground field from the same inputs and in the same
/// RNG order as `Medium.newpolys`. Presentation may rasterize or mesh this data,
/// but must preserve the outer-pass-then-inner-pass painter order.
#[must_use]
pub fn ground_polygons(track: &Track) -> GroundField {
    let palette = ground_palette(
        track.ground,
        track.scenery.texture,
        track.scenery.texture_blend,
        track.scenery.color_snap,
    );
    let bounds = bounds(track);
    generate(
        bounds,
        &track.trackers,
        i32::try_from(track.objects.len()).unwrap_or(i32::MAX),
        palette,
    )
}

fn bounds(track: &Track) -> [i32; 4] {
    let object_bounds = track
        .objects
        .iter()
        .fold(None::<[i32; 4]>, |bounds, object| {
            let [x, _, z] = object.position;
            Some(match bounds {
                None => [x, x, z, z],
                Some([min_x, max_x, min_z, max_z]) => {
                    [min_x.min(x), max_x.max(x), min_z.min(z), max_z.max(z)]
                }
            })
        });
    let fallback = object_bounds.unwrap_or([-10_000, 10_000, -10_000, 10_000]);
    std::array::from_fn(|index| track.scenery.boundaries[index].unwrap_or(fallback[index]))
}

fn generate(
    [min_x, max_x, min_z, max_z]: [i32; 4],
    trackers: &[Tracker],
    object_count: i32,
    palette: GroundPalette,
) -> GroundField {
    let seed = object_count
        .wrapping_add(palette.base.into_iter().map(i32::from).sum())
        .wrapping_mul(1_671);
    let mut random = JavaRandom::from_i64(i64::from(seed));
    let columns = usize::try_from((max_x - min_x) / CELL + 9).unwrap_or(0);
    let rows = usize::try_from((max_z - min_z) / CELL + 9).unwrap_or(0);
    let origin = [min_x - BORDER, min_z - BORDER];
    let mut centers = Vec::with_capacity(columns.saturating_mul(rows));
    for z in 0..rows {
        for x in 0..columns {
            let mut center = [
                origin[0]
                    + i32::try_from(x).unwrap_or(i32::MAX) * CELL
                    + (random.next() * 1_000.0 - 500.0) as i32,
                origin[1]
                    + i32::try_from(z).unwrap_or(i32::MAX) * CELL
                    + (random.next() * 1_000.0 - 500.0) as i32,
            ];
            avoid_level_trackers(&mut center, trackers, &mut random);
            centers.push(center);
        }
    }

    let patches = centers
        .into_iter()
        .map(|center| patch(center, &mut random))
        .collect();
    GroundField {
        origin,
        columns,
        rows,
        palette,
        patches,
    }
}

fn avoid_level_trackers(center: &mut [i32; 2], trackers: &[Tracker], random: &mut JavaRandom) {
    for tracker in trackers {
        if tracker.zy != 0 || tracker.xy != 0 {
            continue;
        }
        if tracker.radx < tracker.radz && (center[1] - tracker.z).abs() < tracker.radz {
            while (center[0] - tracker.x).abs() < tracker.radx {
                center[0] += (random.next() * f64::from(tracker.radx) * 2.0
                    - f64::from(tracker.radx)) as i32;
            }
        }
        if tracker.radz < tracker.radx && (center[0] - tracker.x).abs() < tracker.radx {
            while (center[1] - tracker.z).abs() < tracker.radz {
                center[1] += (random.next() * f64::from(tracker.radz) * 2.0
                    - f64::from(tracker.radz)) as i32;
            }
        }
    }
}

fn patch(center: [i32; 2], random: &mut JavaRandom) -> GroundPatch {
    let scale = (0.3 + 1.6 * random.next()) as f32;
    #[allow(clippy::approx_constant, reason = "literal from Medium.newpolys")]
    let radius = |random: &mut JavaRandom, diagonal: bool| {
        ((100.0 + random.next() * 760.0) * if diagonal { 0.7071 } else { 1.0 } * f64::from(scale))
            as i32
    };
    let a = radius(random, false);
    let b = radius(random, true);
    let c = radius(random, false);
    let d = radius(random, true);
    let e = radius(random, false);
    let f = radius(random, true);
    let g = radius(random, false);
    let h = radius(random, true);
    let mut inner = [
        [0, a],
        [b, b],
        [c, 0],
        [d, -d],
        [0, -e],
        [-f, -f],
        [-g, 0],
        [-h, h],
    ];
    let mut outer = [[0; 2]; 8];
    let mut max_radius = 0;
    for index in 0..8 {
        let previous = (index + 7) % 8;
        let next = (index + 1) % 8;
        inner[index] = std::array::from_fn(|axis| {
            ((inner[previous][axis] + inner[next][axis]) / 2 + inner[index][axis]) / 2
        });
        let expansion = (1.1 + random.next() * 0.8) as f32;
        outer[index] = inner[index].map(|axis| (axis as f32 * expansion) as i32);
        let x2 = (inner[index][0] * inner[index][0]) as f32 * expansion * expansion;
        let z2 = (inner[index][1] * inner[index][1]) as f32 * expansion * expansion;
        max_radius = max_radius.max(f64::from((x2 + z2) as i32).sqrt() as i32);
    }
    let mut brightness = (0.97 + random.next() * 0.03) as f32;
    if brightness > 1.0 || random.next() > random.next() {
        brightness = 1.0;
    }
    GroundPatch {
        center,
        inner,
        outer,
        brightness,
        max_radius,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_newpolys_fixture_preserves_rng_and_integer_arithmetic() {
        let field = generate(
            [-15_200, 4_000, -8_400, 39_600],
            &[],
            126,
            GroundPalette {
                base: [176, 200, 246],
                patch: [170, 195, 244],
            },
        );
        assert_eq!((field.columns, field.rows), (25, 49));
        let first = &field.patches[0];
        assert_eq!(first.center, [-19_911, -12_835]);
        assert_eq!(
            first.inner,
            [
                [26, 636],
                [491, 338],
                [973, -155],
                [723, -888],
                [61, -1_081],
                [-326, -509],
                [-349, -64],
                [-207, 269],
            ]
        );
        assert_eq!(
            first.outer,
            [
                [35, 864],
                [746, 513],
                [1_517, -241],
                [1_110, -1_364],
                [73, -1_302],
                [-493, -769],
                [-577, -105],
                [-238, 309],
            ]
        );
        assert_eq!(first.max_radius, 1_759);
        assert_eq!(first.brightness.to_bits(), 1.0_f32.to_bits());
    }
}
