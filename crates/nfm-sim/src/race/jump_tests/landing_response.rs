//! Short landing observations separate physical response from body following.
use super::{contacts::before_contact, *};

fn angle_delta(before: f32, after: f32) -> f32 {
    (after - before + 180.0).rem_euclid(360.0) - 180.0
}

#[test]
#[ignore = "gameplay target requires new qualification after removing unsupported source-rule replacements; see docs/current-work-plan.md"]
fn a_rebounding_car_can_leave_flat_ground_even_with_a_small_step() {
    for hz in [20, 21, 60, 120, 240] {
        let definition = contacts::definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        {
            let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scy = [-20.0; 4];
            physics.mtouch = true;
            physics.wtouch = true;
        }
        let before = simulation.snapshot().cars[0].body.y;
        simulation.step([Input::NEUTRAL]);
        let state = simulation.snapshot();
        let car = &state.cars[0];
        assert!(car.physics.scy.iter().all(|v| *v < 0.0));
        assert!(
            car.body.y < before,
            "{hz} Hz clamped an upward-moving car to flat ground"
        );
        assert!(
            !car.physics.wtouch,
            "{hz} Hz retained contact while moving away from the ground"
        );
    }
}

#[test]
#[ignore = "gameplay target requires new qualification after removing unsupported source-rule replacements; see docs/current-work-plan.md"]
fn a_flat_landing_rebounds_instead_of_reacquiring_the_contact_margin() {
    for hz in [20, 21, 60, 120, 240] {
        let definition = contacts::definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        {
            let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scy = [100.0; 4];
            physics.mtouch = false;
            physics.wtouch = false;
        }
        simulation.step([Input::NEUTRAL]);
        let impact = simulation.snapshot();
        assert!(impact.cars[0].physics.wtouch);
        assert!(impact.cars[0].physics.scy.iter().all(|v| *v < 0.0));
        simulation.step([Input::NEUTRAL]);
        let rebound = simulation.snapshot();
        assert!(
            rebound.cars[0].body.y < impact.cars[0].body.y,
            "{hz} Hz absorbed the rebound by projecting the car back to the ground"
        );
        assert!(!rebound.cars[0].physics.wtouch);
    }
}

#[test]
#[ignore = "landing-response observations, not cross-rate trajectory targets"]
fn report_landing_response() {
    for (name, roll, pitch) in [
        ("rear20", 0.0, 20.0),
        ("rear45", 0.0, 45.0),
        ("side20", 20.0, 0.0),
        ("combined", 40.0, 20.0),
    ] {
        let base = contacts::definition();
        let state = before_contact(&base, roll, pitch);
        for speed in [0.0, 180.0] {
            for (mode, hz) in [(false, 21), (false, 120), (true, 21), (true, 120)] {
                let definition = base
                    .clone()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_experimental_scaling(mode);
                let mut simulation = Simulation::from_definition(&definition);
                let mut state = state.clone();
                state.cars[0].physics.speed = speed;
                state.cars[0].physics.scz = [speed; 4];
                simulation.restore(&state);
                let mut physical_travel = 0.0;
                let mut visual_travel = 0.0;
                let mut peak_lag = 0.0_f32;
                let mut peak_up = 0.0_f32;
                let mut peak_physical_rate = 0.0_f32;
                let mut peak_visual_rate = 0.0_f32;
                for tick in 0..hz {
                    let before = simulation.snapshot();
                    simulation.step([Input::NEUTRAL]);
                    let after = simulation.snapshot();
                    let a = &before.cars[0];
                    let b = &after.cars[0];
                    let physical = angle_delta(a.physics.pxy, b.physics.pxy)
                        .hypot(angle_delta(a.physics.pzy, b.physics.pzy));
                    let visual =
                        angle_delta(a.body.xy, b.body.xy).hypot(angle_delta(a.body.zy, b.body.zy));
                    physical_travel += physical;
                    visual_travel += visual;
                    peak_physical_rate = peak_physical_rate.max(physical * hz as f32);
                    peak_visual_rate = peak_visual_rate.max(visual * hz as f32);
                    peak_lag = peak_lag.max(
                        angle_delta(b.body.xy, b.physics.pxy)
                            .hypot(angle_delta(b.body.zy, b.physics.pzy)),
                    );
                    peak_up = peak_up.max(-b.physics.scy.into_iter().sum::<f32>() / 4.0);
                    if tick + 1 == hz / 4 || tick + 1 == hz {
                        println!(
                            "LANDING_FEEL name={name} speed={speed} mode={mode:?} hz={hz} seconds={:.3} physical_travel={physical_travel:.2} visual_travel={visual_travel:.2} physical_rate={peak_physical_rate:.1} visual_rate={peak_visual_rate:.1} lag={peak_lag:.2} up={peak_up:.2} pitch={:.2} roll={:.2}",
                            (tick + 1) as f32 / hz as f32,
                            b.physics.pzy,
                            b.physics.pxy
                        );
                    }
                }
            }
        }
    }
}

