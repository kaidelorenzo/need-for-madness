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

/// Keep threshold tests and tire cues independent of deformation attenuation.
pub(super) struct DamageForce(pub f32, pub f32);

impl From<f32> for DamageForce {
    fn from(force: f32) -> Self {
        Self(force, 1.)
    }
}

impl Mad {
    // Mad applies the old bfase to the face color, then accumulates the last
    // vertex's impact. Squashing accumulates without applying the palette.
    fn record_wear(&mut self, index: usize, count: usize, magnitude: f32, apply: bool) {
        if magnitude == 0.0 {
            return;
        }
        let faces = std::sync::Arc::make_mut(&mut self.face_wear);
        faces.resize(count, super::FaceWear::default());
        let wear = &mut faces[index];
        if apply {
            wear.displayed = wear.accumulated;
        }
        wear.accumulated = wear.accumulated.wrapping_add(magnitude as i32);
    }
    pub(super) fn reg_horizontal(
        &mut self,
        wheel: usize,
        input: impl Into<DamageForce>,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
        z_axis: bool,
    ) {
        #[cfg(not(test))]
        let threshold = 100.;
        #[cfg(test)]
        let threshold = super::follow_up::threshold();
        let DamageForce(mut force, weight) = input.into();
        force *= cd.dammult;
        if force.abs() <= threshold {
            return;
        }
        if force > threshold {
            force -= threshold;
        }
        if force < -threshold {
            force += threshold;
        }
        let force = force * weight;
        #[cfg(test)]
        let force = super::follow_up::deforming_force(force);
        let count = body.polygons.len();
        for (index, polygon) in std::sync::Arc::make_mut(&mut body.polygons)
            .iter_mut()
            .enumerate()
        {
            let mut last = 0.0;
            for vertex in &mut polygon.vertices {
                if within(
                    body.geometry.keyx[wheel],
                    body.geometry.keyz[wheel],
                    vertex[0],
                    vertex[2],
                    cd.clrad,
                ) {
                    let ctmag = force / 20.0 * rng.random();
                    last = ctmag;
                    if z_axis {
                        vertex[2] += (ctmag * cos(body.xz) * cos(body.zy)) as i32;
                        vertex[0] += (ctmag * sin(body.xz) * cos(body.xy)) as i32;
                    } else {
                        vertex[2] -= (ctmag * sin(body.xz) * cos(body.zy)) as i32;
                        vertex[0] += (ctmag * cos(body.xz) * cos(body.xy)) as i32;
                    }
                    self.hitmag += ctmag.abs() as i32;
                }
            }
            if colored_face(polygon) {
                self.record_wear(index, count, last.abs(), true);
            }
        }
    }
    pub(super) fn regy(
        &mut self,
        wheel: usize,
        input: impl Into<DamageForce>,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
    ) {
        #[cfg(not(test))]
        let threshold = 100.;
        #[cfg(test)]
        let threshold = super::follow_up::threshold();
        let DamageForce(mut force, weight) = input.into();
        force *= cd.dammult;
        if force <= threshold {
            return;
        }
        force -= threshold;
        let force = force * weight;
        #[cfg(test)]
        let force = super::follow_up::deforming_force(force);
        let pitch = normalize(body.zy);
        let roll = normalize(body.xy);
        let n4 = orientation(pitch);
        let n5 = orientation(roll);
        // Java calls xtGraphics.crash(force, 1) here for upright tire impacts,
        // even when the following deformation branch produces no damage.
        if n5 * n4 == 1 {
            self.tire_impact_events = self.tire_impact_events.wrapping_add(1);
        }
        if n5 * n4 == 0 || self.mtouch {
            let count = body.polygons.len();
            for (index, polygon) in std::sync::Arc::make_mut(&mut body.polygons)
                .iter_mut()
                .enumerate()
            {
                let mut last = 0.0;
                for vertex in &mut polygon.vertices {
                    if within(
                        body.geometry.keyx[wheel],
                        body.geometry.keyz[wheel],
                        vertex[0],
                        vertex[2],
                        cd.clrad,
                    ) {
                        let ctmag = force / 20.0 * rng.random();
                        last = ctmag;
                        vertex[2] += (ctmag * sin(pitch)) as i32;
                        vertex[0] -= (ctmag * sin(roll)) as i32;
                        self.hitmag += ctmag.abs() as i32;
                    }
                }
                if colored_face(polygon) {
                    self.record_wear(index, count, last, true);
                }
            }
        }
        if n5 * n4 == -1 {
            if self.nbsq > 0 {
                let mut n8 = 0;
                let mut n9 = 1;
                let count = body.polygons.len();
                for (index, polygon) in std::sync::Arc::make_mut(&mut body.polygons)
                    .iter_mut()
                    .enumerate()
                {
                    let mut last = 0.0;
                    for vertex in &mut polygon.vertices {
                        let ctmag = force / 15.0 * rng.random();
                        last = ctmag;
                        if ((vertex[1] - cd.flipy - self.squash).abs() < cd.msquash * 3
                            || vertex[1] < cd.flipy + self.squash)
                            && self.squash < cd.msquash
                        {
                            vertex[1] += ctmag as i32;
                            n8 += ctmag as i32;
                            n9 += 1;
                            self.hitmag += ctmag.abs() as i32;
                        }
                    }
                    if colored_face(polygon) {
                        self.record_wear(index, count, last, false);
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
fn colored_face(polygon: &crate::model::Polygon) -> bool {
    polygon.material != crate::model::PolygonMaterial::Glass
        && (polygon.color[0] != polygon.color[1] || polygon.color[1] != polygon.color[2])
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
            x: 0.0,
            y: 0.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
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
        let wear_rows: Vec<_> = include_str!("../../tests/fixtures/damage_wear.csv")
            .lines()
            .collect();
        for (step, line) in include_str!("../../tests/fixtures/damage.csv")
            .lines()
            .enumerate()
        {
            let f: Vec<_> = line.split(',').collect();
            let num = |i: usize| f[i].parse::<i32>().unwrap();
            let axis = num(0);
            let force = f32::from_bits(u32::from_str_radix(f[1], 16).unwrap());
            body.xz = num(2) as f32;
            body.xy = num(3) as f32;
            body.zy = num(4) as f32;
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
            let wear: Vec<i32> = wear_rows[step]
                .split(',')
                .map(|v| v.parse().unwrap())
                .collect();
            assert_eq!(wear[0], i32::try_from(step).unwrap());
            let actual: Vec<_> = (0..body.polygons.len())
                .map(|i| mad.face_wear.get(i).map_or(0, |face| face.accumulated))
                .collect();
            assert_eq!(actual, wear[1..], "paint wear at step {step}");
        }
    }
}

#[cfg(test)]
mod tire_tests {
    use super::*;
    use crate::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    #[test]
    fn paint_applies_pre_impact_wear_and_squash_defers_the_palette_update() {
        let mut car = Mad::default();
        car.record_wear(0, 1, 25.0, true);
        assert_eq!(
            (car.face_wear[0].accumulated, car.face_wear[0].displayed),
            (25, 0)
        );
        car.record_wear(0, 1, 4.0, false);
        assert_eq!(
            (car.face_wear[0].accumulated, car.face_wear[0].displayed),
            (29, 0)
        );
        car.record_wear(0, 1, 1.0, true);
        assert_eq!(
            (car.face_wear[0].accumulated, car.face_wear[0].displayed),
            (30, 29)
        );
    }

    #[test]
    fn source_upright_impact_cue_does_not_require_body_damage() {
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let snapshot = Simulation::from_definition(&definition).snapshot();
        for (roll, pitch, expected) in [
            (0.0, 0.0, 1),
            (180.0, 180.0, 1),
            (0.0, 45.0, 0),
            (180.0, 0.0, 0),
        ] {
            let mut body = snapshot.cars[0].body.clone();
            let mut physics = snapshot.cars[0].physics.clone();
            body.xy = roll;
            body.zy = pitch;
            physics.mtouch = false;
            let mut random = PhysicsRandom::default();
            physics.regy(
                0,
                300.0,
                &mut body,
                definition.cars()[0].spec(),
                &mut random,
            );
            assert_eq!(physics.tire_impact_events, expected);
            if expected == 1 {
                assert_eq!(physics.hitmag, 0);
            }
        }
    }
}
