//! Native Java evidence for proposed repairs, including negative findings.
//! Source characterization is distinct from proving a replacement necessary.
#![allow(
    clippy::float_cmp,
    reason = "Exact integral source outcomes and unchanged channels are fixture contracts"
)]
use super::{contact_trace, *};
use crate::input::Input;

const CASES: [(&str, &str); 11] = [
    (
        "skin",
        include_str!("../../tests/fixtures/candidate_skin.csv"),
    ),
    (
        "departure",
        include_str!("../../tests/fixtures/candidate_departure.csv"),
    ),
    (
        "support",
        include_str!("../../tests/fixtures/candidate_support.csv"),
    ),
    (
        "stale",
        include_str!("../../tests/fixtures/candidate_stale.csv"),
    ),
    (
        "weak_zero",
        include_str!("../../tests/fixtures/candidate_weak_zero.csv"),
    ),
    (
        "weak_small",
        include_str!("../../tests/fixtures/candidate_weak_small.csv"),
    ),
    (
        "weak_medium",
        include_str!("../../tests/fixtures/candidate_weak_medium.csv"),
    ),
    (
        "handoff",
        include_str!("../../tests/fixtures/candidate_handoff.csv"),
    ),
    (
        "rest_follow",
        include_str!("../../tests/fixtures/candidate_rest_follow.csv"),
    ),
    (
        "wrap_follow",
        include_str!("../../tests/fixtures/candidate_wrap_follow.csv"),
    ),
    (
        "snap_follow",
        include_str!("../../tests/fixtures/candidate_snap_follow.csv"),
    ),
];

fn seed(name: &str) -> (Body, VehicleDynamics, Vec<Tracker>, Input) {
    let mut body = Body {
        x: 0.0,
        y: 206.0,
        z: 0.0,
        xz: 0.0,
        xy: 0.0,
        zy: 0.0,
        wxz: 0.0,
        geometry: crate::car::CarDefinition::tornado().geometry(),
        polygons: Vec::new().into(),
        max_radius: 220,
    };
    let mut physics = VehicleDynamics::for_geometry(body.geometry, TORNADO);
    match name {
        "skin" => physics.scy.fill(-11.0),
        "departure" => {
            physics.scy.fill(-40.0);
            physics.mtouch = true;
            physics.wtouch = true;
            physics.gtouch = true;
        }
        "support" => {
            body.y = 300.0;
            body.xy = 20.0;
            physics.pxy = 20.0;
            physics.mtouch = true;
            physics.wtouch = true;
        }
        "stale" => {
            body.y = 300.0;
            physics.scy.fill(20.0);
        }
        "weak_zero" | "weak_small" | "weak_medium" => {
            body.y = -10_000.0;
            let difference = match name {
                "weak_small" => 0.001,
                "weak_medium" => 0.1,
                _ => 0.0,
            };
            physics.scy[1] = difference;
            physics.scy[3] = difference;
        }
        "handoff" => {
            physics.mtouch = true;
            physics.wtouch = true;
            physics.gtouch = true;
            physics.speed = 230.0;
            physics.skid = 2;
            physics.scz.fill(200.0);
        }
        "rest_follow" => {
            body.y = -1051.0;
            physics.pzy = 30.0;
            body.zy = 20.0;
            physics.mtouch = true;
            physics.wtouch = true;
        }
        "wrap_follow" => {
            body.y = -10_000.0;
            body.zy = 360.0;
        }
        "snap_follow" => {
            body.y = 300.0;
            physics.pxy = 5.0;
            body.xy = 89.0;
            physics.scy.fill(20.0);
        }
        _ => panic!("unknown candidate {name}"),
    }
    let trackers = if name == "stale" || name == "rest_follow" {
        vec![Tracker {
            source_object: None,
            x: 0,
            y: if name == "stale" { 240 } else { -1000 },
            z: 0,
            radx: 2000,
            rady: 1000,
            radz: 2000,
            xy: if name == "stale" { 10 } else { 0 },
            zy: if name == "rest_follow" { -30 } else { 0 },
            skid: 0,
            damage: 1,
            notwall: false,
        }]
    } else {
        vec![]
    };
    let control = if name == "handoff" {
        Input::from_bits(Input::UP).unwrap()
    } else {
        Input::NEUTRAL
    };
    (body, physics, trackers, control)
}

