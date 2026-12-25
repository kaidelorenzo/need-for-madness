//! Test-only solver phase observations. The simulation schedule is single-threaded.
use super::{
    Body, VehicleDynamics,
    chassis::{self, Orientation},
};
use std::{cell::RefCell, fmt::Write};
pub(crate) mod patch;
pub(crate) mod probe_history;

pub(crate) mod translation_gate;
pub(crate) const HEADER: &str =
    "tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact";
#[derive(Clone, Debug)]
pub(crate) struct Sample {
    pub stage: &'static str,
    pub pose: [f32; 2],
    /// Followed-body angles; the Java phase CSV records physical geometry.
    pub visual: [f32; 2],
    pub origin: [f32; 3],
    pub velocity: [f32; 4],
    pub forward_velocity: [f32; 4],
    pub lateral_velocity: [f32; 4],
    pub speed: f32,
    pub points: [[f32; 4]; 3],
    pub support: [bool; 2],
}
impl Sample {
    pub fn row(&self, tick: usize) -> String {
        let mut row = format!("{tick},{}", self.stage);
        for value in self
            .pose
            .into_iter()
            .chain(self.origin)
            .chain(self.velocity)
            .chain(self.points.into_iter().flatten())
        {
            write!(row, ",{value:.9}").unwrap();
        }
        for value in self.support {
            write!(row, ",{}", u8::from(value)).unwrap();
        }
        row
    }
}
thread_local! {
    static PROBE_OFFSET: RefCell<Option<[[f32; 4]; 3]>> = const {RefCell::new(None)};
    static TRACE: RefCell<Option<Vec<Sample>>> = const {RefCell::new(None)};
    static DRIVE: RefCell<Option<Vec<DriveEvent>>> = const {RefCell::new(None)};
    static ALIGNMENT: RefCell<Option<Vec<AlignmentSample>>> = const {RefCell::new(None)};
    static SLOPES: RefCell<Option<Vec<SlopeSample>>> = const {RefCell::new(None)};
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SlopeSample {
    pub tracker: usize,
    pub wheel: usize,
    pub axis: usize,
    pub slope: i32,
    pub depth: f32,
    pub start_depth: f32,
    pub divisor: f32,
    pub incoming: f32,
    pub outgoing: f32,
}
pub(crate) fn record_slope(sample: SlopeSample) {
    SLOPES.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(sample);
        }
    });
}
pub(crate) fn capture_slopes(run: impl FnOnce()) -> Vec<SlopeSample> {
    SLOPES.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Vec::new());
    });
    run();
    SLOPES.with_borrow_mut(Option::take).unwrap()
}

/// Decisions which cannot be inferred from the preceding contact latch alone.
#[derive(Clone, Copy, Debug)]
pub(crate) enum DriveEvent {
    Grip {
        enabled: bool,
        heading_change: f32,
    },
    Reconciliation {
        before: f32,
        after: f32,
        complete: bool,
    },
}
pub(crate) fn record_drive(event: DriveEvent) {
    DRIVE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(event);
        }
    });
}
pub(crate) fn capture_drive(run: impl FnOnce()) -> Vec<DriveEvent> {
    DRIVE.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Vec::new());
    });
    run();
    DRIVE.with_borrow_mut(Option::take).unwrap()
}

/// A wheel-pair or full-patch orientation observation in physical axis directions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AlignmentSample {
    pub axis: usize,
    pub pair: [usize; 2],
    pub free: f64,
    pub contact: f64,
    /// Overlap/motion parts of `contact`, in degrees. Their scaling follows
    /// the clock under investigation; full-patch fitting is tagged separately.
    pub geometric: f64,
    pub motion: f64,
    pub applied: f64,
    /// Scalars passed to the experimental compression curve, before domain clamping.
    pub free_shortening: f64,
    pub combined_shortening: f64,
}

pub(crate) fn record_alignment(sample: AlignmentSample) {
    ALIGNMENT.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(sample);
        }
    });
}

