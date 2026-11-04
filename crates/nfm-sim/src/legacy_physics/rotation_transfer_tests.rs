//! Frozen post-impact channels: account for every term in rigid reconstruction.
use super::*;
use chassis::mean;
use contact_trace::{AlignmentSample, Sample};
use std::fmt::Write;

fn modes() -> [(&'static str, [f32; 4]); 5] {
    let v = [109.0, -56.595_78, -90.200_01, -90.200_01];
    let m = mean(v);
    let pitch = (v[0] + v[1] - v[2] - v[3]) / 4.0;
    let roll = (v[0] - v[1] + v[2] - v[3]) / 4.0;
    [
        ("heave", [m; 4]),
        ("pitch", [m + pitch, m + pitch, m - pitch, m - pitch]),
        ("roll", [m + roll, m - roll, m + roll, m - roll]),
        (
            "pitch-roll",
            [
                m + pitch + roll,
                m + pitch - roll,
                m - pitch + roll,
                m - pitch - roll,
            ],
        ),
        ("original", v),
    ]
}
struct Transfer {
    start: Sample,
    free: Sample,
    rebuilt: Sample,
    alignment: Vec<AlignmentSample>,
}
fn run(velocity: [f32; 4], n: u32) -> Vec<Transfer> {
    let (mut body, mut physics) = state(0, 7.0, 0.0);
    body.y = -1000.0;
    body.xy = 10.0;
    physics.pxy = 10.0;
    physics.scy = velocity;
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let step = Step {
        authored_dt: 1.0 / n as f32,
        ..Step::SOURCE
    }
    .with_experimental_scaling(true)
    .with_java_bug_fixes(true);
    (0..n)
        .map(|_| {
            let mut phases = Vec::new();
            let alignment = contact_trace::capture_alignment(|| {
                phases = contact_trace::capture(|| {
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut random,
                        &mut MotionStep::new(step, &mut integration),
                    );
                });
            });
            let phase = |name| phases.iter().find(|s| s.stage == name).unwrap().clone();
            assert!(!physics.wtouch);
            assert_eq!(phase("free").points, phase("projected").points);
            assert_eq!(phase("free").velocity, phase("reconstructed").velocity);
            Transfer {
                start: phase("probe_start"),
                free: phase("free"),
                rebuilt: phase("reconstructed"),
                alignment,
            }
        })
        .collect()
}
fn relative(points: [[f32; 4]; 3]) -> f64 {
    f64::from(points[1][0]) - points[1].into_iter().map(f64::from).sum::<f64>() / 4.0
}
// Independent scalar expression for a corner about the rotated anchor centroid.
// Use the deterministic lookup trigonometry so its interpolation error is not
// mistaken for a missing Euler-rotation contribution.
fn corner(roll: f32, pitch: f32) -> f64 {
    let g = crate::car::CarDefinition::tornado().geometry();
    let dx = f64::from(g.keyx[0]) - g.keyx.into_iter().map(f64::from).sum::<f64>() / 4.0;
    let dz = f64::from(g.keyz[0]) - g.keyz.into_iter().map(f64::from).sum::<f64>() / 4.0;
    dx * f64::from(trig::sin(roll)) * f64::from(trig::cos(pitch)) - dz * f64::from(trig::sin(pitch))
}
fn components(t: &Transfer) -> [f64; 3] {
    let [r0, p0] = t.start.pose;
    let [r1, p1] = t.rebuilt.pose;
    let base = corner(r0, p0);
    let roll = corner(r1, p0) - base;
    let pitch = corner(r0, p1) - base;
    [roll, pitch, corner(r1, p1) - base - roll - pitch]
}
fn selected(t: &Transfer, axis: usize) -> Option<&AlignmentSample> {
    t.alignment
        .iter()
        .filter(|s| s.axis == axis)
        .fold(None, |best, next| {
            if best.is_none_or(|b: &AlignmentSample| next.applied.abs() > b.applied.abs()) {
                Some(next)
            } else {
                best
            }
        })
}

