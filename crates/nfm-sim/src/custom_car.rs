//! `CarDefine.loadstat` conversion, retaining its float/double conversions and integer divisions.
//!
//! Pinned Java reference:
//! - [CarDefine.loadstat](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/CarDefine.java#L146).
// Preserve Java sum-before-division and its truncation, rather than replacing midpoints.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::manual_midpoint
)]
use crate::{
    car::BUILTIN_SPECS,
    legacy_physics::CarSpec,
    model::{Model, ModelError, values},
};

pub(crate) fn decode(source: &str, model: &Model) -> Result<CarSpec, ModelError> {
    let (stats, physics) = parameters(source)?;
    let stats = normalize_stats(stats);
    let handling: [i32; 11] = std::array::from_fn(|k| physics[k].clamp(0, 100));
    let damage = [
        physics[11].max(0),
        physics[12].clamp(0, 100),
        physics[13].clamp(0, 100),
    ];
    if physics[15] <= 0 {
        return Err(ModelError::new(
            0,
            "custom car needs positive damage capacity",
        ));
    }
    let (low, high, fraction) = interpolate(stats[0], SPEED_ANCHORS);
    let mut spec = BUILTIN_SPECS[0];
    spec.swits = std::array::from_fn(|k| {
        ((BUILTIN_SPECS[high].swits[k] - BUILTIN_SPECS[low].swits[k]) as f32 * fraction
            + BUILTIN_SPECS[low].swits[k] as f32) as i32
    });
    if stats[0] <= 88 {
        let factor = (stats[0] as f32 / 88.0).max(0.76);
        spec.swits = [50.0, 130.0, 210.0].map(|n| (n * factor) as i32);
    }
    let (mut low, mut high, fraction) = interpolate(stats[1], ACCEL_ANCHORS);
    if stats[0] <= 88 {
        low = 13;
        high = 13;
    }
    spec.acelf = std::array::from_fn(|k| {
        (BUILTIN_SPECS[high].acelf[k] - BUILTIN_SPECS[low].acelf[k]) * fraction
            + BUILTIN_SPECS[low].acelf[k]
    });
    if stats[1] <= 70 && stats[0] > 88 {
        spec.acelf = [9.0, 4.0, 3.0];
    }
    let agility = ((stats[2] - 88) as f32 / 109.0).clamp(-0.55, 1.0);
    spec.airs = (0.55 + 0.45 * agility + 0.4 * (handling[9] as f32 / 100.0)).max(0.3);
    spec.airc = ((10.0 + 70.0 * agility + 30.0 * (handling[10] as f32 / 100.0)) as i32).max(0);
    let mut loss = (670.0 - (handling[9] + handling[10]) as f32 / 200.0 * 420.0) as i32;
    if stats[0] <= 88 {
        loss = (1670.0 - (handling[9] + handling[10]) as f32 / 200.0 * 1420.0) as i32;
    }
    if stats[2] > 190 && loss < 300 {
        loss = 300;
    }
    spec.powerloss = loss * 10000;
    spec.moment = 0.7 + (stats[3] - 16) as f32 / 184.0;
    if stats[0] < 110 {
        spec.moment = 0.75 + (stats[3] - 16) as f32 / 184.0 * 1.25;
    }
    if stats[3] == 200 && stats[4] == 200 && stats[0] <= 88 {
        spec.moment = 3.0;
    }
    let mut capacity = (0.9 + (stats[4] - 90) as f32 * 0.01).max(0.6);
    if stats[4] == 200 && stats[0] <= 88 {
        capacity = 3.0;
    }
    spec.maxmag = (physics[15] as f32 * capacity) as i32;
    spec.clrad = (f64::from(damage[0].wrapping_mul(damage[0])) * 1.5) as i32;
    spec.clrad = spec.clrad.max(1000);
    spec.dammult = 0.3 + damage[1] as f32 * 0.005;
    spec.msquash = (2.0 + f64::from(damage[2]) / 7.6) as i32;
    spec.flipy = roof(model);
    spec.handb = (7.0 + handling[0] as f32 / 100.0 * 8.0) as i32;
    spec.turn = (4.0 + handling[1] as f32 / 100.0 * 6.0) as i32;
    spec.grip = 16.0 + handling[2] as f32 / 100.0 * 14.0;
    if spec.grip < 21.0 {
        spec.swits[0] += (40.0 * ((21.0 - spec.grip) / 5.0)) as i32;
        spec.swits[0] = spec.swits[0].min(100);
    }
    spec.bounce = 0.8 + handling[3] as f32 / 100.0 * 0.6;
    if handling[3] > 67 {
        spec.airs *= 0.76 + (1.0 - handling[3] as f32 / 100.0) * 0.24;
        spec.airc *= (0.76 + (1.0 - handling[3] as f32 / 100.0) * 0.24) as i32;
    }
    spec.lift = ((handling[5] * handling[5]) as f32 / 10000.0 * 30.0) as i32;
    spec.revlift = (handling[6] as f32 / 100.0 * 32.0) as i32;
    spec.push = (2.0 + handling[7] as f32 / 100.0 * 2.0 * ((30 - spec.lift) / 30) as f32) as i32;
    spec.revpush = (1.0 + handling[8] as f32 / 100.0 * 2.0) as i32;
    spec.comprad =
        (model.max_radius() as f32 / 400.0 + (stats[3] - 16) as f32 / 184.0 * 0.2).max(0.4);
    Ok(spec)
}
const SPEED_ANCHORS: &[(i32, usize)] = &[
    (88, 13),
    (107, 11),
    (112, 15),
    (133, 10),
    (148, 14),
    (192, 12),
    (200, 1),
];
const ACCEL_ANCHORS: &[(i32, usize)] = &[
    (80, 2),
    (81, 0),
    (98, 5),
    (119, 3),
    (122, 10),
    (128, 15),
    (139, 6),
    (144, 9),
    (150, 14),
    (200, 1),
];
fn parameters(source: &str) -> Result<([i32; 5], [i32; 16]), ModelError> {
    let mut stats = None;
    let mut physics = None;
    for (line, text) in source.lines().enumerate() {
        let text = text.trim();
        if text.starts_with("stat(") {
            stats = Some(values::<5>(text, line + 1)?);
        }
        if text.starts_with("physics(") {
            physics = Some(values::<16>(text, line + 1)?);
        }
    }
    let stats = stats
        .ok_or_else(|| ModelError::new(0, "custom car needs stat()"))?
        .map(|n| n.clamp(16, 200));
    let physics = physics.ok_or_else(|| ModelError::new(0, "custom car needs physics()"))?;
    Ok((stats, physics))
}
fn normalize_stats(mut stats: [i32; 5]) -> [i32; 5] {
    let sum: i32 = stats.iter().sum();
    // Keep the source's exact boundary behavior: 520,560,...,680 remain unchanged.
    let target = if sum > 680 {
        680
    } else if sum < 520 {
        520
    } else {
        sum / 40 * 40
    };
    let mut adjustment = target - sum;
    while adjustment != 0 {
        for value in &mut stats {
            if adjustment > 0 && *value < 200 {
                *value += 1;
                adjustment -= 1;
            }
            if adjustment < 0 && *value > 16 {
                *value -= 1;
                adjustment += 1;
            }
        }
    }
    stats
}
fn interpolate(value: i32, anchors: &[(i32, usize)]) -> (usize, usize, f32) {
    if value <= anchors[0].0 {
        return (anchors[0].1, anchors[0].1, 0.5);
    }
    for pair in anchors.windows(2) {
        if value <= pair[1].0 {
            if value == pair[1].0 {
                return (pair[1].1, pair[1].1, 0.5);
            }
            return (
                pair[0].1,
                pair[1].1,
                (value - pair[0].0) as f32 / (pair[1].0 - pair[0].0) as f32,
            );
        }
    }
    let last = anchors[anchors.len() - 1].1;
    (last, last, 0.5)
}
fn roof(model: &Model) -> i32 {
    model
        .polygons()
        .iter()
        .filter_map(|polygon| {
            let mut min = polygon.vertices[0];
            let mut max = min;
            for vertex in &polygon.vertices {
                for k in 0..3 {
                    min[k] = min[k].min(vertex[k]);
                    max[k] = max[k].max(vertex[k]);
                }
            }
            let extent = std::array::from_fn::<_, 3, _>(|k| max[k] - min[k]);
            // The source tests Z last, so a Y/Z tie belongs to Z, not Y.
            (extent[1] <= extent[0] && extent[1] < extent[2]).then_some((max[1] + min[1]) / 2)
        })
        .min()
        .unwrap_or(0)
}