/// The source advances every point horizontally by the mean wheel velocity,
/// but vertically by its own velocity. For an edge r, d|r|/dt = r·dv/|r|.
/// A rigid edge has zero length rate. This observes the unconstrained motion
/// supplied to the pose fit; it is not, by itself, an energy or glitch oracle.
fn wheel_patch_strain(car: &CarSnapshot) -> f32 {
    let heights = contacts::flat_ground_wheel_heights(car);
    let geometry = car.body.geometry;
    [(0, 1), (0, 2), (1, 3), (2, 3)]
        .map(|(a, b)| {
            let length = ((geometry.keyx[a] - geometry.keyx[b]) as f32)
                .hypot((geometry.keyz[a] - geometry.keyz[b]) as f32);
            ((heights[a] - heights[b]) * (car.physics.scy[a] - car.physics.scy[b]) / length).abs()
        })
        .into_iter()
        .fold(0.0, f32::max)
}

#[test]
#[ignore = "per-tick angled contact trace"]
fn trace_angled_landing() {
    let base = contacts::definition();
    let initial = before_contact(&base, 0.0, 20.0);
    for hz in [21, 120] {
        let definition = base.clone().with_tick_hz(hz).unwrap();
        let mut sim = Simulation::from_definition(&definition);
        sim.restore(&initial);
        for tick in 0..hz / 2 {
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let after = sim.snapshot();
            let a = &before.cars[0];
            let b = &after.cars[0];
            println!(
                "ANGLE_TRACE hz={hz} tick={tick} pitch={:.2}->{:.2} y={:.2}->{:.2} scy={:?}->{:?} mtouch={} wtouch={} edge_strain={:.3}",
                a.physics.pzy,
                b.physics.pzy,
                a.body.y,
                b.body.y,
                a.physics.scy,
                b.physics.scy,
                b.physics.mtouch,
                b.physics.wtouch,
                wheel_patch_strain(b)
            );
        }
    }
}

#[test]
#[ignore = "contact timing sensitivity observations"]
fn report_landing_contact_timing() {
    for (roll, pitch) in [(0.0, 20.0), (0.0, 45.0), (20.0, 0.0)] {
        let base = contacts::definition();
        let initial = before_contact(&base, roll, pitch);
        for hz in [21, 120] {
            let definition = base.clone().with_tick_hz(hz).unwrap();
            let mut least = f32::INFINITY;
            let mut most = 0.0_f32;
            let mut spin_min = f32::INFINITY;
            let mut spin_max = 0.0_f32;
            for offset in 0..=20 {
                let mut sim = Simulation::from_definition(&definition);
                let mut initial = initial.clone();
                initial.cars[0].body.y += offset as f32 * 0.25;
                sim.restore(&initial);
                let mut travel = 0.0;
                let mut rebound_spin = None;
                for _ in 0..hz / 2 {
                    let before = sim.snapshot();
                    sim.step([Input::NEUTRAL]);
                    let after = sim.snapshot();
                    let a = &before.cars[0].physics;
                    let b = &after.cars[0].physics;
                    travel += angle_delta(a.pxy, b.pxy).hypot(angle_delta(a.pzy, b.pzy));
                    if rebound_spin.is_none() && !b.wtouch && b.scy.iter().all(|v| *v < 0.0) {
                        let spin = (b.scy[0] + b.scy[1] - b.scy[2] - b.scy[3])
                            .abs()
                            .max((b.scy[0] + b.scy[2] - b.scy[1] - b.scy[3]).abs())
                            / 2.0;
                        rebound_spin = Some(spin);
                    }
                }
                let spin = rebound_spin.expect("angled impact must produce an airborne rebound");
                spin_min = spin_min.min(spin);
                spin_max = spin_max.max(spin);
                least = least.min(travel);
                most = most.max(travel);
            }
            println!(
                "CONTACT_TIMING roll={roll} pitch={pitch} hz={hz} travel={least:.2}..{most:.2} axle_velocity_difference={spin_min:.2}..{spin_max:.2}"
            );
        }
    }
}

