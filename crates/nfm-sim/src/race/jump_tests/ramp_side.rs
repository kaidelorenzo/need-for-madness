//! Side approaches to real dirt-ramp collision models, not a proxy slope.
use super::*;
use crate::definition::RaceDefinition;
use std::fmt::Write;

fn ramp(model_name: &str) -> Track {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../assets/models/{model_name}.rad"));
    let model = Arc::new(
        crate::model::Model::parse_object(&std::fs::read_to_string(path).unwrap()).unwrap(),
    );
    Track::parse_stage(
        "name(Side impact)\nset(34,0,0,0)\nchk(34,0,100000,0)",
        |_| Ok(model.clone()),
    )
    .unwrap()
}

fn approaching(track: Track, sign: i32, hz: u32, experimental: bool) -> Simulation {
    let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental);
    let mut sim = Simulation::from_definition(&definition);
    let mut start = sim.snapshot();
    let car = &mut start.cars[0];
    car.body.x = sign as f32 * 1300.0;
    car.body.z = 0.0;
    car.body.y = 250.0 - car.body.geometry.grat as f32;
    car.body.xz = sign as f32 * 90.0;
    car.physics.speed = 200.0;
    car.physics.scx = [-sign as f32 * 200.0; 4];
    car.physics.scz = [0.0; 4];
    car.physics.scy = [0.0; 4];
    car.physics.mtouch = true;
    car.physics.wtouch = true;
    sim.restore(&start);
    sim
}

#[test]
fn experimental_slope_contacts_do_not_hide_solid_dirt_ramp_sides() {
    for model in ["offramp", "sofframp"] {
        let track = ramp(model);
        for sign in [-1, 1] {
            let face = track
                .trackers
                .iter()
                .find(|t| t.xy == -sign * 90 && t.z == 0)
                .unwrap();
            let boundary = f64::from(face.x - face.xy.signum() * face.radx);
            for hz in [20, 21, 60, 120, 240] {
                let mut sim = approaching(track.clone(), sign, hz, true);
                let mut rebounded = false;
                for tick in 0..hz {
                    sim.step([Input::from_bits(Input::UP).unwrap()]);
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    rebounded |= car.physics.scx.iter().sum::<f32>() * sign as f32 > 0.0;
                    for point in super::matrix_metrics::support_points(
                        car,
                        crate::legacy_physics::TORNADO.flipy,
                    ) {
                        // Only the authored finite face blocks: passing above
                        // the wall or beyond its end must remain legal.
                        if (point[1] - f64::from(face.y)).abs() < f64::from(face.rady)
                            && (point[2] - f64::from(face.z)).abs() < f64::from(face.radz)
                        {
                            let overlap = -f64::from(sign) * (point[0] - boundary);
                            assert!(
                                overlap <= 0.1,
                                "{model} {hz} Hz side={sign} tick={tick}: wheel passed through side by {overlap} cm at {point:?}"
                            );
                        }
                    }
                }
                assert!(
                    rebounded,
                    "{model} {hz} Hz side={sign}: stopped without an outward collision response"
                );
            }
        }
    }
}

#[test]
#[ignore = "rigid/query geometry at the retained-history small dirt-ramp side encounter"]
fn report_contact_history_side_geometry() {
    use crate::legacy_physics::contact_trace;
    let mut sim = approaching(ramp("sofframp"), -1, 120, true);
    let mut csv = String::from("tick,stage,roll,pitch,x,y,z,point_x,point_y,point_z\n");
    for tick in 0..26 {
        let phases = contact_trace::capture(|| sim.step([Input::from_bits(Input::UP).unwrap()]));
        if tick < 22 {
            continue;
        }
        for phase in phases {
            for k in 0..4 {
                writeln!(
                    csv,
                    "{tick},{},{},{},{},{},{},{},{},{}",
                    phase.stage,
                    phase.pose[0],
                    phase.pose[1],
                    phase.origin[0],
                    phase.origin[1],
                    phase.origin[2],
                    phase.points[0][k],
                    phase.points[1][k],
                    phase.points[2][k]
                )
                .unwrap();
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-contact-history-side-geometry.csv"),
        csv,
    )
    .unwrap();
}

#[test]
#[ignore = "compare side entry into original dirt ramps before choosing a repair"]
fn report_dirt_ramp_side_entry() {
    for model_name in ["offramp", "sofframp"] {
        let track = ramp(model_name);
        for sign in [-1, 1] {
            for (mode, hz, experimental, source) in [
                ("Rust-source", 21, false, true),
                ("current21", 21, true, false),
                ("current120", 120, true, false),
            ] {
                let mut sim = approaching(track.clone(), sign, hz, experimental);
                let mut minimum = 1300.0_f32;
                let mut maximum_lift = 0.0_f32;
                let mut exited = false;
                let mut trajectory = String::from("tick,x,y,z,roll,pitch,vx,vy,contact\n");
                for tick in 0..hz * 2 {
                    if source {
                        sim.step_legacy_reference([Input::from_bits(Input::UP).unwrap()]);
                    } else {
                        sim.step([Input::from_bits(Input::UP).unwrap()]);
                    }
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    let inward = sign as f32 * car.body.x;
                    writeln!(
                        trajectory,
                        "{tick},{},{},{},{},{},{},{},{}",
                        car.body.x,
                        car.body.y,
                        car.body.z,
                        car.physics.pxy,
                        car.physics.pzy,
                        car.physics.scx.iter().sum::<f32>() / 4.0,
                        car.physics.scy.iter().sum::<f32>() / 4.0,
                        car.physics.wtouch
                    )
                    .unwrap();
                    minimum = minimum.min(inward);
                    maximum_lift = maximum_lift.max(206.0 - car.body.y);
                    if inward < -800.0 {
                        exited = true;
                        break;
                    }
                }
                std::fs::write(
                    std::env::temp_dir()
                        .join(format!("nfm-ramp-side-{model_name}-{sign}-{mode}.csv")),
                    trajectory,
                )
                .unwrap();
                println!(
                    "RAMP_SIDE model={model_name} sign={sign} mode={mode} min_x={minimum:.2} lift_cm={maximum_lift:.2} through={exited}"
                );
            }
        }
    }
}