pub(crate) fn capture_alignment(run: impl FnOnce()) -> Vec<AlignmentSample> {
    ALIGNMENT.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Vec::new());
    });
    run();
    ALIGNMENT.with_borrow_mut(Option::take).unwrap()
}
pub(crate) fn record(
    stage: &'static str,
    mad: &VehicleDynamics,
    body: &Body,
    grat: i32,
    points: Option<[[f32; 4]; 3]>,
) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(Sample {
                stage,
                pose: [mad.pxy, mad.pzy],
                visual: [body.xy, body.zy],
                origin: [body.x, body.y, body.z],
                velocity: mad.scy,
                forward_velocity: mad.scz,
                lateral_velocity: mad.scx,
                speed: mad.speed,
                points: points.unwrap_or_else(|| rigid_points(mad, body, grat)),
                support: [mad.mtouch, mad.wtouch],
            });
        }
    });
}
pub(crate) fn rigid_points(mad: &VehicleDynamics, body: &Body, grat: i32) -> [[f32; 4]; 3] {
    chassis::wheel_points(
        body.geometry,
        grat,
        Orientation {
            heading: body.xz,
            roll: mad.pxy,
            pitch: mad.pzy,
        },
        [body.x, body.y, body.z],
    )
}

pub(crate) fn capture(run: impl FnOnce()) -> Vec<Sample> {
    TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Vec::new());
    });
    run();
    TRACE.with_borrow_mut(Option::take).unwrap()
}

/// Observe per-wheel geometric eligibility without changing solver decisions.
pub(crate) fn supported_wheel_count(
    points: [[f32; 4]; 3],
    previous: [[f32; 4]; 3],
    trackers: &[super::Tracker],
) -> usize {
    chassis::supporting_wheels(points, Some(previous), trackers)
        .into_iter()
        .filter(|supported| *supported)
        .count()
}

/// Compare an ordinary source-path trace with the frozen seven-phase Java fixture.
pub(crate) fn assert_java_phases(source: &str, actual: &[Sample]) {
    assert_eq!(source.lines().next().unwrap(), HEADER);
    let expected: Vec<_> = source.lines().skip(1).collect();
    assert_eq!(actual.len(), expected.len());
    // The pinned Java fixture has seven stages per tick. Live experimental
    // reports instead group completed ticks by their final-state marker.
    for (index, (sample, line)) in actual.iter().zip(expected).enumerate() {
        let tick = index / 7 + 1;
        let row = sample.row(tick);
        let observed: Vec<_> = row.split(',').collect();
        let reference: Vec<_> = line.split(',').collect();
        assert_eq!(observed.len(), reference.len());
        assert_eq!(&observed[..2], &reference[..2]);
        for (column, (a, b)) in observed[2..].iter().zip(&reference[2..]).enumerate() {
            let difference = (a.parse::<f64>().unwrap() - b.parse::<f64>().unwrap()).abs();
            assert!(
                difference < 0.002,
                "tick={tick} stage={} column={} expected={b} observed={a}",
                sample.stage,
                column + 2
            );
        }
    }
}

/// Diagnostic intervention, not saved simulation state. Restricted to a single
/// movement pass; RAII clears the override even if the reproduction panics.
pub(crate) fn with_probe_offset(offset: [[f32; 4]; 3], run: impl FnOnce()) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            PROBE_OFFSET.with_borrow_mut(|slot| *slot = None);
        }
    }
    PROBE_OFFSET.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        *slot = Some(offset);
    });
    let _reset = Reset;
    run();
}

pub(crate) fn apply_probe_offset(points: &mut [[f32; 4]; 3]) {
    PROBE_OFFSET.with_borrow_mut(|slot| {
        if let Some(offset) = slot.take() {
            for (axis, delta) in points.iter_mut().zip(offset) {
                for (point, delta) in axis.iter_mut().zip(delta) {
                    *point += delta;
                }
            }
        }
    });
}

/// The coordinate inverse and subsequent unilateral floor repair have distinct
/// contracts. Return the former while verifying the exact minimum translation
/// used by the latter, without relaxing impulse/centroid checks on the inverse.
pub(crate) fn assert_floor_repair(samples: &[Sample]) -> &Sample {
    let after = samples.iter().find(|p| p.stage == "reconstructed").unwrap();
    let Some(before) = samples.iter().find(|p| p.stage == "before_floor_repair") else {
        return after;
    };
    let overlap = before.points[1].into_iter().fold(250.0_f32, f32::max) - 250.0;
    let roundoff = 16.0 * f32::EPSILON * (before.origin[1].abs() + overlap + 500.0);
    assert!((before.origin[1] - overlap - after.origin[1]).abs() <= roundoff);
    assert_eq!(before.origin[0], after.origin[0]);
    assert_eq!(before.origin[2], after.origin[2]);
    assert_eq!(before.velocity, after.velocity);
    assert_eq!(before.pose, after.pose);
    assert_eq!(before.visual, after.visual);
    for k in 0..4 {
        assert!((before.points[1][k] - overlap - after.points[1][k]).abs() <= roundoff);
    }
    before
}

