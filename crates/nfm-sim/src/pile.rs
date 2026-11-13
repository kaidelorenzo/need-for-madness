//! `ContO`'s seeded procedural pile geometry and collision volumes.
//!
//! Pinned Java reference:
//! - [ContO pile constructor](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1022).
// These constants, integer midpoint truncations, and array names are from ContO.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::approx_constant,
    clippy::manual_midpoint,
    clippy::many_single_char_names
)]
use crate::{
    legacy_physics::Tracker,
    model::{Model, PaintChannel, Polygon, PolygonMaterial, SurfaceSemantics},
};
use std::sync::Arc;
struct Random(u64);
impl Random {
    fn new(seed: i32) -> Self {
        Self((i64::from(seed).cast_unsigned() ^ 0x0005_DEEC_E66D) & ((1 << 48) - 1))
    }
    fn bits(&mut self, count: u32) -> u64 {
        self.0 = (self.0.wrapping_mul(0x0005_DEEC_E66D).wrapping_add(11)) & ((1 << 48) - 1);
        self.0 >> (48 - count)
    }
    fn next(&mut self) -> f64 {
        (self.bits(26) * 134_217_728 + self.bits(27)) as f64 / 9_007_199_254_740_992.0
    }
}
pub(crate) fn generate(
    seed: i32,
    width: i32,
    height: i32,
    position: [i32; 3],
    ground: [u8; 3],
) -> (Arc<Model>, Vec<Tracker>) {
    let Shape {
        x,
        z,
        inner_x,
        inner_z,
        y,
    } = shape(seed, width, height);
    let color = ground.map(|n| u8::try_from(u16::from(n) * 8 / 9).unwrap_or(255));
    let mut polygons = Vec::new();
    let mut trackers = Vec::new();
    let mut bounds_x = [0; 2];
    let mut bounds_z = [0; 2];
    for side in 0..4 {
        let a = side * 2;
        let b = a + 1;
        let c = (a + 2) % 8;
        let vertices = vec![
            [x[a], 0, z[a]],
            [x[b], 0, z[b]],
            [x[c], 0, z[c]],
            [inner_x[c], y[c], inner_z[c]],
            [inner_x[b], y[b], inner_z[b]],
            [inner_x[a], y[a], inner_z[a]],
        ];
        polygons.push(Polygon {
            vertices,
            color,
            material: PolygonMaterial::Opaque,
            paint: PaintChannel::Fixed,
            light: crate::model::LightChannel::None,
            surface: SurfaceSemantics::default(),
        });
        let mut tracker = Tracker {
            source_object: None,
            x: 0,
            y: y[b] / 2,
            z: 0,
            radx: 0,
            rady: (y[b] / 2).abs(),
            radz: 0,
            xy: 0,
            zy: 0,
            skid: 2,
            damage: 1,
            notwall: false,
        };
        if side == 0 || side == 2 {
            tracker.z = (z[b] + inner_z[b]) / 2;
            tracker.radz = (tracker.z - z[b]).abs();
            tracker.x = (x[a] + x[c]) / 2;
            tracker.radx = (tracker.x - x[a]).abs();
        } else {
            tracker.x = (x[b] + inner_x[b]) / 2;
            tracker.radx = (tracker.x - x[b]).abs();
            tracker.z = (z[a] + z[c]) / 2;
            tracker.radz = (tracker.z - z[a]).abs();
        }
        if side == 0 {
            bounds_z[0] = tracker.z - tracker.radz;
            tracker.zy = angle(tracker.rady, tracker.radz).min(40);
        } else if side == 1 {
            bounds_x[0] = tracker.x - tracker.radx;
            tracker.xy = angle(tracker.rady, tracker.radx).min(40);
        } else if side == 2 {
            bounds_z[1] = tracker.z + tracker.radz;
            tracker.zy = (-angle(tracker.rady, tracker.radz)).max(-40);
        } else {
            bounds_x[1] = tracker.x + tracker.radx;
            tracker.xy = (-angle(tracker.rady, tracker.radx)).max(-40);
        }
        tracker.x += position[0];
        tracker.y += position[1];
        tracker.z += position[2];
        tracker.rady += 10;
        trackers.push(tracker);
    }
    polygons.push(Polygon {
        vertices: (0..8).map(|k| [inner_x[k], y[k], inner_z[k]]).collect(),
        color,
        material: PolygonMaterial::Opaque,
        paint: PaintChannel::Fixed,
        light: crate::model::LightChannel::None,
        surface: SurfaceSemantics::default(),
    });
    trackers.push(Tracker {
        source_object: None,
        x: (bounds_x[0] + bounds_x[1]) / 2 + position[0],
        z: (bounds_z[0] + bounds_z[1]) / 2 + position[2],
        y: y.iter().sum::<i32>() / 8 + position[1],
        radx: bounds_x[0] - bounds_x[1],
        radz: bounds_z[0] - bounds_z[1],
        rady: 200,
        xy: 0,
        zy: 0,
        skid: 4,
        damage: 1,
        notwall: false,
    });
    (Arc::new(Model::generated(polygons)), trackers)
}
struct Shape {
    x: [i32; 8],
    z: [i32; 8],
    inner_x: [i32; 8],
    inner_z: [i32; 8],
    y: [i32; 8],
}
fn shape(seed: i32, width: i32, height: i32) -> Shape {
    let mut random = Random::new(seed);
    let width = width.clamp(2, 6) as f32 / 1.5;
    let height = height.clamp(2, 6) as f32 / 1.5 * (1.0 + (width - 2.0) * 0.1786);
    let mut x = [0; 8];
    let mut z = [0; 8];
    let mut inner_x = [0; 8];
    let mut inner_z = [0; 8];
    let mut y = [0; 8];
    let value = (50.0 + 100.0 * random.next()) as f32;
    x[0] = -((value * width * 0.7071) as i32);
    z[0] = (value * width * 0.7071) as i32;
    let value = (50.0 + 100.0 * random.next()) as f32;
    z[1] = (value * width) as i32;
    let value = (50.0 + 100.0 * random.next()) as f32;
    x[2] = (f64::from(value * width) * 0.7071) as i32;
    z[2] = (f64::from(value * width) * 0.7071) as i32;
    x[3] = ((50.0 + 100.0 * random.next()) as f32 * width) as i32;
    let value = (50.0 + 100.0 * random.next()) as f32;
    x[4] = (f64::from(value * width) * 0.7071) as i32;
    z[4] = -((f64::from(value * width) * 0.7071) as i32);
    let value = (50.0 + 100.0 * random.next()) as f32;
    z[5] = -((value * width) as i32);
    let value = (50.0 + 100.0 * random.next()) as f32;
    x[6] = -((f64::from(value * width) * 0.7071) as i32);
    z[6] = -((f64::from(value * width) * 0.7071) as i32);
    x[7] = -(((50.0 + 100.0 * random.next()) as f32 * width) as i32);
    for k in 0..8 {
        inner_x[k] = (f64::from(x[k]) * (0.2 + 0.4 * random.next())) as i32;
        inner_z[k] = (f64::from(z[k]) * (0.2 + 0.4 * random.next())) as i32;
        y[k] = -(((10.0 + 15.0 * random.next()) * f64::from(height)) as i32);
    }
    for k in 0..8 {
        let before = (k + 7) % 8;
        let after = (k + 1) % 8;
        for values in [&mut x, &mut z, &mut inner_x, &mut inner_z, &mut y] {
            values[k] = ((values[before] + values[after]) / 2 + values[k]) / 2;
        }
    }
    Shape {
        x,
        z,
        inner_x,
        inner_z,
        y,
    }
}
fn angle(y: i32, radius: i32) -> i32 {
    // Java divides integers before passing the ratio to Math.atan.
    (libm::atan(f64::from(y.checked_div(radius).unwrap_or(0))) / 0.017_453_292_519_943_295) as i32
}

#[cfg(test)]
mod tests {
    #[test]
    fn generated_geometry_and_collision_volumes_match_original_java() {
        for line in include_str!("../tests/fixtures/pile.csv").lines() {
            let numbers = line
                .split(',')
                .map(|n| n.parse::<i32>().unwrap())
                .collect::<Vec<_>>();
            let (model, trackers) = super::generate(
                numbers[0],
                numbers[1],
                numbers[2],
                [1234, 250, -5678],
                [120; 3],
            );
            let mut actual = model
                .polygons()
                .iter()
                .flat_map(|p| p.vertices.iter().flatten().copied())
                .collect::<Vec<_>>();
            for tracker in trackers {
                actual.extend([
                    tracker.x,
                    tracker.y,
                    tracker.z,
                    tracker.radx,
                    tracker.rady,
                    tracker.radz,
                    tracker.xy,
                    tracker.zy,
                    i32::from(tracker.skid),
                    tracker.damage,
                    i32::from(tracker.notwall),
                ]);
            }
            assert_eq!(
                actual,
                numbers[3..],
                "pile seed={},width={}",
                numbers[0],
                numbers[1]
            );
        }
    }
}
