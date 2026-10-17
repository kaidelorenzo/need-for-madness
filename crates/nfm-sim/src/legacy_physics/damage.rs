//! Mad.regx/regy/regz: deformation geometry and damage totals are simulation state.
//!
//! Pinned Java reference:
//! - [Mad.regx](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2043).
//! - [Mad.regy](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1887).
//! - [Mad.regz](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2130).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

use super::trig::{cos, sin};
use super::{
    movement::{Body, CarSpec, Mad},
    random::PhysicsRandom,
};

impl Mad {
    #[allow(dead_code)]
    pub(super) fn reg_horizontal(
        &mut self,
        wheel: usize,
        force: f32,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
        z_axis: bool,
    ) {
        self.reg_horizontal_scaled(wheel, force, 1.0, body, cd, rng, z_axis);
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn reg_horizontal_scaled(
        &mut self,
        wheel: usize,
        mut force: f32,
        scale: f32,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
        z_axis: bool,
    ) {
        force *= cd.dammult;
        let threshold = 100.0 * scale;
        force *= scale;
        if force.abs() <= threshold {
            return;
        }
        if force > threshold {
            force -= threshold;
        }
        if force < -threshold {
            force += threshold;
        }
        for polygon in std::sync::Arc::make_mut(&mut body.polygons) {
            for vertex in &mut polygon.vertices {
                if within(
                    body.geometry.keyx[wheel],
                    body.geometry.keyz[wheel],
                    vertex[0],
                    vertex[2],
                    cd.clrad,
                ) {
                    let ctmag = force / 20.0 * rng.random();
                    if z_axis {
                        vertex[2] += (ctmag * cos(body.xz) * cos(body.zy)) as i32;
                        vertex[0] += (ctmag * sin(body.xz) * cos(body.xy)) as i32;
                    } else {
                        vertex[2] -= (ctmag * sin(body.xz) * cos(body.zy)) as i32;
                        vertex[0] += (ctmag * cos(body.xz) * cos(body.xy)) as i32;
                    }
                    self.add_damage(ctmag.abs(), scale);
                }
            }
        }
    }
    pub(super) fn regy(
        &mut self,
        wheel: usize,
        force: f32,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
    ) {
        self.regy_scaled(wheel, force, 1.0, body, cd, rng);
    }
    pub(super) fn regy_scaled(
        &mut self,
        wheel: usize,
        mut force: f32,
        scale: f32,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
    ) {
        force *= cd.dammult;
        let threshold = 100.0 * scale;
        force *= scale;
        if force <= threshold {
            return;
        }
        force -= threshold;
        let pitch = normalize(body.zy);
        let roll = normalize(body.xy);
        let n4 = orientation(pitch);
        let n5 = orientation(roll);
        if n5 * n4 == 0 || self.mtouch {
            for polygon in std::sync::Arc::make_mut(&mut body.polygons) {
                for vertex in &mut polygon.vertices {
                    if within(
                        body.geometry.keyx[wheel],
                        body.geometry.keyz[wheel],
                        vertex[0],
                        vertex[2],
                        cd.clrad,
                    ) {
                        let ctmag = force / 20.0 * rng.random();
                        vertex[2] += (ctmag * sin(pitch)) as i32;
                        vertex[0] -= (ctmag * sin(roll)) as i32;
                        self.add_damage(ctmag.abs(), scale);
                    }
                }
            }
        }
        if n5 * n4 == -1 {
            if self.nbsq > 0 {
                let mut n8 = 0;
                let mut n9 = 1;
                for polygon in std::sync::Arc::make_mut(&mut body.polygons) {
                    for vertex in &mut polygon.vertices {
                        let ctmag = force / 15.0 * rng.random();
                        if ((vertex[1] - cd.flipy - self.squash).abs() < cd.msquash * 3
                            || vertex[1] < cd.flipy + self.squash)
                            && self.squash < cd.msquash
                        {
                            vertex[1] += ctmag as i32;
                            n8 += ctmag as i32;
                            n9 += 1;
                            self.add_damage(ctmag.abs(), scale);
                        }
                    }
                }
                self.squash += n8 / n9;
                self.nbsq = 0;
            } else {
                self.nbsq += 1;
            }
        }
    }
}
impl Mad {
    /// Retain sub-integer damage from fractional reference updates without
    /// changing Java's truncation at one whole source update.
    fn add_damage(&mut self, amount: f32, scale: f32) {
        if scale == 1.0 {
            self.hitmag += amount as i32;
            return;
        }
        let total = self.hitmag_remainder + amount;
        let whole = total as i32;
        self.hitmag_remainder = total - whole as f32;
        self.hitmag += whole;
    }
}
fn normalize(angle: f32) -> f32 {
    let n = angle.rem_euclid(360.0);
    if n == 0.0 { 360.0 } else { n }
}
fn orientation(n: f32) -> i32 {
    if n > 150.0 && n < 210.0 {
        -1
    } else {
        i32::from(!(30.0..=330.0).contains(&n))
    }
}
fn within(x: i32, z: i32, vx: i32, vz: i32, radius: i32) -> bool {
    let dx = x.wrapping_sub(vx);
    let dz = z.wrapping_sub(vz);
    dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz)) < radius
}

