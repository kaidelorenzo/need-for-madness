use super::*;
use crate::{
    car::BUILTIN_SPECS,
    legacy_physics::{Integration, Step},
    model::{LightChannel, PaintChannel, Polygon, PolygonMaterial, SurfaceSemantics},
};

fn body() -> Body {
    let polygons = [
        vec![
            [-65, -50, 55],
            [-65, -44, 80],
            [-40, -50, 55],
            [-40, -44, 80],
        ],
        vec![
            [-65, -60, 55],
            [-40, -60, 55],
            [-65, -50, 80],
            [-40, -50, 80],
        ],
    ]
    .map(|vertices| Polygon {
        vertices,
        color: [133, 186, 255],
        material: PolygonMaterial::Opaque,
        paint: PaintChannel::Fixed,
        light: LightChannel::None,
        surface: SurfaceSemantics::default(),
    });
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
        polygons: polygons.to_vec().into(),
        max_radius: 220,
    }
}

#[test]
fn wall_impulse_deformation_projection_and_rng_match_java_at_every_rate() {
    for line in include_str!("../../tests/fixtures/wall_contacts.csv").lines() {
        let fields = line.split(',').collect::<Vec<_>>();
        let slot: usize = fields[0].parse().unwrap();
        let normal: u8 = fields[1].parse().unwrap();
        let scenario: u8 = fields[2].parse().unwrap();
        for timing in [
            Step::SOURCE,
            Step::at(20),
            Step::at(30),
            Step::at(59),
            Step::at(60),
            Step::at(120),
            Step::at(144),
            Step::at(240),
        ] {
            let mut body = body();
            match scenario {
                2 => body.xz = 35.0,
                3 => body.xy = 180.0,
                4 => {
                    body.xy = 40.0;
                    body.zy = 60.0;
                }
                _ => {}
            }
            let grounded = !(2..5).contains(&scenario);
            let sign = if normal.is_multiple_of(2) { 1.0 } else { -1.0 };
            let z_axis = normal < 2;
            let radius = if scenario >= 5 { 287 } else { 100 };
            let boundary = -sign * radius as f32;
            let speed = sign
                * match scenario {
                    1 => 0.5,
                    2 => 20.0,
                    3 => 60.0,
                    4 => 80.0,
                    5 => -10.0,
                    6 => 0.0,
                    _ => 100.0,
                };
            let mut positions = [
                boundary + sign * 10.0,
                boundary + sign * 20.0,
                boundary - sign * 30.0,
                boundary - sign * 50.0,
            ];
            let mut dynamics = Mad {
                mtouch: grounded,
                scx: [if z_axis { 200.0 } else { speed }; 4],
                scz: [if z_axis { speed } else { 200.0 }; 4],
                ..Mad::default()
            };
            let tracker = Tracker {
                x: 0,
                y: 0,
                z: 0,
                radx: if z_axis { 1000 } else { radius },
                radz: if z_axis { radius } else { 1000 },
                rady: 1000,
                xy: if z_axis { 0 } else { sign as i32 * 90 },
                zy: if z_axis { sign as i32 * 90 } else { 0 },
                skid: match scenario % 3 {
                    0 => 0,
                    1 => 2,
                    _ => 5,
                },
                damage: if scenario == 1 { 400 } else { 3 },
                notwall: false,
            };
            let mut integration = Integration::default();
            let mut random = PhysicsRandom::default();
            assert!(dynamics.wall_collision(
                &tracker,
                0,
                &mut positions,
                &mut body,
                BUILTIN_SPECS[slot],
                &mut random,
                grounded,
                z_axis,
                0.0,
                &mut MotionStep::new(timing, &mut integration)
            ));
            let floats = positions
                .into_iter()
                .chain(dynamics.scx)
                .chain(dynamics.scy)
                .chain(dynamics.scz)
                .map(|value| if value == 0.0 { 0 } else { value.to_bits() })
                .collect::<Vec<_>>();
            let mut expected = fields[3..19]
                .iter()
                .map(|value| u32::from_str_radix(value, 16).unwrap())
                .collect::<Vec<_>>();
            if timing.scale != 1.0 {
                // Configured contact resolves all inward normal velocities.
                // The contacted wheel's restitution, damage and RNG still
                // match Java; equal starting normal velocities must all have
                // that same response. Tangential motion remains unchanged.
                let normal_start = if z_axis { 12 } else { 4 };
                let response = expected[normal_start];
                if scenario < 5 {
                    expected[normal_start..normal_start + 4].fill(response);
                } else if scenario == 5 {
                    expected[normal_start] = speed.to_bits();
                }
            }
            // Signed zero does not distinguish physical contact velocity.
            for bits in &mut expected {
                if f32::from_bits(*bits) == 0.0 {
                    *bits = 0;
                }
            }
            assert_eq!(
                floats, expected,
                "slot {slot}, normal {normal}, scenario {scenario}, dt {}",
                timing.scale
            );
            assert_eq!(dynamics.hitmag, fields[19].parse().unwrap());
            assert_eq!(dynamics.skid, fields[20].parse().unwrap());
            assert_eq!(fields[21], "0");
            let vertices = body
                .polygons
                .iter()
                .flat_map(|polygon| polygon.vertices.iter().flatten())
                .copied()
                .collect::<Vec<_>>();
            let expected = fields[22..46]
                .iter()
                .map(|value| value.parse::<i32>().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(
                vertices, expected,
                "deformation slot {slot}, normal {normal}, scenario {scenario}"
            );
            assert_eq!(
                random.random().to_bits(),
                u32::from_str_radix(fields[46], 16).unwrap()
            );
        }
    }
}

#[test]
fn motor_pressure_is_a_constraint_but_even_a_slow_real_collision_is_an_impact() {
    for hz in [20, 30, 59, 60, 120, 144, 240] {
        let dt = Step::at(hz).scale;
        for incoming in [0.0, 0.5] {
            let mut body = body();
            let motor = 4.0 * dt;
            let mut dynamics = Mad {
                scz: [incoming + motor; 4],
                mtouch: true,
                ..Mad::default()
            };
            let mut positions = [-90.0, -80.0, -130.0, -150.0];
            let tracker = Tracker {
                x: 0,
                y: 0,
                z: 0,
                radx: 1000,
                rady: 1000,
                radz: 100,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 1000,
                notwall: false,
            };
            let mut integration = Integration::default();
            dynamics.wall_collision(
                &tracker,
                0,
                &mut positions,
                &mut body,
                TORNADO,
                &mut PhysicsRandom::default(),
                true,
                true,
                motor,
                &mut MotionStep::new(Step::at(hz), &mut integration),
            );
            if incoming == 0.0 {
                assert_eq!(dynamics.scz[0], 0.0);
                assert_eq!(dynamics.hitmag, 0);
                assert_eq!(dynamics.skid, 0);
            } else {
                assert!(dynamics.scz[0] < 0.0);
                assert!(dynamics.hitmag > 0, "{hz} Hz lost a real low-speed impact");
                assert_eq!(dynamics.skid, 2);
            }
        }
    }
}