#[test]
fn rigid_corner_transfer_contains_both_euler_contributions_and_their_cross_term() {
    for (_, velocity) in modes() {
        for n in [1, 6, 12, 24] {
            for t in run(velocity, n) {
                let recovered = relative(t.rebuilt.points) - relative(t.start.points);
                let expected = components(&t).into_iter().sum::<f64>();
                let roundoff = 32.0 * f64::from(f32::EPSILON) * f64::from(t.start.origin[1].abs());
                assert!((recovered - expected).abs() <= roundoff);
                assert!((mean(t.rebuilt.points[1]) - mean(t.free.points[1])).abs() < 0.001);
                assert!(
                    (relative(t.free.points)
                        - relative(t.start.points)
                        - (f64::from(t.free.velocity[0])
                            - t.free.velocity.into_iter().map(f64::from).sum::<f64>() / 4.0)
                            / f64::from(n))
                    .abs()
                        < 0.001
                );
            }
        }
    }
}

#[test]
fn single_axis_stretch_uses_the_same_weak_authored_turn_without_needing_corner_warp() {
    for (name, velocity) in modes()
        .into_iter()
        .filter(|(name, _)| *name == "pitch" || *name == "roll")
    {
        let t = run(velocity, 1).remove(0);
        let axis = usize::from(name == "roll");
        let candidate = selected(&t, axis).unwrap();
        assert!(candidate.free_shortening < 0.0);
        assert_eq!(candidate.applied, -1.0);
        let native = chassis::source_alignment(
            crate::car::CarDefinition::tornado().geometry(),
            t.free.velocity,
            t.free.points,
        );
        assert_eq!(if axis == 0 { native.0 } else { native.1 }, -1.0);
        let v = t.start.velocity;
        if name == "pitch" {
            assert_eq!([v[0], v[2]], [v[1], v[3]]);
        } else {
            assert_eq!([v[0], v[1]], [v[2], v[3]]);
        }
        let opposite = selected(&t, 1 - axis);
        assert!(
            opposite.is_none(),
            "equal channels on the other axis suppress its turn"
        );
        // This cancellation already occurs at h=1, with no collision and no
        // geometric twist. Its exact amount follows from the source response.
        let expected = components(&t).into_iter().sum::<f64>();
        assert!((relative(t.rebuilt.points) - relative(t.start.points) - expected).abs() < 0.001);
    }
}

#[test]
#[ignore = "modal free-flight transfer and minimum-turn transitions, no trajectory target"]
fn report_post_impact_modal_transfer() {
    let mut csv = String::from(
        "mode,divisions,tick,roll_before,pitch_before,roll_after,pitch_after,free_relative_cm,rigid_relative_cm,discarded_cm,roll_cm,pitch_cm,cross_cm,pitch_pair,roll_pair,pitch_shortening,roll_shortening,minimum_pitch,minimum_roll\n",
    );
    for (mode, velocity) in modes() {
        for n in [1, 6, 12, 24] {
            for (i, t) in run(velocity, n).into_iter().enumerate() {
                let free = relative(t.free.points) - relative(t.start.points);
                let rigid = relative(t.rebuilt.points) - relative(t.start.points);
                let [roll, pitch, cross] = components(&t);
                let a = selected(&t, 0);
                let b = selected(&t, 1);
                let pair = |s: Option<&AlignmentSample>| {
                    s.map_or_else(String::new, |s| format!("{}-{}", s.pair[0], s.pair[1]))
                };
                let scalar = |s: Option<&AlignmentSample>| {
                    s.map_or_else(String::new, |s| s.free_shortening.to_string())
                };
                let minimum = |s: Option<&AlignmentSample>| {
                    s.is_some_and(|s| s.applied.abs() == f64::from(1.0 / n as f32))
                };
                writeln!(csv,"{mode},{n},{},{},{},{},{},{free},{rigid},{},{roll},{pitch},{cross},{},{},{},{},{},{}",
                    i+1,t.start.pose[0],t.start.pose[1],t.rebuilt.pose[0],t.rebuilt.pose[1],free-rigid,
                    pair(a),pair(b),scalar(a),scalar(b),minimum(a),minimum(b)).unwrap();
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-post-impact-modal-transfer.csv"),
        csv,
    )
    .unwrap();
}
