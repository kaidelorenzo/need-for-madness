//! Kinematic feasibility only, not a new impulse law or runtime solver.
use super::*;
use patch::Contact;

/// Three vertical speeds determine `v_y(x,z) = a + b*x + c*z`, the three
/// normal-motion degrees of freedom of a rigid body above a horizontal plane.
/// This says nothing about which nonnegative contact impulses produce them.
struct Fit {
    origin: [f64; 2],
    speed: f64,
    gradient: [f64; 2],
}
impl Fit {
    fn at(&self, point: [f32; 3]) -> f64 {
        self.speed
            + self.gradient[0] * (f64::from(point[0]) - self.origin[0])
            + self.gradient[1] * (f64::from(point[2]) - self.origin[1])
    }
}
fn fit(contacts: &[Contact]) -> Option<Fit> {
    let [a, b, c] = contacts else { return None };
    if !contacts
        .iter()
        .all(|p| p.reflected() && p.point[1].to_bits() == a.point[1].to_bits())
        || a.wheel == b.wheel
        || a.wheel == c.wheel
        || b.wheel == c.wheel
    {
        return None;
    }
    let dx = f64::from(b.point[0]) - f64::from(a.point[0]);
    let dz = f64::from(b.point[2]) - f64::from(a.point[2]);
    let ex = f64::from(c.point[0]) - f64::from(a.point[0]);
    let ez = f64::from(c.point[2]) - f64::from(a.point[2]);
    let determinant = dx * ez - dz * ex;
    let roundoff = 8.0 * f64::EPSILON * (dx.abs() * ez.abs() + dz.abs() * ex.abs());
    if determinant.abs() <= roundoff {
        return None;
    }
    let dv = f64::from(b.outgoing) - f64::from(a.outgoing);
    let ev = f64::from(c.outgoing) - f64::from(a.outgoing);
    Some(Fit {
        origin: [f64::from(a.point[0]), f64::from(a.point[2])],
        speed: f64::from(a.outgoing),
        gradient: [
            (dv * ez - dz * ev) / determinant,
            (dx * ev - dv * ex) / determinant,
        ],
    })
}
fn contact(wheel: usize, x: f32, z: f32, outgoing: f32) -> Contact {
    Contact {
        wheel,
        tracker: Some(0),
        point: [x, -750.0, z],
        incoming: 20.0,
        outgoing,
    }
}

#[test]
fn three_contact_fit_recovers_rigid_normal_motion_without_a_fourth_collision() {
    let contacts = [
        contact(0, -1.0, -1.0, -6.0),
        contact(1, 1.0, -1.0, -4.0),
        contact(2, -1.0, 1.0, -2.0),
    ];
    let motion = fit(&contacts).unwrap();
    for p in contacts {
        assert!((motion.at(p.point) - f64::from(p.outgoing)).abs() < 1e-12);
    }
    assert!(motion.at([1.0, -750.0, 1.0]).abs() < 1e-12);
    // Translating the whole patch to another platform leaves its motion intact.
    let translated = contacts.map(|mut p| {
        p.point[0] += 1024.0;
        p.point[1] -= 1000.0;
        p.point[2] -= 512.0;
        p
    });
    assert!(
        (fit(&translated).unwrap().at([1025.0, -1750.0, -511.0]) - motion.at([1.0, -750.0, 1.0]))
            .abs()
            < 1e-12
    );
}

#[test]
fn three_upward_contacts_can_describe_a_rigid_body_with_a_downward_fourth_corner() {
    let contacts = [
        contact(0, -1.0, -1.0, -3.0),
        contact(1, 1.0, -1.0, -1.0),
        contact(2, -1.0, 1.0, -1.0),
    ];
    let motion = fit(&contacts).unwrap();
    assert!(motion.at([1.0, -750.0, 1.0]) > 0.0);
    assert!(motion.at([0.0, -750.0, 0.0]) < 0.0);
}

#[test]
fn three_contact_fit_rejects_insufficient_degenerate_or_mixed_surface_data() {
    let valid = [
        contact(0, -1.0, -1.0, -3.0),
        contact(1, 1.0, -1.0, -1.0),
        contact(2, -1.0, 1.0, -1.0),
    ];
    assert!(fit(&valid[..2]).is_none());
    let mut changed = valid;
    changed[2].wheel = 0;
    assert!(fit(&changed).is_none());
    changed = valid;
    changed[2].point = [3.0, -750.0, -1.0];
    assert!(fit(&changed).is_none());
    changed = valid;
    changed[2].point[1] = -1750.0;
    assert!(fit(&changed).is_none());
    changed = valid;
    changed[2].incoming = -1.0;
    assert!(fit(&changed).is_none());
}