struct Frame {
    body: Body,
    physics: VehicleDynamics,
    phases: Vec<contact_trace::Sample>,
}
impl Frame {
    fn phase(&self, stage: &str) -> &contact_trace::Sample {
        self.phases.iter().find(|p| p.stage == stage).unwrap()
    }
}

fn observe(name: &str, timing: Step) -> Vec<Frame> {
    let (mut body, mut physics, trackers, input) = seed(name);
    let mut random = PhysicsRandom::default();
    let mut integration = Integration::default();
    (0..8)
        .map(|_| {
            physics.power = 98.0;
            let phases = contact_trace::capture(|| {
                advance_motion(
                    &mut physics,
                    &mut body,
                    input,
                    TORNADO,
                    &trackers,
                    &mut random,
                    &mut MotionStep::new(timing, &mut integration),
                );
                contact_trace::record("final", &physics, &body, body.geometry.grat, None);
            });
            Frame {
                body: body.clone(),
                physics: physics.clone(),
                phases,
            }
        })
        .collect()
}

#[test]
fn all_candidate_native_phases_match_independently_executed_java() {
    for (name, java) in CASES {
        let phases = observe(name, Step::SOURCE)
            .into_iter()
            .flat_map(|f| f.phases)
            .collect::<Vec<_>>();
        contact_trace::assert_java_phases(java, &phases);
    }
}

#[test]
fn candidate_native_final_state_including_visuals_and_drivetrain_matches_java() {
    let source = include_str!("../../tests/fixtures/candidate_states.csv");
    for (name, _) in CASES {
        let frames = observe(name, Step::SOURCE);
        let rows: Vec<_> = source
            .lines()
            .skip(1)
            .filter(|r| r.starts_with(&format!("{name},")))
            .collect();
        assert_eq!(rows.len(), frames.len());
        for (frame, row) in frames.iter().zip(rows) {
            let b = &frame.body;
            let p = &frame.physics;
            #[expect(
                clippy::cast_precision_loss,
                reason = "Small source counters in an eight-update fixture"
            )]
            let actual = [
                b.x,
                b.y,
                b.z,
                b.xz,
                b.xy,
                b.zy,
                b.wxz,
                p.pxy,
                p.pzy,
                p.speed,
                f32::from(p.mtouch),
                f32::from(p.wtouch),
                p.skid as f32,
                p.cntouch as f32,
            ]
            .into_iter()
            .chain(p.scx)
            .chain(p.scy)
            .chain(p.scz);
            assert_eq!(row.split(',').count(), 28);
            for (actual, expected) in actual.zip(row.split(',').skip(2)) {
                let java: f32 = expected.parse().unwrap();
                assert!(
                    (actual - java).abs() < 0.002,
                    "{row}: Rust={actual}, Java={java}"
                );
            }
        }
    }
}

#[test]
fn source_skin_recaptures_an_already_departing_probe_without_an_impulse() {
    let source = observe("skin", Step::SOURCE);
    let first = &source[0];
    assert!(first.phase("free").points[1].into_iter().all(|y| y < 250.0));
    assert!(first.physics.scy.into_iter().all(|v| v < 0.0));
    assert_eq!(
        first.phase("projected").velocity,
        first.phase("collision").velocity
    );
    assert_eq!(first.body.y, 206.0);
    let fixed = observe("skin", Step::SOURCE.with_java_bug_fixes(true));
    assert_eq!(fixed[0].body.y, first.body.y);
    assert_eq!(fixed[0].physics.scy, first.physics.scy);
}

#[test]
fn native_complete_departure_still_receives_the_previous_contact_grip() {
    let source = observe("departure", Step::SOURCE);
    let first = &source[0];
    assert!(first.phase("free").points[1].into_iter().all(|y| y < 245.0));
    for (free, gripped) in first
        .phase("free")
        .velocity
        .into_iter()
        .zip(first.physics.scy)
    {
        assert!((gripped - free - TORNADO.grip * 0.75).abs() < 0.001);
    }
    let fixed = observe("departure", Step::SOURCE.with_java_bug_fixes(true));
    assert_eq!(fixed[0].physics.scy, first.phase("free").velocity);
}

