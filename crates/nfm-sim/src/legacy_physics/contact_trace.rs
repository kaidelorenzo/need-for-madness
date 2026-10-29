//! Test-only solver phase observations. The simulation schedule is single-threaded.
use super::{
    Body, VehicleDynamics,
    chassis::{self, Orientation},
};
use std::{cell::RefCell, fmt::Write};
pub(crate) const HEADER: &str =
    "tick,stage,roll,pitch,x,y,z,vy0,vy1,vy2,vy3,x0,x1,x2,x3,y0,y1,y2,y3,z0,z1,z2,z3,full,contact";
#[derive(Clone, Debug)]
pub(crate) struct Sample {
    pub stage: &'static str,
    pub pose: [f32; 2],
    pub origin: [f32; 3],
    pub velocity: [f32; 4],
    pub forward_velocity: [f32; 4],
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
    static TRACE: RefCell<Option<Vec<Sample>>> = const {RefCell::new(None)};
    static DRIVE: RefCell<Option<Vec<DriveEvent>>> = const {RefCell::new(None)};
    static ALIGNMENT: RefCell<Option<Vec<AlignmentSample>>> = const {RefCell::new(None)};
}

/// Decisions which cannot be inferred from the preceding contact latch alone.
#[derive(Clone, Copy, Debug)]
pub(crate) enum DriveEvent {
    Grip {
        enabled: bool,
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

/// One nonzero wheel-pair candidate, expressed in physical axis directions.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AlignmentSample {
    pub axis: usize,
    pub pair: [usize; 2],
    pub free: f64,
    pub contact: f64,
    pub applied: f64,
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
                origin: [body.x, body.y, body.z],
                velocity: mad.scy,
                forward_velocity: mad.scz,
                speed: mad.speed,
                points: points.unwrap_or_else(|| {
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
                }),
                support: [mad.mtouch, mad.wtouch],
            });
        }
    });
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
        .filter(|supported| *supported)
        .count()
}
