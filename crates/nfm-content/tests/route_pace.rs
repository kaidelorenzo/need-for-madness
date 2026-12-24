//! Paired single-car route comparison, using ordinary simulation and controls.
use nfm_content::{Catalog, RaceOptions};
use nfm_sim::{
    ai::config::{Profile, Racing},
    input::Input,
    race::{Axis, Simulation},
    roster::PlayerCount,
};
use std::time::{Duration, Instant};

#[test]
#[ignore = "comparative first-lap report across all original stages"]
#[allow(
    clippy::cast_precision_loss,
    reason = "Diagnostic distances in world coordinates"
)]
fn report_route_pace() {
    const HZ: u32 = 120;
    println!(
        "stage,ticks,finished,gates,misses,outside_ticks,wall_hits,landings,clean_landings,step_ns"
    );
    let mut catalog = Catalog::embedded();
    let cars = vec![
        catalog.car("2000tornados").unwrap(),
        catalog.car("leadoxide").unwrap(),
    ];
    for stage in 1..=32 {
        let mut track = catalog.stage(&stage.to_string()).unwrap();
        // Keep the human slot away from the racing line.
        track.grid[0].x = 1_000_000;
        let def = RaceOptions {
            stage: stage.to_string(),
            bots: 1,
            laps: Some(1),
            tick_hz: HZ,
            ai: vec![Profile::advanced_racer()],
            ..Default::default()
        }
        .assemble(track, cars.clone(), PlayerCount::new(1).unwrap())
        .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let initial = sim.snapshot();
        let mut previous = (initial.cars[1].body.x, initial.cars[1].body.z);
        let mut gate = 0;
        let mut elapsed = Duration::ZERO;
        let (mut misses, mut outside, mut hits, mut flights, mut clean, mut air) =
            (0, 0, 0, 0, 0, 0);
        let mut wall = false;
        for tick in 1..=HZ * 60 {
            let start = Instant::now();
            sim.step([Input::NEUTRAL]);
            elapsed += start.elapsed();
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[1];
            let me = &sim.ai_observations()[1];
            let off = me.route.is_some_and(|road| {
                (me.position[0] - road.center[0]).hypot(me.position[2] - road.center[2])
                    > f32::from(Racing::default().corridor_width)
            });
            outside += u32::from(off);
            hits += u32::from(!wall && me.contact.wall);
            wall = me.contact.wall;
            if me.contact.supported() {
                if air >= HZ / 4 {
                    flights += 1;
                    clean += u32::from(!off && !wall && !me.contact.capsized);
                }
                air = 0;
            } else {
                air += 1;
            }
            let finished = car.progress.completed_laps > 0;
            if !finished && car.progress.next_checkpoint == gate && me.checkpoint_distance < 3000.0
            {
                let cp = &def.track().checkpoints[gate];
                let (a, b, plane) = match cp.axis {
                    Axis::X => (previous.0, car.body.x, cp.x as f32),
                    Axis::Z => (previous.1, car.body.z, cp.z as f32),
                };
                misses += u32::from((a < plane) != (b < plane));
            }
            gate = car.progress.next_checkpoint;
            previous = (car.body.x, car.body.z);
            if finished || tick == HZ * 60 || car.physics.is_destroyed() {
                let gates = if finished {
                    def.track().checkpoints.len()
                } else {
                    gate
                };
                let ns = elapsed.as_nanos() / u128::from(tick);
                println!(
                    "{stage},{tick},{finished},{gates},{misses},{outside},{hits},{flights},{clean},{ns}"
                );
                break;
            }
        }
    }
}
