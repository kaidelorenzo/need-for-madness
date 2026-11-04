//! Measurements through the real display transform; no window/GPU is required.
use super::*;
use ggrs::{GameStateCell, GgrsRequest, InputStatus};
use nfm_sim::{
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    race::{CarSnapshot, Simulation, Track},
    rollback::RollbackState,
};
use std::fmt::Write;

fn replay(hz: u32, roll: f32, pitch: f32, gap: f32, spread: f32) -> RollbackState {
    replay_with_contacts(hz, roll, pitch, gap, spread, false)
}
fn replay_with_contacts(
    hz: u32,
    roll: f32,
    pitch: f32,
    gap: f32,
    spread: f32,
    contacts: bool,
) -> RollbackState {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
    .with_experimental_contacts(contacts);
    let sim = Simulation::from_definition(&definition);
    let mut initial = sim.snapshot();
    let c = &mut initial.cars[0];
    c.body.x = 0.0;
    c.body.y = 0.0;
    c.body.z = 0.0;
    c.body.xz = 0.0;
    c.body.xy = roll;
    c.body.zy = pitch;
    c.physics.pxy = roll;
    c.physics.pzy = pitch;
    c.physics.speed = 240.0;
    c.physics.power = 98.0;
    c.physics.scx.fill(0.0);
    c.physics.scz.fill(240.0);
    c.physics.scy = [
        125.0 - spread,
        125.0 - spread,
        125.0 + spread,
        125.0 + spread,
    ];
    c.physics.mtouch = false;
    c.physics.wtouch = false;
    let g = c.body.geometry;
    let low = (0..4)
        .map(|k| {
            -(physical_rotation(c) * model_position([g.keyx[k], g.grat, g.keyz[k]])).y
                / super::super::LEGACY_SCALE
        })
        .fold(f32::NEG_INFINITY, f32::max);
    c.body.y = (250.0 - low - gap).floor();
    let mut state = RollbackState::new(sim);
    let cell = GameStateCell::default();
    cell.save(0, Some(initial), None);
    state
        .apply(vec![GgrsRequest::LoadGameState { cell, frame: 0 }])
        .unwrap();
    state
}

fn physical(old: &CarSnapshot, new: &CarSnapshot, alpha: f32) -> Transform {
    Transform::from_translation(
        super::super::physical_position(old).lerp(super::super::physical_position(new), alpha),
    )
    .with_rotation(physical_rotation(old).slerp(physical_rotation(new), alpha))
}
fn body_gap(car: &CarSnapshot, pose: &Transform) -> f32 {
    car.body
        .polygons
        .iter()
        .flat_map(|p| p.vertices.iter().copied())
        .map(|v| pose.transform_point(model_position(v)).y)
        .fold(f32::INFINITY, f32::min)
        * 100.0
}
fn anchor_gap(car: &CarSnapshot, pose: &Transform) -> f32 {
    let g = car.body.geometry;
    (0..4)
        .map(|k| {
            pose.transform_point(model_position([g.keyx[k], g.grat, g.keyz[k]]))
                .y
        })
        .fold(f32::INFINITY, f32::min)
        * 100.0
}