/// Counterfactual drive passes for paired post-impact replays only.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub(crate) enum Horizontal {
    #[default]
    Original,
    NoClamp,
    Project,
    Settle,
    KeepFirst,
    Rescale,
    NoGrip,
}
thread_local! {
    static HORIZONTAL: std::cell::Cell<Horizontal> = const { std::cell::Cell::new(Horizontal::Original) };
}
impl Horizontal {
    pub(crate) fn active(self) -> bool {
        HORIZONTAL.get() == self
    }
    pub(crate) fn during<R>(self, run: impl FnOnce() -> R) -> R {
        struct Reset(Horizontal);
        impl Drop for Reset {
            fn drop(&mut self) {
                HORIZONTAL.set(self.0);
            }
        }
        let _reset = Reset(HORIZONTAL.replace(self));
        run()
    }

    pub(super) fn override_clamp(x: &mut [f32; 4], z: &mut [f32; 4], centers: [i32; 2]) -> bool {
        let mode = HORIZONTAL.get();
        match mode {
            Self::Original | Self::NoGrip => false,
            Self::NoClamp => true,
            Self::KeepFirst => {
                for axis in [x, z] {
                    let center = super::chassis::mean(*axis).trunc();
                    *axis = axis.map(|v| v.clamp(center - 200., center + 200.));
                    Self::Project.limit(axis, f64::from(super::chassis::mean(*axis).trunc()));
                }
                true
            }
            Self::Settle => {
                for axis in [x, z] {
                    loop {
                        let center = super::chassis::mean(*axis).trunc();
                        let next = axis.map(|v| v.clamp(center - 200., center + 200.));
                        if axis.map(f32::to_bits) == next.map(f32::to_bits) {
                            break;
                        }
                        *axis = next;
                    }
                }
                true
            }
            Self::Project | Self::Rescale => {
                for (axis, center) in [x, z].into_iter().zip(centers) {
                    mode.limit(axis, f64::from(center));
                }
                true
            }
        }
    }

    // Use the same truncated center as Java, preserving the incoming sum.
    #[allow(clippy::cast_possible_truncation)]
    fn limit(self, axis: &mut [f32; 4], center: f64) {
        let (lo, hi) = (center - 200., center + 200.);
        let values = axis.map(f64::from);
        if values.iter().all(|v| (lo..=hi).contains(v)) {
            return;
        }
        let total = values.iter().sum::<f64>();
        if self == Self::Rescale {
            let mean = total / 4.;
            let mut scale = 1.0_f64;
            for v in values {
                if v > hi {
                    scale = scale.min((hi - mean) / (v - mean));
                }
                if v < lo {
                    scale = scale.min((lo - mean) / (v - mean));
                }
            }
            *axis = values.map(|v| (mean + (v - mean) * scale) as f32);
            return;
        }
        // Least squared change: add a common offset before clipping. The
        // clipped sum increases monotonically with the offset.
        let mut left = lo - values.into_iter().fold(f64::NEG_INFINITY, f64::max);
        let mut right = hi - values.into_iter().fold(f64::INFINITY, f64::min);
        for _ in 0..48 {
            let offset = left.midpoint(right);
            let sum = values
                .iter()
                .map(|v| (v + offset).clamp(lo, hi))
                .sum::<f64>();
            if sum < total {
                left = offset;
            } else {
                right = offset;
            }
        }
        *axis = values.map(|v| (v + right).clamp(lo, hi) as f32);
    }
}

#[test]
fn experimental_wheel_limits_preserve_the_sum_and_java_bounds() {
    for mode in [Horizontal::Rescale, Horizontal::Project] {
        for initial in [
            [-117., -117., -109.41, 733.21],
            [-317., -141., 159., 159.],
            [-119., -119., -719., 39.],
            [400., -400., 400., -400.],
            [13.5, 14., 15., 16.],
        ] {
            for sign in [-1.0_f32, 1.] {
                let mut axis = initial.map(|v| v * sign);
                let sum = axis.iter().sum::<f32>();
                let center = f64::from((sum / 4.).trunc());
                mode.limit(&mut axis, center);
                assert!(axis.iter().all(|v| (f64::from(*v) - center).abs() <= 200.));
                assert!((axis.iter().sum::<f32>() - sum).abs() < 0.001);
                let once = axis;
                mode.limit(&mut axis, center);
                assert_eq!(axis.map(f32::to_bits), once.map(f32::to_bits));
            }
        }
    }
}
