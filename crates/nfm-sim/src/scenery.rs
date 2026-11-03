//! Pure compatibility algorithms for original stage scenery declarations.
//!
//! The output is renderer-independent: Bevy is free to turn these palettes and
//! silhouettes into modern meshes and materials. The arithmetic and Java RNG
//! sequence come from the original painter:
//! - [`Medium.setgrnd` / `setexture`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1983)
//! - [`Medium.newmountains`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1377)
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::manual_midpoint,
    clippy::many_single_char_names
)]
mod clouds;
pub use clouds::{Cloud, clouds};
mod ground;
pub use ground::{GroundField, GroundPatch, ground_polygons};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundPalette {
    pub base: [u8; 3],
    pub patch: [u8; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountainStrip {
    pub angle_degrees: i32,
    pub distance: i32,
    pub ridge: Vec<[i32; 2]>,
    pub base_x: Vec<i32>,
    pub colors: Vec<[u8; 3]>,
}

struct JavaRandom(u64);
impl JavaRandom {
    fn new(seed: u32) -> Self {
        Self::from_i64(i64::from(seed))
    }

    fn from_i64(seed: i64) -> Self {
        Self(((seed as u64) ^ 0x0005_DEEC_E66D) & ((1 << 48) - 1))
    }

    fn bits(&mut self, count: u32) -> u64 {
        self.0 = (self.0.wrapping_mul(0x0005_DEEC_E66D).wrapping_add(11)) & ((1 << 48) - 1);
        self.0 >> (48 - count)
    }

    fn next(&mut self) -> f64 {
        (self.bits(26) * 134_217_728 + self.bits(27)) as f64 / 9_007_199_254_740_992.0
    }
}

fn snapped(value: i32, snap: i16) -> u8 {
    let adjusted = value + (value as f32 * f32::from(snap) / 100.0) as i32;
    u8::try_from(adjusted.clamp(0, 255)).expect("clamped scenery color")
}

fn clamped_color(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 255)).expect("clamped scenery color")
}

#[must_use]
pub fn snapped_color(color: [u8; 3], snap: [i16; 3]) -> [u8; 3] {
    std::array::from_fn(|index| snapped(i32::from(color[index]), snap[index]))
}

#[must_use]
pub fn ground_palette(
    ground: [u8; 3],
    texture: [u8; 3],
    texture_blend: u8,
    snap: [i16; 3],
) -> GroundPalette {
    let base = snapped_color(ground, snap);
    if texture_blend == 0 {
        return GroundPalette { base, patch: base };
    }
    let blend = i32::from(texture_blend.clamp(20, 60));
    let patch = std::array::from_fn(|index| {
        let mixed = (i32::from(ground[index]) * blend + i32::from(texture[index])) / (blend + 1);
        snapped(mixed, snap[index])
    });
    GroundPalette { base, patch }
}

/// Generate the original seeded mountain ridge shapes and colors. Placement is
/// deliberately left to the presentation layer because the Java painter used a
/// camera-relative 1:30 parallax projection rather than world geometry.
#[must_use]
pub fn mountain_strips(seed: u32, snap: [i16; 3]) -> Vec<MountainStrip> {
    let mut random = JavaRandom::new(seed);
    let count = (20.0 + 10.0 * random.next()) as usize;
    (0..count)
        .map(|_| {
            let distance = (10_000.0 + random.next() * 10_000.0) as i32;
            let angle_degrees = (random.next() * 360.0) as i32;
            let (width, height, vertices, green) = if random.next() > random.next() {
                let width = (0.2 + random.next() * 0.35) as f32;
                let height = (0.2 + random.next() * 0.35) as f32;
                (
                    width,
                    height,
                    (f64::from(width) * (24.0 + 16.0 * random.next())) as usize,
                    (85.0 + 10.0 * random.next()) as i32,
                )
            } else {
                let width = (0.3 + random.next() * 1.1) as f32;
                let height = (0.2 + random.next() * 0.35) as f32;
                (
                    width,
                    height,
                    (f64::from(width) * (12.0 + 8.0 * random.next())) as usize,
                    (104.0 - 10.0 * random.next()) as i32,
                )
            };
            let mut ridge = vec![[0; 2]; vertices];
            let mut base_x = vec![0; vertices];
            let mut colors = vec![[0; 3]; vertices];
            for j in 0..vertices {
                ridge[j][0] = ((j as f64 * 500.0 + (random.next() * 800.0 - 400.0)
                    - 250.0 * (vertices - 1) as f64)
                    * f64::from(width)) as i32;
                base_x[j] = ((j as f64 * 500.0 + (random.next() * 800.0 - 400.0)
                    - 250.0 * (vertices - 1) as f64)
                    * f64::from(width)) as i32;
                base_x[0] =
                    ridge[0][0] - ((100.0 + random.next() * 600.0) * f64::from(width)) as i32;
                base_x[vertices - 1] = ridge[vertices - 1][0]
                    + ((100.0 + random.next() * 600.0) * f64::from(width)) as i32;
                ridge[j][1] = if j == 0 || j + 1 == vertices {
                    ((-400.0 - 1200.0 * random.next()) * f64::from(height)) as i32
                } else if j == 1 || j + 2 == vertices {
                    ((-1000.0 - 1450.0 * random.next()) * f64::from(height)) as i32
                } else {
                    ((-1600.0 - 1700.0 * random.next()) * f64::from(height)) as i32
                };
                let shade = (0.5 + random.next() * 0.5) as f32;
                colors[j] = [
                    clamped_color(
                        (170.0 * shade + 170.0 * shade * f32::from(snap[0]) / 100.0) as i32,
                    ),
                    clamped_color(
                        ((green as f32 * shade) + (85.0 * shade * f32::from(snap[1]) / 100.0))
                            as i32,
                    ),
                    0,
                ];
            }
            for j in 1..vertices - 1 {
                ridge[j][1] = ((ridge[j - 1][1] + ridge[j + 1][1]) / 2 + ridge[j][1]) / 2;
            }
            MountainStrip {
                angle_degrees,
                distance,
                ridge,
                base_x,
                colors,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn original_ground_color_math_uses_texture_as_a_weighted_accent() {
        assert_eq!(
            ground_palette([185, 210, 205], [41, 119, 204], 20, [-5, -5, 20]),
            GroundPalette {
                base: [176, 200, 246],
                patch: [170, 195, 244],
            }
        );
    }

    #[test]
    fn mountain_seed_reproduces_a_stable_original_ridge() {
        let mountains = mountain_strips(99_406, [-5, -5, 20]);
        assert_eq!(mountains.len(), 25);
        assert_eq!(
            (
                mountains[0].angle_degrees,
                mountains[0].distance,
                mountains[0].ridge.len(),
                mountains[0].ridge[0],
                mountains[0].colors[0],
            ),
            (114, 17_695, 12, [-1016, -557], [90, 50, 0])
        );
    }
}