struct Tire {
    center: Vec3,
    radius: f32,
    half_width: f32,
    steering: bool,
    vertices: Vec<Vec3>,
}
fn tires(car: &CarSnapshot) -> Vec<Tire> {
    use bevy::mesh::VertexAttributeValues;
    let mut cache = super::super::car_assets::CarRenderAssets::default();
    let mut meshes = Assets::<Mesh>::default();
    car.wheels
        .iter()
        .map(|wheel| {
            let parts = cache.wheel(&mut meshes, wheel, nfm_sim::model::RimStyle::default());
            let Some(VertexAttributeValues::Float32x3(vertices)) = meshes
                .get(&parts.tire)
                .unwrap()
                .attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("tire positions")
            };
            Tire {
                center: model_position(wheel.center),
                radius: parts.radius,
                half_width: vertices.iter().map(|v| v[1].abs()).fold(0.0, f32::max),
                steering: wheel.steering,
                vertices: vertices.iter().copied().map(Vec3::from_array).collect(),
            }
        })
        .collect()
}
// Ideal-cylinder lower bound using the actual tire mesh radius/width. It is
// independent of spin; the polygonal mesh can only be slightly higher.
fn tire_gap(tires: &[Tire], pose: &Transform, steering: f32) -> f32 {
    tires
        .iter()
        .map(|t| {
            let local = if t.steering {
                Quat::from_rotation_y(steering.to_radians())
            } else {
                Quat::IDENTITY
            };
            let axis = pose.rotation * local * Vec3::X;
            let reach =
                t.half_width * axis.y.abs() + t.radius * (1.0 - axis.y * axis.y).max(0.0).sqrt();
            pose.transform_point(t.center).y - reach
        })
        .fold(f32::INFINITY, f32::min)
        * 100.0
}

#[test]
#[ignore = "display/body/tire/anchor clearance joined with solver phases by snapshot digest"]
fn report_landing_display_layers() {
    for (name, roll, pitch, gap, spread) in [
        ("steep", 0.0, 55.0, 6.0, 0.0),
        ("combined", 20.0, 65.0, 75.0, 30.0),
        ("high-combined", 20.0, 65.0, 2000.0, 30.0),
    ] {
        for (hz, contacts) in [
            (21, false),
            (120, false),
            (240, false),
            (21, true),
            (120, true),
            (240, true),
        ] {
            let mut state = replay_with_contacts(hz, roll, pitch, gap, spread, contacts);
            let tires = tires(&state.snapshot().cars[0]);
            let mut csv = String::from(
                "tick,time_ms,alpha,digest,origin_cm,physical_anchor_cm,physical_body_cm,physical_tire_cm,followed_body_cm,display_body_cm,display_tire_cm,display_tire_mesh_zero_spin_cm,body_only_tire_cm,contact_lift_cm,floor_lift_cm,physical_roll,physical_pitch,followed_roll,followed_pitch,mean_vy,contact,full,vy0,vy1,vy2,vy3\n",
            );
            for tick in 1..=hz * 3 {
                let before = state.snapshot();
                state
                    .apply(vec![GgrsRequest::AdvanceFrame {
                        inputs: vec![(Input::NEUTRAL, InputStatus::Confirmed)],
                    }])
                    .unwrap();
                let after = state.snapshot();
                let old = &before.cars[0];
                let new = &after.cars[0];
                for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let physical = physical(old, new, alpha);
                    let followed = Transform::from_translation(
                        super::super::interpolated_position(old, new, alpha),
                    )
                    .with_rotation(rotation(old).slerp(rotation(new), alpha));
                    let display = super::super::interpolated_transform(old, new, alpha);
                    let steering = old.body.wxz + (new.body.wxz - old.body.wxz) * alpha;
                    let mut body_only = followed;
                    body_only.translation.y +=
                        floor_offset(&new.body.polygons, &physical, &followed);
                    let values = [
                        physical.translation.y * 100.0,
                        anchor_gap(new, &physical),
                        body_gap(new, &physical),
                        tire_gap(&tires, &physical, steering),
                        body_gap(new, &followed),
                        body_gap(new, &display),
                        tire_gap(&tires, &display, steering),
                        tire_mesh_gap(&tires, &display, steering, 0.0),
                        tire_gap(&tires, &body_only, steering),
                        (followed.translation.y - physical.translation.y) * 100.0,
                        (display.translation.y - followed.translation.y) * 100.0,
                        new.physics.pxy,
                        new.physics.pzy,
                        new.body.xy,
                        new.body.zy,
                        new.physics.scy.into_iter().sum::<f32>() / 4.0,
                        f32::from(u8::from(new.physics.wtouch)),
                        f32::from(u8::from(new.physics.mtouch)),
                    ];
                    writeln!(
                        csv,
                        "{tick},{},{alpha},{},{},{}",
                        (f64::from(tick - 1) + f64::from(alpha)) * 1000.0 / f64::from(hz),
                        after.digest(),
                        values.map(|v| v.to_string()).join(","),
                        new.physics.scy.map(|v| v.to_string()).join(",")
                    )
                    .unwrap();
                }
                assert_eq!(state.snapshot(), after, "measurement cannot alter physics");
            }
            std::fs::write(
                std::env::temp_dir().join(format!(
                    "nfm-display-layers-{name}-{hz}{}.csv",
                    if contacts { "-retained" } else { "" }
                )),
                csv,
            )
            .unwrap();
        }
    }
}

