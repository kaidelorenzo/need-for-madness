//! Mad.colide, with both directed pairs evaluated in stable player order.
//!
//! The Java source leaves equal-momentum, equal-mass cars with neither side in
//! charge. Under `java_bug_fixes`, break that exact tie by stable player ID so
//! identical cars still resolve contact. Without fixes, retain Java's no-response
//! result; it was already deterministic.
//!
//! Pinned Java reference:
//! - [Mad.colide](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2217).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::float_cmp
)]

use super::{
    adaptation::{Integration, Step},
    chassis::rot,
    movement::{Body, CarSpec, Mad},
    random::PhysicsRandom,
};

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn collide(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    timing: Step,
) -> bool {
    collide_with_history(
        a,
        body,
        b,
        other,
        ids,
        specs,
        rng,
        timing,
        &mut Integration::default(),
    )
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
pub(crate) fn collide_with_history(
    a: &mut Mad,
    body: &mut Body,
    b: &mut Mad,
    other: &mut Body,
    ids: [usize; 2],
    specs: [CarSpec; 2],
    rng: &mut PhysicsRandom,
    timing: Step,
    history: &mut Integration,
) -> bool {
    let [cd, target_spec] = specs;
    // Conditional momentum transfers keep their discrete source strength and
    // damage thresholds. In contrast, the unconditional lift below is
    // applied on every overlapping-pair sample, even with no relative motion.
    // Interpret its authored per-update accumulation as an acceleration while
    // contact persists. The damage weight applies only above the deformation threshold.
    let contact_lift = if timing.experimental_scaling {
        super::rates::integrate(cd.lift as f32, timing.authored_dt)
    } else {
        cd.lift as f32
    };
    let mut contact = false;
    let [self_id, other_id] = ids;
    let (ax, ay, az) = points(body, a, cd, a.capsized);
    // The source tests the attacking car's capsized flag for both cars.
    let (bx, by, bz) = points(other, b, target_spec, a.capsized);
    let broadphase = f64::from(
        body.max_radius
            .wrapping_mul(body.max_radius)
            .wrapping_add(other.max_radius.wrapping_mul(other.max_radius)),
    ) * 1.5;
    if f64::from(distance(body.x, other.x, body.y, other.y, body.z, other.z)) < broadphase {
        if !a.caught[other_id] && (a.speed != 0.0 || b.speed != 0.0) {
            let ours = (a.power * a.speed * cd.moment).abs();
            let theirs = (b.power * b.speed * target_spec.moment).abs();
            a.dominate[other_id] = if ours == theirs {
                cd.moment > target_spec.moment
                    || (timing.java_bug_fixes
                        && cd.moment == target_spec.moment
                        && self_id < other_id)
            } else {
                ours > theirs
            };
            a.caught[other_id] = true;
        }
    } else if a.caught[other_id] {
        a.caught[other_id] = false;
    }
    if !a.caught[other_id] || !timing.experimental_scaling {
        history.impact_load.remove(&other_id);
    }
    if !a.dominate[other_id] {
        return false;
    }
    // All wheels in a directed pass use the same weight. Entry is full
    // strength, and the damage discount never changes the physical shove.
    let wear = timing.experimental_scaling && a.caught[other_id];
    let mut exchanged = 0.;
    let weight = history
        .impact_load
        .get(&other_id)
        .map_or(1., |&load| libm::powf(0.95, load));
    let damage_force = |force| super::damage::DamageForce(force, weight);
    let dz = relative(a.scz, b.scz);
    let dx = relative(a.scx, b.scx);
    let n3 = ((dz * dz + dx * dx) / 16.0) as i32;
    // Multiplayer collision envelope and multiplier from the original engine.
    let radius = n3.wrapping_add(28000) as f32 * (target_spec.comprad + cd.comprad);
    #[cfg(test)]
    let center_separation =
        (other.x - body.x) * relative(b.scx, a.scx) + (other.z - body.z) * relative(b.scz, a.scz);
    // Read-only approach observations for source/rate diagnostics. They do not
    // change Java contact eligibility or transfer strength.
    #[cfg(test)]
    let incoming = [a.scx, a.scz, b.scx, b.scz];
    #[cfg(test)]
    let delta = [other.x - body.x, other.z - body.z];
    for j in 0..4 {
        for k in 0..4 {
            if (distance(ax[j], bx[k], ay[j], by[k], az[j], bz[k]) as f32) < radius {
                contact = true;
                #[cfg(test)]
                let pair_separation = delta[0] * (incoming[2][k] - incoming[0][j])
                    + delta[1] * (incoming[3][k] - incoming[1][j]);
                let before = [
                    [a.scx[j], a.scy[j], a.scz[j]],
                    [b.scx[k], b.scy[k], b.scz[k]],
                ];
                #[cfg(test)]
                let damage = [a.hitmag, b.hitmag];
                #[cfg(test)]
                let mut transfers = 0;
                if (a.scx[j] * cd.moment).abs() > (b.scx[k] * target_spec.moment).abs() {
                    #[cfg(test)]
                    {
                        transfers |= 1;
                    }
                    let n6 = (b.scx[k] * cd.revpush as f32).clamp(-300.0, 300.0);
                    let n7 = (a.scx[j] * cd.push as f32).clamp(-300.0, 300.0);
                    b.scx[k] += n7;
                    a.scx[j] -= n6;
                    a.scy[j] -= cd.revlift as f32;
                    b.reg_horizontal(
                        k,
                        damage_force(n7 * cd.moment * 1.27),
                        other,
                        target_spec,
                        rng,
                        false,
                    );
                    a.reg_horizontal(
                        j,
                        damage_force(-n6 * cd.moment * 1.27),
                        body,
                        cd,
                        rng,
                        false,
                    );
                    b.regy(
                        k,
                        damage_force((cd.revlift * 7) as f32),
                        other,
                        target_spec,
                        rng,
                    );
                    let _spark = rng.random() > rng.random();
                }
                if (a.scz[j] * cd.moment).abs() > (b.scz[k] * target_spec.moment).abs() {
                    #[cfg(test)]
                    {
                        transfers |= 2;
                    }
                    let n12 = (b.scz[k] * cd.revpush as f32).clamp(-300.0, 300.0);
                    let n13 = (a.scz[j] * cd.push as f32).clamp(-300.0, 300.0);
                    b.scz[k] += n13;
                    a.scz[j] -= n12;
                    a.scy[j] -= cd.revlift as f32;
                    b.reg_horizontal(
                        k,
                        damage_force(n13 * cd.moment * 1.27),
                        other,
                        target_spec,
                        rng,
                        true,
                    );
                    a.reg_horizontal(
                        j,
                        damage_force(-n12 * cd.moment * 1.27),
                        body,
                        cd,
                        rng,
                        true,
                    );
                    b.regy(
                        k,
                        damage_force((cd.revlift * 7) as f32),
                        other,
                        target_spec,
                        rng,
                    );
                    let _spark = rng.random() > rng.random();
                }
                if wear {
                    exchanged += (before[0][0] - a.scx[j]).abs()
                        + (before[1][0] - b.scx[k]).abs()
                        + (before[0][2] - a.scz[j]).abs()
                        + (before[1][2] - b.scz[k]).abs();
                }
                b.scy[k] -= contact_lift;
                #[cfg(test)]
                super::collision_trace::record(super::collision_trace::Sample {
                    ids,
                    wheels: [j, k],
                    before,
                    after: [
                        [a.scx[j], a.scy[j], a.scz[j]],
                        [b.scx[k], b.scy[k], b.scz[k]],
                    ],
                    damage: [a.hitmag - damage[0], b.hitmag - damage[1]],
                    transfers,
                    lift: contact_lift,
                    center_separation,
                    pair_separation,
                });
            }
        }
    }
    if exchanged > 0. {
        // One unit is the sum of the two horizontal impulse caps.
        *history.impact_load.entry(other_id).or_default() += exchanged / 600.;
    }
    contact
}

fn points(body: &Body, mad: &Mad, cd: CarSpec, capsized: bool) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let mut x = std::array::from_fn(|k| body.x + body.geometry.keyx[k] as f32);
    let mut y = [body.y
        + if capsized {
            (cd.flipy + mad.squash) as f32
        } else {
            body.geometry.grat as f32
        }; 4];
    let mut z = std::array::from_fn(|k| body.z + body.geometry.keyz[k] as f32);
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
    // Mad.rpy narrows before the envelope comparison, including Java's
    // saturating conversion for distances beyond i32's range.
    ((a - b) * (a - b) + (c - d) * (c - d) + (e - f) * (e - f)) as i32
}