#[test]
fn native_flat_contact_count_can_erase_a_later_ramp_turn() {
    let source = observe("stale", Step::SOURCE);
    let first = &source[0];
    let projected = first.phase("projected");
    assert!(projected.points[1].into_iter().any(|y| y < 245.0));
    assert_eq!(first.phase("aligned").pose[0], 9.0);
    assert_eq!(
        first.physics.pxy, 0.0,
        "source flat snap cancels the ramp's turn"
    );
    let fixed = observe("stale", Step::SOURCE.with_java_bug_fixes(true));
    assert!(fixed[0].physics.pxy.abs() > 0.0);
    assert_eq!(fixed[0].phase("projected").points, projected.points);
    assert_eq!(fixed[0].phase("projected").velocity, projected.velocity);
    assert_eq!(fixed[0].phase("aligned").pose[0], fixed[0].physics.pxy);
}

#[test]
fn full_patch_case_reproduces_floor_rebuild_overlap_but_does_not_require_a_plane_fit() {
    let source = observe("support", Step::SOURCE);
    let first = &source[0];
    assert_eq!(first.phase("projected").points[1], [250.0; 4]);
    assert!(
        first.phase("reconstructed").points[1]
            .into_iter()
            .any(|y| y > 270.0)
    );
    assert_eq!(first.physics.pxy, 20.0);
    assert_eq!(
        source[7].physics.pxy, 0.0,
        "Java already recovers its orientation"
    );
    // The already-qualified floor repair suffices to remove the overlap while
    // preserving the source angle. This evidence does not justify a full fit.
    let mut body = first.body.clone();
    let orientation = chassis::Orientation {
        heading: body.xz,
        roll: first.physics.pxy,
        pitch: first.physics.pzy,
    };
    chassis::constrain_floor(&mut body, 44, orientation);
    let points = chassis::wheel_points(body.geometry, 44, orientation, [body.x, body.y, body.z]);
    assert!(points[1].into_iter().all(|y| y <= 250.001));
    assert_eq!(body.xy, first.body.xy);
}

#[test]
fn native_weak_turn_is_an_explicit_discontinuous_minimum_not_a_missing_clock() {
    assert_eq!(observe("weak_zero", Step::SOURCE)[0].physics.pxy, 0.0);
    for name in ["weak_small", "weak_medium"] {
        let source = observe(name, Step::SOURCE);
        assert_eq!(source[0].physics.pxy, 1.0);
        assert_eq!(source[7].physics.pxy, 8.0);
    }
}

#[test]
fn native_speed_handoff_already_consumes_one_full_grip_update() {
    let source = observe("handoff", Step::SOURCE);
    let first = &source[0];
    // Without a tracker override, Java uses surface class 1 and 75% grip.
    assert_eq!(first.physics.speed, 200.0 + TORNADO.grip * 0.75);
    assert_eq!(first.physics.scz, [first.physics.speed; 4]);
    assert_eq!(first.physics.skid, 0);
    let fixed = observe("handoff", Step::SOURCE.with_java_bug_fixes(true));
    assert_eq!(fixed[0].physics.speed, first.physics.speed);
    assert_eq!(fixed[0].physics.scz, first.physics.scz);
}

#[test]
fn native_rest_guard_can_leave_visual_orientation_behind_its_physical_target() {
    let source = observe("rest_follow", Step::SOURCE);
    assert_eq!(source[0].physics.pzy, 30.0);
    assert_eq!(source[0].body.zy, 20.0);
    assert!(
        source
            .iter()
            .all(|f| f.physics.speed == 0.0 && f.physics.mtouch && f.body.zy == 20.0)
    );
}

#[test]
fn native_full_turn_alias_and_ground_snap_have_distinct_following_behaviors() {
    let wrap = observe("wrap_follow", Step::SOURCE);
    // The initial visual 360 and physical 0 represent the same orientation;
    // Java's follower nevertheless takes the long path through 178 degrees.
    assert_eq!(wrap[0].physics.pzy, 0.0);
    assert_eq!(wrap[0].body.zy, 178.0);
    let snap = observe("snap_follow", Step::SOURCE);
    assert_eq!(snap[0].physics.pxy, 0.0);
    assert_eq!(
        snap[0].body.xy, 0.0,
        "Java explicitly bypasses the visual follower"
    );
}