fn tire_mesh_gap(tires: &[Tire], pose: &Transform, steering: f32, spin: f32) -> f32 {
    tires
        .iter()
        .flat_map(|t| {
            let wheel = super::super::wheels::wheel_rotation(steering, spin, t.steering);
            t.vertices
                .iter()
                .map(move |v| pose.transform_point(t.center + wheel * *v).y)
        })
        .fold(f32::INFINITY, f32::min)
        * 100.0
}

#[test]
fn measured_tire_envelope_tracks_actual_mesh_clearance_across_spin_and_tilt() {
    let state = replay(120, 20.0, 65.0, 75.0, 30.0);
    let tires = tires(&state.snapshot().cars[0]);
    for (roll, pitch) in [
        (0.0_f32, 0.0_f32),
        (20.0, 65.0),
        (-60.0, 30.0),
        (180.0, 0.0),
        (7.0, 3.0),
    ] {
        let pose = Transform::from_xyz(0.0, 2.0, 0.0).with_rotation(
            Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_z(roll.to_radians()),
        );
        for steering in [0.0, 25.0] {
            let envelope = tire_gap(&tires, &pose, steering);
            for phase in 0..64 {
                let spin = f32::from(u8::try_from(phase).unwrap()) * std::f32::consts::TAU / 64.0;
                let mesh = tire_mesh_gap(&tires, &pose, steering, spin);
                assert!(mesh >= envelope - 0.0001);
                assert!(
                    mesh - envelope < 0.25,
                    "cylinder bound must stay within 2.5 mm of actual tires"
                );
            }
        }
    }
}

#[test]
fn large_landing_keeps_display_tires_clear_when_physical_tires_are_clear() {
    let mut reproduced = false;
    for hz in [120, 240] {
        let mut state = replay(hz, 20.0, 65.0, 2000.0, 30.0);
        let tires = tires(&state.snapshot().cars[0]);
        for _ in 0..hz * 2 {
            let before = state.snapshot();
            state
                .apply(vec![GgrsRequest::AdvanceFrame {
                    inputs: vec![(Input::NEUTRAL, InputStatus::Confirmed)],
                }])
                .unwrap();
            let after = state.snapshot();
            let old = &before.cars[0];
            let new = &after.cars[0];
            for alpha in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let physical = physical(old, new, alpha);
                let steering = old.body.wxz + (new.body.wxz - old.body.wxz) * alpha;
                if tire_gap(&tires, &physical, steering) < 0.0 {
                    continue;
                }
                let mut body_only = Transform::from_translation(
                    super::super::interpolated_position(old, new, alpha),
                )
                .with_rotation(rotation(old).slerp(rotation(new), alpha));
                body_only.translation.y += floor_offset(&new.body.polygons, &physical, &body_only);
                reproduced |= tire_gap(&tires, &physical, steering) > 20.0
                    && tire_mesh_gap(&tires, &body_only, steering, 0.0) < -5.0;
                let display = super::super::interpolated_transform(old, new, alpha);
                assert!(
                    tire_gap(&tires, &display, steering) >= -0.001,
                    "{hz} Hz alpha {alpha}: display tire clips a physically clear floor"
                );
            }
            assert_eq!(state.snapshot(), after);
        }
    }
    assert!(reproduced, "exercise the old body-only clearance omission");
}
