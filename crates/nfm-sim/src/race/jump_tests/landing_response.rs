//! Short landing observations separate physical response from body following.
use super::{contacts::before_contact, *};
use crate::legacy_physics::PhysicsMode;

fn angle_delta(before: f32, after: f32) -> f32 {
    (after - before + 180.0).rem_euclid(360.0) - 180.0
}

#[test]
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
            for (mode, hz) in [
                (PhysicsMode::Legacy, 21),
                (PhysicsMode::Legacy, 120),
                (PhysicsMode::Revised, 21),
                (PhysicsMode::Revised, 120),
            ] {
                let definition = base.clone().with_tick_hz(hz).unwrap().with_physics(mode);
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
fn airborne_rebound_rate(mode: PhysicsMode, hz: u32) -> f32 {
    let definition = contacts::definition()
        .with_tick_hz(hz)
        .unwrap()
        .with_physics(mode);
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
fn revised_airborne_rebound_does_not_accelerate_with_tick_rate() {
    let rates = [20, 21, 60, 120, 240].map(|hz| airborne_rebound_rate(PhysicsMode::Revised, hz));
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
    for mode in [PhysicsMode::Legacy, PhysicsMode::Revised] {
        for hz in [20, 21, 60, 120, 240] {
            let rate = airborne_rebound_rate(mode, hz);
            println!("AIRBORNE_REBOUND mode={mode:?} hz={hz} degrees_per_second={rate:.2}");
        }
    }
}

#[test]
#[ignore = "known Revised contact/pose mismatch: stored corner rebound still moves inward"]
fn an_isolated_corner_rebound_moves_the_contact_point_outward() {
    let car = CarDefinition::tornado();
    let geometry = car.geometry();
    let track = Track {
        trackers: vec![Tracker {
            x: geometry.keyx[0],
            y: -250,
            z: geometry.keyz[0],
            radx: 10,
            rady: 100,
            radz: 10,
            xy: 0,
            zy: 0,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        ..Track::default()
    };
    let definition = RaceDefinition::new(track, vec![car.clone()], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let mut impact = Simulation::from_definition(&definition);
    let entity = impact.entities[0];
    {
        let mut body = impact.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 0.0;
        body.y = -300.0;
    }
    {
        let mut physics = impact.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.scy = [40.0; 4];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    impact.step([Input::NEUTRAL]);
    let rebound = impact.snapshot();
    assert!(
        rebound.cars[0].physics.wtouch,
        "the raised patch must catch only the first corner"
    );
    // Remove the patch for one probe tick so another positional projection
    // cannot hide the direction of the post-impact chassis motion.
    let free_definition = RaceDefinition::new(Track::default(), vec![car], 0)
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let mut free = Simulation::from_definition(&free_definition);
    free.restore(&rebound);
    free.step([Input::NEUTRAL]);
    let after = free.snapshot();
    let before_y = contacts::flat_ground_wheel_heights(&rebound.cars[0])[0];
    let after_y = contacts::flat_ground_wheel_heights(&after.cars[0])[0];
    println!(
        "CORNER_RESPONSE point_y={before_y:.6}->{after_y:.6} stored_velocity={:.6}->{:.6}",
        rebound.cars[0].physics.scy[0], after.cars[0].physics.scy[0]
    );
    assert!(
        rebound.cars[0].physics.scy[0] < 0.0 && after.cars[0].physics.scy[0] < 0.0,
        "gravity must not reverse the stored rebound during the probe"
    );
    assert!(
        after_y < before_y,
        "the stored upward rebound moved the actual chassis contact point farther into its surface"
    );
}

/// An oblique landing can touch one axle several ticks before the other. The
/// rebound's upward motion must come from the car's restitution, not an extra
/// coefficient that changes as those intervening contacts rotate the chassis.
/// Measure the actual rigid wheel centroid in free flight, so a stored wheel
/// velocity alone cannot satisfy this regression.
#[test]
fn staggered_landings_do_not_gain_a_tilt_dependent_rebound_bonus() {
    for hz in [20, 21, 60, 120, 240] {
        for (roll, pitch) in [(0.0, 20.0), (0.0, 45.0), (20.0, 0.0), (40.0, 20.0)] {
            for elevated in [false, true] {
                let base = contacts::definition();
                let mut initial = before_contact(&base, roll, pitch);
                let mut track = Track::default();
                if elevated {
                    track.trackers.push(Tracker {
                        x: 0,
                        y: -250,
                        z: 0,
                        radx: 10_000,
                        rady: 1_000,
                        radz: 10_000,
                        xy: 0,
                        zy: 0,
                        skid: 0,
                        damage: 1,
                        notwall: false,
                    });
                    initial.cars[0].body.y -= 500.0;
                }
                let car = CarDefinition::tornado();
                let restitution = (car.spec().bounce - 1.0).max(0.1);
                let definition = RaceDefinition::new(track, vec![car], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let dt = LEGACY_UPDATES_PER_SECOND / hz as f32;
                let mut simulation = Simulation::from_definition(&definition);
                simulation.restore(&initial);
                let mut impact_speed = 0.0_f32;
                let mut touched = [false; 4];
                let mut rebound = None;
                for _ in 0..hz {
                    let before = simulation.snapshot();
                    simulation.step([Input::NEUTRAL]);
                    let after = simulation.snapshot();
                    let physics = &after.cars[0].physics;
                    for (k, touched) in touched.iter_mut().enumerate() {
                        let incoming = before.cars[0].physics.scy[k] + 7.0 * dt;
                        if incoming > 0.0 && physics.scy[k] < 0.0 {
                            impact_speed = impact_speed.max(incoming);
                            *touched = true;
                        }
                    }
                    if touched.into_iter().all(|t| t)
                        && !physics.wtouch
                        && physics.scy.into_iter().all(|v| v < 0.0)
                    {
                        rebound = Some(after);
                        break;
                    }
                }
                let mut rebound = rebound.expect("all four wheels must complete the landing");
                // Remove further contacts without altering the outgoing motion.
                rebound.cars[0].body.y -= 10_000.0;
                simulation.restore(&rebound);
                let before = contacts::flat_ground_wheel_heights(&rebound.cars[0])
                    .into_iter()
                    .sum::<f32>()
                    / 4.0;
                simulation.step([Input::NEUTRAL]);
                let after = simulation.snapshot();
                assert!(!after.cars[0].physics.wtouch);
                let after = contacts::flat_ground_wheel_heights(&after.cars[0])
                    .into_iter()
                    .sum::<f32>()
                    / 4.0;
                let upward_speed = (before - after) / dt;
                // World-coordinate subtraction at 10,000 cm introduces small
                // binary32 error. This is a motion bound, not a Java
                // endpoint or a cross-rate angle/landing-distance target.
                assert!(
                    upward_speed <= restitution * impact_speed + 0.02,
                    "{hz} Hz {roll}/{pitch} elevated={elevated}: centroid rebounded at {upward_speed}, material permits {}",
                    restitution * impact_speed,
                );
            }
        }
    }
}

#[test]
fn correcting_a_small_overlap_does_not_absorb_an_outgoing_rebound() {
    for hz in [20, 21, 60, 120, 240] {
        let dt = LEGACY_UPDATES_PER_SECOND / hz as f32;
        for velocity in [-2.0, -6.0, -12.0] {
            let expected = velocity + 7.0 * dt;
            if expected >= 0.0 {
                continue;
            } // Gravity already ended this rebound.
            for elevated in [false, true] {
                let mut track = Track::default();
                let ground = if elevated { -250 } else { 250 };
                if elevated {
                    track.trackers.push(Tracker {
                        x: 0,
                        y: ground,
                        z: 0,
                        radx: 10000,
                        rady: 1000,
                        radz: 10000,
                        xy: 0,
                        zy: 0,
                        skid: 0,
                        damage: 1,
                        notwall: false,
                    });
                }
                let definition = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let mut simulation = Simulation::from_definition(&definition);
                let entity = simulation.entities[0];
                {
                    let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
                    body.y = ground as f32 - body.geometry.grat as f32 + 2.0;
                }
                {
                    let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
                    physics.scy = [velocity; 4];
                    physics.mtouch = true;
                    physics.wtouch = true;
                }
                simulation.step([Input::NEUTRAL]);
                let after = simulation.snapshot();
                for v in after.cars[0].physics.scy {
                    assert!(
                        (v - expected).abs() < 0.0001,
                        "{hz} Hz elevated={elevated}: rebound {v}, expected {expected}"
                    );
                }
                assert!(
                    !after.cars[0].physics.wtouch,
                    "overlap repair must not reacquire driving support"
                );
                if expected + 7.0 * dt < 0.0 {
                    simulation.step([Input::NEUTRAL]);
                    assert!(
                        simulation.snapshot().cars[0].body.y < after.cars[0].body.y,
                        "the actual car must leave the surface after repair"
                    );
                }
            }
        }
    }
}

#[test]
fn full_wheel_contact_does_not_teleport_a_lagging_visible_body_flat() {
    for hz in [60, 120, 240] {
        let definition = contacts::definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        simulation.world.get_mut::<VehicleBody>(entity).unwrap().zy = 30.0;
        {
            let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scy = [10.0; 4];
            physics.mtouch = false;
            physics.wtouch = false;
        }
        simulation.step([Input::NEUTRAL]);
        let after = simulation.snapshot();
        let car = &after.cars[0];
        assert!(car.physics.mtouch);
        assert!(car.physics.pzy.abs() < 0.001);
        assert!(
            car.body.zy > 15.0 && car.body.zy < 30.0,
            "{hz} Hz: visible pitch {} snapped to the settled chassis",
            car.body.zy
        );
    }
}

// Measure actual support clearance after impact, not a raw wheel velocity or
// visible-body lag. Use the active roof offset when the solver is capsized.
fn side_landing_clearance(roll: f32, mode: PhysicsMode, hz: u32) -> (f32, f32) {
    let base = contacts::definition();
    let initial = before_contact(&base, roll, 0.0);
    let definition = base.with_physics(mode).with_tick_hz(hz).unwrap();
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
#[ignore = "known weak side rebound: actual support never clears the five-cm contact skin"]
fn side_first_impact_rebounds_beyond_the_contact_skin() {
    let (clearance, _) = side_landing_clearance(90.0, PhysicsMode::Revised, 120);
    assert!(
        clearance > 5.0,
        "side-first rebound only cleared {clearance:.2} cm"
    );
}

#[test]
#[ignore = "side-landing gameplay observations, not cross-rate targets"]
fn report_side_landing_clearance() {
    for roll in [20.0, 45.0, 60.0, 90.0] {
        for (mode, hz) in [
            (PhysicsMode::Legacy, 21),
            (PhysicsMode::Revised, 21),
            (PhysicsMode::Revised, 120),
        ] {
            let (clearance, airborne_seconds) = side_landing_clearance(roll, mode, hz);
            println!(
                "SIDE_CLEARANCE roll={roll} mode={mode:?} hz={hz} clearance_cm={clearance:.2} airborne_seconds={airborne_seconds:.3}"
            );
        }
    }
}