#[cfg(all(test, feature = "legacy-oracle"))]
mod tests {
    use super::*;
    use crate::{
        legacy_physics::{Geometry, TORNADO},
        model::{PaintChannel, Polygon},
    };
    #[test]
    fn deformation_and_squash_match_java_reference() {
        let mut mad = Mad::default();
        let mut rng = PhysicsRandom::default();
        let mut body = Body {
            x: 0,
            y: 0,
            z: 0,
            xz: 0,
            xy: 0,
            zy: 0,
            wxz: 0,
            max_radius: 220,
            geometry: Geometry {
                keyx: [-65, 65, -65, 65],
                keyz: [55, 55, -147, -147],
                grat: 44,
            },
            polygons: vec![
                Polygon {
                    vertices: vec![
                        [-65, -50, 55],
                        [-65, -44, 80],
                        [-40, -50, 55],
                        [-40, -44, 80],
                    ],
                    color: [133, 186, 255],
                    material: crate::model::PolygonMaterial::Opaque,
                    paint: PaintChannel::Fixed,
                    light: crate::model::LightChannel::None,
                    surface: crate::model::SurfaceSemantics::default(),
                },
                Polygon {
                    vertices: vec![
                        [-65, -60, 55],
                        [-40, -60, 55],
                        [-65, -50, 80],
                        [-40, -50, 80],
                    ],
                    color: [133, 186, 255],
                    material: crate::model::PolygonMaterial::Opaque,
                    paint: PaintChannel::Fixed,
                    light: crate::model::LightChannel::None,
                    surface: crate::model::SurfaceSemantics::default(),
                },
            ]
            .into(),
        };
        for (step, line) in include_str!("../../tests/fixtures/damage.csv")
            .lines()
            .enumerate()
        {
            let f: Vec<_> = line.split(',').collect();
            let num = |i: usize| f[i].parse::<i32>().unwrap();
            let axis = num(0);
            let force = f32::from_bits(u32::from_str_radix(f[1], 16).unwrap());
            body.xz = num(2);
            body.xy = num(3);
            body.zy = num(4);
            mad.mtouch = num(5) == 1;
            if axis == 1 {
                mad.regy(0, force.abs(), &mut body, TORNADO, &mut rng);
            } else {
                mad.reg_horizontal(0, force, &mut body, TORNADO, &mut rng, axis == 2);
            }
            assert_eq!(
                [mad.hitmag, mad.squash, mad.nbsq],
                [num(6), num(7), num(8)],
                "damage at step {step}"
            );
            let actual = body
                .polygons
                .iter()
                .flat_map(|p| &p.vertices)
                .flatten()
                .copied()
                .collect::<Vec<_>>();
            let expected = f[9..]
                .iter()
                .map(|s| s.parse::<i32>().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(actual, expected, "geometry at step {step}");
        }
    }
}