#[cfg(all(test, feature = "legacy-oracle"))]
mod tests {
    use super::*;
    use crate::legacy_physics::{Geometry, TORNADO};

    #[test]
    fn collision_distance_narrowing_matches_java() {
        for line in include_str!("../../tests/fixtures/collision_distance.csv").lines() {
            let fields = line.split(',').collect::<Vec<_>>();
            let values: [f32; 6] = std::array::from_fn(|index| {
                f32::from_bits(u32::from_str_radix(fields[index], 16).unwrap())
            });
            assert_eq!(
                distance(
                    values[0], values[1], values[2], values[3], values[4], values[5]
                ),
                fields[6].parse::<i32>().unwrap()
            );
        }
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    fn multiplayer_impulses_match_java_reference() {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let mut c = Body {
            x: -300.0,
            y: 206.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry,
            polygons: vec![].into(),
            max_radius: 220,
        };
        let mut d = c.clone();
        d.x = -180.0;
        d.z = 80.0;
        d.xz = 45.0;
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
                Step::SOURCE,
            );
            collide(
                &mut b,
                &mut d,
                &mut a,
                &mut c,
                [1, 0],
                [TORNADO; 2],
                &mut rng,
                Step::SOURCE,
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
                x: -300.0,
                y: 206.0,
                z: 0.0,
                xz: 0.0,
                xy: 0.0,
                zy: 0.0,
                wxz: 0.0,
                geometry,
                polygons: vec![Polygon {
                    vertices: vec![[-65, -50, 55], [-40, -44, 55], [-65, -50, 80]],
                    color: [133, 186, 255],
                    material: crate::model::PolygonMaterial::Opaque,
                    paint: PaintChannel::Fixed,
                    light: crate::model::LightChannel::None,
                    surface: crate::model::SurfaceSemantics::default(),
                }]
                .into(),
                max_radius: 220,
            };
            let mut d = c.clone();
            d.x = -180.0;
            d.z = 80.0;
            d.xz = 45.0;
            d.geometry = Geometry {
                keyx: [-80, 80, -80, 80],
                keyz: [70, 70, -170, -170],
                grat: 60,
            };
            d.polygons = vec![Polygon {
                vertices: vec![[-80, -50, 70], [-55, -44, 70], [-80, -50, 95]],
                color: [133, 186, 255],
                material: crate::model::PolygonMaterial::Opaque,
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
                    Step::SOURCE,
                );
                collide(
                    &mut b,
                    &mut d,
                    &mut a,
                    &mut c,
                    [1, 0],
                    [BUILTIN_SPECS[1], BUILTIN_SPECS[0]],
                    &mut rng,
                    Step::SOURCE,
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

    fn identical_pair() -> (Mad, Body, Mad, Body) {
        let geometry = Geometry {
            keyx: [-65, 65, -65, 65],
            keyz: [55, 55, -147, -147],
            grat: 44,
        };
        let first_body = Body {
            x: 0.0,
            y: 206.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry,
            polygons: Vec::new().into(),
            max_radius: 220,
        };
        let mut second_body = first_body.clone();
        second_body.x = 20.0;
        let mut first = Mad {
            power: 98.0,
            speed: 100.0,
            ..Mad::default()
        };
        let mut second = first.clone();
        first.scz = [120.0; 4];
        second.scz = [-30.0; 4];
        (first, first_body, second, second_body)
    }

    #[test]
    fn source_identical_collision_tie_matches_java_with_either_scaling() {
        let (first, first_body, second, second_body) = identical_pair();
        let java: Vec<u8> = include_str!("../../tests/fixtures/behavior_policy.csv")
            .lines()
            .find(|line| line.starts_with("collision,"))
            .unwrap()
            .split(',')
            .skip(3)
            .map(|value| value.parse().unwrap())
            .collect();
        for scaling in [false, true] {
            let (mut a, mut b) = (first.clone(), second.clone());
            let (mut c, mut d) = (first_body.clone(), second_body.clone());
            let mut random = PhysicsRandom::default();
            let timing = Step::SOURCE.with_experimental_scaling(scaling);
            assert!(!collide(
                &mut a,
                &mut c,
                &mut b,
                &mut d,
                [0, 1],
                [TORNADO; 2],
                &mut random,
                timing
            ));
            assert!(!collide(
                &mut b,
                &mut d,
                &mut a,
                &mut c,
                [1, 0],
                [TORNADO; 2],
                &mut random,
                timing
            ));
            assert_eq!(
                [
                    u8::from(a.dominate[1]),
                    u8::from(a.caught[1]),
                    u8::from(b.dominate[0]),
                    u8::from(b.caught[0])
                ]
                .as_slice(),
                java
            );
            assert_eq!(a.scz, first.scz);
            assert_eq!(b.scz, second.scz);
        }
    }

    #[test]
    fn identical_cars_use_player_id_to_resolve_an_exact_tie() {
        let (mut first, mut first_body, mut second, mut second_body) = identical_pair();
        let mut rng = PhysicsRandom::default();

        assert!(collide(
            &mut first,
            &mut first_body,
            &mut second,
            &mut second_body,
            [0, 1],
            [TORNADO; 2],
            &mut rng,
            Step::SOURCE.with_java_bug_fixes(true),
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
            Step::SOURCE.with_java_bug_fixes(true),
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
            Step::SOURCE.with_java_bug_fixes(true),
        );

        assert!(first.dominate[1]);
        assert!(!second.dominate[0]);
        assert!(first.caught[1]);
        assert!(second.caught[0]);
    }
}

#[cfg(test)]
mod duration_tests {
    use super::*;
    use crate::legacy_physics::{Geometry, TORNADO};

    fn body() -> Body {
        Body {
            x: 0.0,
            y: 206.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: 0.0,
            wxz: 0.0,
            geometry: Geometry {
                keyx: [-65, 65, -65, 65],
                keyz: [55, 55, -147, -147],
                grat: 44,
            },
            polygons: Vec::new().into(),
            max_radius: 220,
        }
    }
    fn pair() -> (Mad, Mad) {
        let a = Mad {
            dominate: vec![false, true],
            caught: vec![false, true],
            ..Mad::default()
        };
        let b = Mad {
            dominate: vec![false; 2],
            caught: vec![false; 2],
            ..Mad::default()
        };
        (a, b)
    }

    #[test]
    fn sustained_overlap_lift_accumulates_over_contact_time() {
        let spec = CarSpec {
            lift: 30,
            ..TORNADO
        };
        for divisions in [1_u16, 2, 6, 12, 24] {
            let (mut a, mut b) = pair();
            let (mut first, mut second) = (body(), body());
            let mut random = PhysicsRandom::default();
            let timing = Step {
                authored_dt: 1.0 / f32::from(divisions),
                ..Step::SOURCE
            }
            .with_experimental_scaling(true);
            for _ in 0..divisions {
                assert!(collide(
                    &mut a,
                    &mut first,
                    &mut b,
                    &mut second,
                    [0, 1],
                    [spec; 2],
                    &mut random,
                    timing
                ));
            }
            // Two attacker probes on the same axle lie inside the 167 cm
            // source envelope for each receiver channel. Pose is prescribed, so this isolates the continuous
            // contact load from driving, gravity and impact-transfer events.
            for velocity in b.scy {
                assert!(
                    (velocity + 60.0).abs() < 0.001,
                    "{divisions} subdivisions: {velocity}"
                );
            }
        }
    }

    #[test]
    fn transfer_impulses_damage_cues_and_random_draws_do_not_scale_with_duration() {
        let spec = CarSpec {
            lift: 30,
            revlift: 15,
            ..TORNADO
        };
        let run = |timing| {
            let (mut a, mut b) = pair();
            let (mut first, mut second) = (body(), body());
            a.scx = [100.0; 4];
            a.scz = [150.0; 4];
            let mut random = PhysicsRandom::default();
            collide(
                &mut a,
                &mut first,
                &mut b,
                &mut second,
                [0, 1],
                [spec; 2],
                &mut random,
                timing,
            );
            (a, b, random)
        };
        let (a, b, random) = run(Step::SOURCE);
        for hz in [21, 60, 120, 240] {
            let (other_a, other_b, other_random) =
                run(Step::at(hz).with_experimental_scaling(true));
            assert_eq!(
                (other_a.scx, other_a.scy, other_a.scz),
                (a.scx, a.scy, a.scz)
            );
            assert_eq!((other_b.scx, other_b.scz), (b.scx, b.scz));
            assert_eq!(other_b.tire_impact_events, b.tire_impact_events);
            assert_eq!(other_random, random);
        }
    }
}