// Keep a residual axle-velocity difference far from all surfaces. This isolates
// the post-impact tumble from restitution, acquisition margins and new contacts.
fn airborne_rebound_rate(mode: bool, hz: u32) -> f32 {
    let definition = contacts::definition()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(mode);
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.y = -10000.0;
        body.zy = -20.0;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pzy = -20.0;
        physics.scy = [0.0, 0.0, -5.0, -5.0];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    for _ in 0..hz / 4 {
        sim.step([Input::NEUTRAL]);
    }
    let state = sim.snapshot();
    let car = &state.cars[0];
    assert!(!car.physics.wtouch);
    let seconds = (hz / 4) as f32 / hz as f32;
    angle_delta(-20.0, car.physics.pzy) / seconds
}

#[test]
fn experimental_airborne_rebound_does_not_accelerate_with_tick_rate() {
    let rates = [20, 21, 60, 120, 240].map(|hz| airborne_rebound_rate(true, hz));
    assert!(rates.iter().all(|rate| rate.is_finite() && *rate < 0.0));
    let slowest = rates.into_iter().fold(f32::INFINITY, f32::min);
    let fastest = rates.into_iter().fold(f32::NEG_INFINITY, f32::max);
    // Less than 0.5 degrees/s spread in a short, uninterrupted free-flight
    // window. Java's per-frame fallback instead spreads from 20 to 240 deg/s.
    assert!(fastest - slowest < 0.5, "rebound rotation rates: {rates:?}");
}

#[test]
#[ignore = "isolate rebound rotation from later ground impacts"]
fn report_airborne_rebound_rotation() {
    for mode in [false, true] {
        for hz in [20, 21, 60, 120, 240] {
            let rate = airborne_rebound_rate(mode, hz);
            println!("AIRBORNE_REBOUND mode={mode:?} hz={hz} degrees_per_second={rate:.2}");
        }
    }
}

// Measure actual support clearance after impact, not a raw wheel velocity or
// visible-body lag. Use the active roof offset when the solver is capsized.
fn side_landing_clearance(roll: f32, experimental_scaling: bool, hz: u32) -> (f32, f32) {
    let base = contacts::definition();
    let initial = before_contact(&base, roll, 0.0);
    let definition = base
        .with_experimental_scaling(experimental_scaling)
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    sim.restore(&initial);
    let mut contacted = false;
    let mut clearance = 0.0_f32;
    let mut airborne_ticks = 0;
    for _ in 0..hz {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[0];
        contacted |= car.physics.wtouch;
        if contacted {
            let mut observed = car.clone();
            if car.physics.capsized {
                observed.body.geometry.grat =
                    definition.cars()[0].spec().flipy + car.physics.squash;
            }
            let lowest = contacts::flat_ground_wheel_heights(&observed)
                .into_iter()
                .fold(f32::NEG_INFINITY, f32::max);
            clearance = clearance.max(250.0 - lowest);
            if !car.physics.wtouch {
                airborne_ticks += 1;
            }
        }
    }
    assert!(contacted, "drop must reach the floor");
    (clearance, airborne_ticks as f32 / hz as f32)
}

#[test]
#[ignore = "gameplay target requires new qualification after removing unsupported source-rule replacements; see docs/current-work-plan.md"]
fn angled_impacts_rebound_beyond_the_contact_skin_at_every_rate() {
    for hz in [20, 21, 59, 120, 144, 240] {
        for roll in [-90.0, -60.0, -45.0, -20.0, 20.0, 45.0, 60.0, 90.0] {
            let (clearance, airborne_seconds) = side_landing_clearance(roll, true, hz);
            let skin = 5.0 * LEGACY_UPDATES_PER_SECOND / hz as f32;
            assert!(
                clearance > skin && airborne_seconds > 0.0,
                "{hz} Hz roll={roll}: rebound={clearance:.2} cm, contact skin={skin:.2}, airborne={airborne_seconds:.3} s"
            );
        }
    }
}