fn platform_pass(
    hz: u32,
    plane: i32,
    supported: usize,
) -> (patch::Pass, Vec<contact_trace::Sample>) {
    let blank = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_wheel_rotation(WheelRotation::Compression);
    let mut start = Simulation::from_definition(&blank).snapshot();
    let car = &mut start.cars[0];
    car.body.x = 0.0;
    car.body.z = 0.0;
    car.body.xz = 45.0;
    car.body.y = (plane - car.body.geometry.grat - 8) as f32;
    car.physics.pxy = 0.0;
    car.physics.pzy = 0.0;
    car.physics.scy.fill(20.0);
    car.physics.scx.fill(0.0);
    car.physics.scz.fill(0.0);
    car.physics.speed = 0.0;
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    let mut xs = contact_trace::rigid_points(&car.physics, &car.body, car.body.geometry.grat)[0];
    xs.sort_by(f32::total_cmp);
    // Place the edge between actual projected anchors, rather than choosing a
    // car-specific corner ID or a constant intended to produce three hits.
    let edge = if supported == 4 {
        xs[3] + 100.0
    } else {
        xs[supported - 1].midpoint(xs[supported])
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "The fixture quantizes a finite between-anchor edge to the authored integer tracker extent"
    )]
    let edge = edge.floor() as i32;
    let tracker = crate::legacy_physics::Tracker {
        x: -2000,
        y: plane,
        z: 0,
        radx: 2000 + edge,
        rady: 2000,
        radz: 20000,
        xy: 0,
        zy: 0,
        skid: 0,
        damage: 0,
        notwall: false,
        source_object: None,
    };
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![tracker],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
    .with_wheel_rotation(WheelRotation::Compression);
    let mut sim = Simulation::from_definition(&definition);
    sim.restore(&start);
    for _ in 0..hz {
        let mut phases = Vec::new();
        let pass = patch::capture(|| {
            phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        });
        if pass.contacts.iter().any(|c| c.reflected()) {
            return (pass, phases);
        }
    }
    panic!("platform fixture must produce an actual arrival");
}

#[test]
fn elevated_platform_ledgers_keep_the_unsupported_corner_out_of_the_contact_patch() {
    for hz in [21, 120] {
        for plane in [-750, -1750] {
            for supported in [2, 3, 4] {
                let (pass, _) = platform_pass(hz, plane, supported);
                assert_eq!(pass.contacts.len(), supported);
                assert_eq!(pass.final_planes.iter().flatten().count(), supported);
                assert!(pass.contacts.iter().all(|c| c.tracker == Some(0)
                    && c.reflected()
                    && c.point[1].to_bits() == (plane as f32).to_bits()));
                assert_eq!(fit(&pass.contacts).is_some(), supported == 3);
            }
        }
    }
}

#[test]
#[ignore = "kinematic three-contact closure on finite raised platforms; no new forces are applied"]
fn report_three_contact_platform_fit() {
    let mut csv = String::from(
        "hz,plane,contact_count,missing_wheel,actual_missing_velocity,fitted_missing_velocity,actual_mean,fitted_mean,sum_channel_change\n",
    );
    for hz in [21, 120] {
        for plane in [-750, -1750] {
            let (pass, phases) = platform_pass(hz, plane, 3);
            let motion = fit(&pass.contacts).unwrap();
            let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
            let missing = (0..4)
                .find(|k| pass.contacts.iter().all(|c| c.wheel != *k))
                .unwrap();
            let fitted = std::array::from_fn::<_, 4, _>(|k| {
                motion.at([
                    projected.points[0][k],
                    projected.points[1][k],
                    projected.points[2][k],
                ])
            });
            let actual_mean = f64::from(mean(projected.velocity));
            let fitted_mean = fitted.into_iter().sum::<f64>() / 4.0;
            writeln!(
                csv,
                "{hz},{plane},3,{missing},{},{},{actual_mean},{fitted_mean},{}",
                projected.velocity[missing],
                fitted[missing],
                4.0 * (fitted_mean - actual_mean)
            )
            .unwrap();
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-three-contact-platform-fit.csv"),
        csv,
    )
    .unwrap();
}
