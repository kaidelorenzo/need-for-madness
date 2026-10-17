//! Mad.colide, with both directed pairs evaluated in stable player order.
//!
//! The Java source leaves equal-momentum, equal-mass cars with neither side in
//! charge. We break that exact tie by stable player ID so identical cars still
//! resolve contact deterministically.
//!
//! Pinned Java reference:
//! - [Mad.colide](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2217).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

use super::{
    movement::{Body, CarSpec, Mad, rot},
    random::PhysicsRandom,
};

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(test), allow(dead_code))]
pub fn collide(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    resolve_impact: bool,
) -> bool {
    collide_inner(
        a,
        body,
        b,
        other,
        ids,
        specs,
        rng,
        f32::from(resolve_impact),
        resolve_impact,
    )
}

/// Resolve overlap for one elapsed-time step. Velocity response is continuous;
/// irreversible deformation belongs only to a newly acquired impact contact.
#[allow(clippy::too_many_arguments)]
pub(crate) fn collide_step(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    response_scale: f32,
    deform: bool,
) -> bool {
    collide_inner(a, body, b, other, ids, specs, rng, response_scale, deform)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn collide_inner(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    response_scale: f32,
    deform: bool,
) -> bool {
    let mut contact = false;
    let [self_id, other_id] = ids;
    let [cd, target_spec] = specs;
    let (ax, ay, az) = points(body, a, cd, a.capsized);
    // The source tests the attacking car's capsized flag for both cars.
    let (bx, by, bz) = points(other, b, target_spec, a.capsized);
    let broadphase =
        f64::from(body.max_radius * body.max_radius + other.max_radius * other.max_radius) * 1.5;
    if f64::from(distance(
        body.x as f32,
        other.x as f32,
        body.y as f32,
        other.y as f32,
        body.z as f32,
        other.z as f32,
    )) < broadphase
    {
        if !a.caught[other_id] && (a.speed != 0.0 || b.speed != 0.0) {
            let ours = (a.power * a.speed * cd.moment).abs();
            let theirs = (b.power * b.speed * target_spec.moment).abs();
            a.dominate[other_id] = if ours == theirs {
                cd.moment > target_spec.moment
                    || (cd.moment == target_spec.moment && self_id < other_id)
            } else {
                ours > theirs
            };
            a.caught[other_id] = true;
        }
    } else if a.caught[other_id] {
        a.caught[other_id] = false;
    }
    if !a.dominate[other_id] {
        return false;
    }
    let dz = relative(a.scz, b.scz);
    let dx = relative(a.scx, b.scx);
    let n3 = ((dz * dz + dx * dx) / 16.0) as i32;
    // Multiplayer collision envelope and multiplier from the original engine.
    let radius = n3.wrapping_add(28000) as f32 * (target_spec.comprad + cd.comprad);
    for j in 0..4 {
        for k in 0..4 {
            if (distance(ax[j], bx[k], ay[j], by[k], az[j], bz[k]) as f32) < radius {
                contact = true;
                if response_scale == 0.0 {
                    continue;
                }
                if (a.scx[j] * cd.moment).abs() > (b.scx[k] * target_spec.moment).abs() {
                    let n6 = (b.scx[k] * cd.revpush as f32).clamp(-300.0, 300.0);
                    let n7 = (a.scx[j] * cd.push as f32).clamp(-300.0, 300.0);
                    b.scx[k] += n7 * response_scale;
                    a.scx[j] -= n6 * response_scale;
                    a.scy[j] -= cd.revlift as f32 * response_scale;
                    if deform {
                        b.reg_horizontal_scaled(
                            k,
                            n7 * cd.moment * 1.27,
                            response_scale,
                            other,
                            target_spec,
                            rng,
                            false,
                        );
                        a.reg_horizontal_scaled(
                            j,
                            -n6 * cd.moment * 1.27,
                            response_scale,
                            body,
                            cd,
                            rng,
                            false,
                        );
                        b.regy_scaled(
                            k,
                            (cd.revlift * 7) as f32,
                            response_scale,
                            other,
                            target_spec,
                            rng,
                        );
                        let _spark = rng.random() > rng.random();
                    }
                }
                if (a.scz[j] * cd.moment).abs() > (b.scz[k] * target_spec.moment).abs() {
                    let n12 = (b.scz[k] * cd.revpush as f32).clamp(-300.0, 300.0);
                    let n13 = (a.scz[j] * cd.push as f32).clamp(-300.0, 300.0);
                    b.scz[k] += n13 * response_scale;
                    a.scz[j] -= n12 * response_scale;
                    a.scy[j] -= cd.revlift as f32 * response_scale;
                    if deform {
                        b.reg_horizontal_scaled(
                            k,
                            n13 * cd.moment * 1.27,
                            response_scale,
                            other,
                            target_spec,
                            rng,
                            true,
                        );
                        a.reg_horizontal_scaled(
                            j,
                            -n12 * cd.moment * 1.27,
                            response_scale,
                            body,
                            cd,
                            rng,
                            true,
                        );
                        b.regy_scaled(
                            k,
                            (cd.revlift * 7) as f32,
                            response_scale,
                            other,
                            target_spec,
                            rng,
                        );
                        let _spark = rng.random() > rng.random();
                    }
                }
                b.scy[k] -= cd.lift as f32 * response_scale;
            }
        }
    }
    contact
}

fn points(body: &Body, mad: &Mad, cd: CarSpec, capsized: bool) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let mut x = std::array::from_fn(|k| (body.x + body.geometry.keyx[k]) as f32);
    let mut y = [(body.y
        + if capsized {
            cd.flipy + mad.squash
        } else {
            body.geometry.grat
        }) as f32; 4];
    let mut z = std::array::from_fn(|k| (body.z + body.geometry.keyz[k]) as f32);
    rot(&mut x, &mut y, body.x, body.y, body.xy);
    rot(&mut y, &mut z, body.y, body.z, body.zy);
    rot(&mut x, &mut z, body.x, body.z, body.xz);
    (x, y, z)
}
fn relative(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] - b[0] + a[1] - b[1] + a[2] - b[2] + a[3] - b[3]
}
#[allow(clippy::many_single_char_names)]
fn distance(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> i32 {
    ((a - b) * (a - b) + (c - d) * (c - d) + (e - f) * (e - f)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy_physics::{Geometry, TORNADO};

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn multiplayer_impulses_match_java_reference() {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let mut c = Body {
            x: -300,
            y: 206,
            z: 0,
            xz: 0,
            xy: 0,
            zy: 0,
            wxz: 0,
            geometry,
            polygons: vec![].into(),
            max_radius: 220,
        };
        let mut d = c.clone();
        d.x = -180;
        d.z = 80;
        d.xz = 45;
        let mut a = Mad {
            power: 98.0,
            speed: 120.0,
            ..Mad::default()
        };
        let mut b = Mad {
            power: 75.0,
            speed: -45.0,
            ..Mad::default()
        };
        for k in 0..4 {
            a.scx[k] = 40.0 + k as f32 * 3.0;
            a.scz[k] = 120.0 - k as f32 * 4.0;
            b.scx[k] = -20.0 + k as f32 * 2.0;
            b.scz[k] = -30.0 - k as f32 * 3.0;
        }
        let mut rng = PhysicsRandom::default();
        for (step, line) in include_str!("../../tests/fixtures/collision.csv")
            .lines()
            .enumerate()
        {
            collide(
                &mut a,
                &mut c,
                &mut b,
                &mut d,
                [0, 1],
                [TORNADO; 2],
                &mut rng,
                true,
            );
            collide(
                &mut b,
                &mut d,
                &mut a,
                &mut c,
                [1, 0],
                [TORNADO; 2],
                &mut rng,
                true,
            );
            let f: Vec<_> = line.split(',').collect();
            assert_eq!(
                [a.dominate[1], a.caught[1], b.dominate[0], b.caught[0]],
                std::array::from_fn(|k| f[k] == "1")
            );
            let actual = [a.scx, a.scy, a.scz, b.scx, b.scy, b.scz]
                .into_iter()
                .flatten()
                .map(f32::to_bits)
                .collect::<Vec<_>>();
            let expected = f[4..]
                .iter()
                .map(|s| u32::from_str_radix(s, 16).unwrap())
                .collect::<Vec<_>>();
            assert_eq!(actual, expected, "step {step}");
        }
    }
    #[test]
    #[allow(clippy::many_single_char_names, clippy::too_many_lines)]
    fn mixed_car_impulses_and_deformation_match_java() {
        use crate::{
            car::BUILTIN_SPECS,
            model::{PaintChannel, Polygon},
        };
        let lines = include_str!("../../tests/fixtures/mixed_collision.csv")
            .lines()
            .collect::<Vec<_>>();
        for scenario in 0..3 {
            let geometry = Geometry {
                keyx: [-65, 65, -65, 65],
                keyz: [55, 55, -147, -147],
                grat: 44,
            };
            let mut c = Body {
                x: -300,
                y: 206,
                z: 0,
                xz: 0,
                xy: 0,
                zy: 0,
                wxz: 0,
                geometry,
                polygons: vec![Polygon {
                    vertices: vec![[-65, -50, 55], [-40, -44, 55], [-65, -50, 80]],
                    color: [133, 186, 255],
                    glass: false,
                    paint: PaintChannel::Fixed,
                    light: crate::model::LightChannel::None,
                    surface: crate::model::SurfaceSemantics::default(),
                }]
                .into(),
                max_radius: 220,
            };
            let mut d = c.clone();
            d.x = -180;
            d.z = 80;
            d.xz = 45;
            d.geometry = Geometry {
                keyx: [-80, 80, -80, 80],
                keyz: [70, 70, -170, -170],
                grat: 60,
            };
            d.polygons = vec![Polygon {
                vertices: vec![[-80, -50, 70], [-55, -44, 70], [-80, -50, 95]],
                color: [133, 186, 255],
                glass: false,
                paint: PaintChannel::Fixed,
                light: crate::model::LightChannel::None,
                surface: crate::model::SurfaceSemantics::default(),
            }]
            .into();
            let mut a = Mad {
                power: if scenario == 2 { 0.0 } else { 98.0 },
                speed: if scenario == 2 { 1.0 } else { 120.0 },
                capsized: scenario == 1,
                ..Mad::default()
            };
            let mut b = Mad {
                power: if scenario == 2 { 0.0 } else { 75.0 },
                speed: if scenario == 2 { 1.0 } else { -45.0 },
                ..Mad::default()
            };
            for k in 0..4 {
                a.scx[k] = 40.0 + k as f32 * 3.0;
                a.scz[k] = 120.0 - k as f32 * 4.0;
                b.scx[k] = -20.0 + k as f32 * 2.0;
                b.scz[k] = -30.0 - k as f32 * 3.0;
            }
            let mut rng = PhysicsRandom::default();
            for step in 0..12 {
                collide(
                    &mut a,
                    &mut c,
                    &mut b,
                    &mut d,
                    [0, 1],
                    [BUILTIN_SPECS[0], BUILTIN_SPECS[1]],
                    &mut rng,
                    true,
                );
                collide(
                    &mut b,
                    &mut d,
                    &mut a,
                    &mut c,
                    [1, 0],
                    [BUILTIN_SPECS[1], BUILTIN_SPECS[0]],
                    &mut rng,
                    true,
                );
                let fields = lines[scenario * 12 + step].split(',').collect::<Vec<_>>();
                assert_eq!(
                    [a.dominate[1], a.caught[1], b.dominate[0], b.caught[0]],
                    std::array::from_fn(|k| fields[k + 1] == "1")
                );
                let actual = [a.scx, a.scy, a.scz, b.scx, b.scy, b.scz]
                    .into_iter()
                    .flatten()
                    .map(f32::to_bits)
                    .collect::<Vec<_>>();
                let expected = fields[5..29]
                    .iter()
                    .map(|s| u32::from_str_radix(s, 16).unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(actual, expected, "scenario={scenario}, step={step}");
                let actual = [a.hitmag, a.squash, a.nbsq, b.hitmag, b.squash, b.nbsq]
                    .into_iter()
                    .chain(
                        c.polygons
                            .iter()
                            .chain(d.polygons.iter())
                            .flat_map(|p| p.vertices.iter().flatten().copied()),
                    )
                    .collect::<Vec<_>>();
                let expected = fields[29..]
                    .iter()
                    .map(|s| s.parse::<i32>().unwrap())
                    .collect::<Vec<_>>();
                assert_eq!(actual, expected, "damage scenario={scenario}, step={step}");
            }
        }
    }

    #[test]
    fn identical_cars_use_player_id_to_resolve_an_exact_tie() {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let mut first_body = Body {
            x: 0,
            y: 206,
            z: 0,
            xz: 0,
            xy: 0,
            zy: 0,
            wxz: 0,
            geometry,
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut second_body = first_body.clone();
        second_body.x = 20;
        let mut first = Mad {
            power: 98.0,
            speed: 100.0,
            ..Mad::default()
        };
        let mut second = first.clone();
        first.scz = [120.0; 4];
        second.scz = [-30.0; 4];
        let mut rng = PhysicsRandom::default();

        assert!(collide(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            true,
        ));
        let velocities = [
            first.scx, first.scy, first.scz, second.scx, second.scy, second.scz,
        ];
        let random = rng.clone();
        assert!(collide(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            true,
        ));
        assert_ne!(
            [
                first.scx, first.scy, first.scz, second.scx, second.scy, second.scz
            ],
            velocities,
            "persistent overlap still needs physical collision response"
        );
        assert_ne!(
            rng, random,
            "Java collision response should retain its random damage/effect draws"
        );
        collide(
            &mut second,
            &mut second_body,
            &mut first,
            &mut first_body,
            [1, 0],
            [TORNADO; 2],
            &mut rng,
            true,
        );

        assert!(first.dominate[1]);
        assert!(!second.dominate[0]);
        assert!(first.caught[1]);
        assert!(second.caught[0]);
    }

    #[test]
    fn persistent_contact_responds_without_repeating_deformation() {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let mut first_body = Body {
            x: 0,
            y: 206,
            z: 0,
            xz: 0,
            xy: 0,
            zy: 0,
            wxz: 0,
            geometry,
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut second_body = first_body.clone();
        second_body.x = 20;
        second_body.z = 20;
        let mut first = Mad {
            power: 98.0,
            speed: 100.0,
            scz: [120.0; 4],
            ..Mad::default()
        };
        let mut second = Mad {
            power: 50.0,
            speed: -30.0,
            scz: [-30.0; 4],
            ..Mad::default()
        };
        let mut rng = PhysicsRandom::default();
        assert!(collide_step(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            0.25,
            true,
        ));
        let damage = (first.hitmag, second.hitmag);
        first.scz = [120.0; 4];
        second.scz = [-30.0; 4];
        let velocities = (first.scz, second.scz);
        assert!(collide_step(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            0.25,
            false,
        ));
        assert_eq!((first.hitmag, second.hitmag), damage);
        assert_ne!((first.scz, second.scz), velocities);
    }
}