#[test]
fn side_impact_restitution_and_replay_do_not_require_both_sides_to_land_together() {
    use crate::{legacy_physics::sin, rollback::SyncTest};
    let base = contacts::definition();
    for hz in [20, 21, 59, 120, 144, 240] {
        for roll in [-90.0, 90.0] {
            let mut initial = before_contact(&base, roll, 0.0);
            initial.frame = 0;
            let definition = base
                .clone()
                .with_tick_hz(hz)
                .unwrap()
                .with_experimental_scaling(true);
            let make_sim = || {
                let mut sim = Simulation::from_definition(&definition);
                sim.restore(&initial);
                sim
            };
            let mut sim = make_sim();
            let mut replay = SyncTest::new(make_sim()).unwrap();
            let mut reflected = [false; 4];
            for _ in 0..hz / 2 {
                let before = sim.snapshot();
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let after = sim.snapshot();
                assert_eq!(after, replay.snapshot());
                let a = &before.cars[0].physics;
                let b = &after.cars[0].physics;
                // This short flight has no support-driven grip or rough-road
                // forces. Every wheel either free-falls or receives the source
                // angle-dependent impact impulse exactly once on entry.
                assert!(!a.mtouch);
                let factor = (definition.cars()[0].spec().bounce
                    + ((sin(a.pxy).abs() + sin(a.pzy).abs()) / 3.0).min(0.4))
                .max(1.1);
                for (wheel, seen) in reflected.iter_mut().enumerate() {
                    let incoming = a.scy[wheel] + 7.0 * LEGACY_UPDATES_PER_SECOND / hz as f32;
                    if incoming > 0.0 && b.scy[wheel] < 0.0 {
                        let expected = incoming - (incoming * factor).abs();
                        assert!(
                            (b.scy[wheel] - expected).abs() < 0.001,
                            "{hz} Hz roll={roll} wheel={wheel}: impact velocity {} != {expected}",
                            b.scy[wheel]
                        );
                        *seen = true;
                    } else {
                        assert!(
                            (b.scy[wheel] - incoming).abs() < 0.001,
                            "{hz} Hz roll={roll} wheel={wheel}: unexpected non-impact velocity change"
                        );
                    }
                }
            }
            // This test validates actual reflections and replay. The opposite
            // side need not land within this window, or during the same bounce.
            assert!(
                reflected.into_iter().any(|seen| seen),
                "{hz} Hz roll={roll}: fixture must observe a real impact"
            );
            assert!(replay.state.rollbacks > 0);
        }
    }
}

#[test]
#[ignore = "side-landing gameplay observations, not cross-rate targets"]
fn report_side_landing_clearance() {
    for roll in [20.0, 45.0, 60.0, 90.0] {
        for (experimental_scaling, hz) in [
            (false, 21),
            (false, 120),
            (true, 21),
            (true, 60),
            (true, 120),
            (true, 240),
        ] {
            let (clearance, airborne_seconds) =
                side_landing_clearance(roll, experimental_scaling, hz);
            println!(
                "SIDE_CLEARANCE roll={roll} experimental_scaling={experimental_scaling:?} hz={hz} clearance_cm={clearance:.2} airborne_seconds={airborne_seconds:.3}"
            );
        }
    }
}

#[test]
#[ignore = "bounded side-impact motion and contact trace"]
fn trace_side_rebound() {
    let base = contacts::definition();
    let initial = before_contact(&base, 90.0, 0.0);
    for (experimental, hz) in [
        (false, 21),
        (true, 21),
        (true, 60),
        (true, 120),
        (true, 240),
    ] {
        let definition = base
            .clone()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(experimental);
        let mut sim = Simulation::from_definition(&definition);
        sim.restore(&initial);
        for tick in 0..hz / 2 {
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let car = &state.cars[0];
            if car.physics.wtouch {
                println!(
                    "SIDE_IMPACT experimental={experimental} hz={hz} seconds={:.4} incoming_roll={:.3} outgoing_roll={:.3} y={:.3} before_vy={:?} after_vy={:?} full={}",
                    (tick + 1) as f32 / hz as f32,
                    before.cars[0].physics.pxy,
                    car.physics.pxy,
                    car.body.y,
                    before.cars[0].physics.scy,
                    car.physics.scy,
                    car.physics.mtouch
                );
            }
        }
    }
}
