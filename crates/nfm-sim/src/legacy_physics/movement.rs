//! Legacy physics boundary. Keep Java arithmetic order and integer truncation here.
//! Source mapping and fidelity boundaries are documented in docs/physics.md.
//!
//! Pinned Java reference:
//! - [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L255).
// Casts, booleans, indexed loops, and branch order deliberately mirror the Java engine.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::float_cmp,
    clippy::many_single_char_names,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::if_not_else,
    clippy::struct_excessive_bools,
    clippy::too_many_arguments,
    clippy::needless_range_loop
)]

use super::adaptation::MotionStep;
use super::chassis::{self, Orientation, mean, rot};
use super::random::PhysicsRandom;
use super::trig::{cos, sin};
use crate::input::Input;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarSpec {
    pub swits: [i32; 3],
    pub acelf: [f32; 3],
    pub handb: i32,
    pub airs: f32,
    pub airc: i32,
    pub turn: i32,
    /// Base per-axis wheel-velocity correction per authored update, toward
    /// the speed/heading/pitch target. Also damps vertical disturbances while
    /// the previous contact pass grants driving support; not a friction ratio.
    pub grip: f32,
    /// Mad.drive's slot-8 grip floor, made explicit handling data rather than
    /// coupling the solver to a roster/model index. Other cars use 1.0.
    pub minimum_grip: f32,
    pub bounce: f32,
    pub flipy: i32,
    pub powerloss: i32,
    pub dammult: f32,
    pub clrad: i32,
    pub msquash: i32,
    pub maxmag: i32,
    pub moment: f32,
    pub comprad: f32,
    pub push: i32,
    pub revpush: i32,
    pub lift: i32,
    pub revlift: i32,
}

/// CarDefine.java, car 0: 2000tornados. These are frame-based values, not SI units.
pub const TORNADO: CarSpec = crate::car_stats::BUILTIN_SPECS[0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub keyx: [i32; 4],
    pub keyz: [i32; 4],
    pub grat: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Body {
    /// Continuous legacy-space chassis pose. Authored geometry remains integral.
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub xz: f32,
    pub xy: f32,
    pub zy: f32,
    pub wxz: f32,
    pub geometry: Geometry,
    pub polygons: std::sync::Arc<[crate::model::Polygon]>,
    pub max_radius: i32,
}

/// Java's per-face impact accumulation and the phase last applied to its color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FaceWear {
    pub accumulated: i32,
    pub displayed: i32,
}

/// The state is deliberately not split into a replacement rigid-body model.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mad {
    pub speed: f32,
    pub power: f32,
    pub scx: [f32; 4],
    pub scy: [f32; 4],
    pub scz: [f32; 4],
    pub pxy: f32,
    pub pzy: f32,
    /// Full-support latch from the previous contact pass, also granted after
    /// sustained partial contact. Enables vertical settling and rough bursts;
    /// Java also requires it for horizontal traction. Configured horizontal
    /// traction can use `wtouch` without changing this latch.
    pub mtouch: bool,
    /// Any wheel support acquired by the previous contact pass. Cleared before
    /// detecting this update's contacts; separate from driving eligibility.
    pub wtouch: bool,
    pub gtouch: bool,
    pub capsized: bool,
    pub cntouch: i32,
    pub fxz: f32,
    /// Heading remembered by the last grip update; unsupported ticks retain it.
    pub txz: f32,
    pub mxz: f32,
    pub cxz: f32,
    pub skid: i32,
    pub dcnt: i32,
    /// Monotonic record of the source `xtGraphics.skid` call site.  Audio is
    /// presentation-only, but it must observe the same random wheel-slip
    /// pulse rather than infer sounds from a persistent physics counter.
    pub skid_events: u32,
    /// Source regy upright tire-impact cue; independent of body deformation.
    pub tire_impact_events: u32,
    /// The source `n22` surface class for the most recent skid event.
    pub skid_surface: u8,
    pub pushed: bool,
    pub loop_state: i32,
    pub ucomp: f32,
    pub dcomp: f32,
    pub lcomp: f32,
    pub rcomp: f32,
    pub pl: bool,
    pub pr: bool,
    pub pu: bool,
    pub pd: bool,
    pub tilt: f32,
    pub travxy: f32,
    pub travzy: f32,
    pub travxz: f32,
    pub lxz: f32,
    pub trcnt: i32,
    pub capcnt: i32,
    pub rtab: bool,
    pub ftab: bool,
    pub btab: bool,
    pub xtpower: i32,
    pub srfcnt: i32,
    pub surfer: bool,
    pub hitmag: i32,
    /// Per-polygon paint history; independent of the deformed vertex positions.
    pub face_wear: std::sync::Arc<Vec<FaceWear>>,
    pub squash: i32,
    pub nbsq: i32,
    pub dest: bool,
    pub cntdest: i32,
    pub forca: f32,
    pub pmlt: i32,
    pub nmlt: i32,
    pub dominate: Vec<bool>,
    pub caught: Vec<bool>,
}

impl Default for Mad {
    fn default() -> Self {
        Self {
            speed: 0.0,
            power: 98.0,
            scx: [0.0; 4],
            scy: [0.0; 4],
            scz: [0.0; 4],
            pxy: 0.0,
            pzy: 0.0,
            mtouch: false,
            wtouch: false,
            gtouch: false,
            capsized: false,
            cntouch: 0,
            fxz: 0.0,
            txz: 0.0,
            mxz: 0.0,
            cxz: 0.0,
            skid: 0,
            dcnt: 0,
            skid_events: 0,
            tire_impact_events: 0,
            skid_surface: 0,
            pushed: false,
            loop_state: 0,
            ucomp: 0.0,
            dcomp: 0.0,
            lcomp: 0.0,
            rcomp: 0.0,
            pl: false,
            pr: false,
            pu: false,
            pd: false,
            tilt: 0.0,
            travxy: 0.0,
            travzy: 0.0,
            travxz: 0.0,
            lxz: 0.0,
            trcnt: 0,
            capcnt: 0,
            rtab: false,
            ftab: false,
            btab: false,
            xtpower: 0,
            srfcnt: 0,
            surfer: false,
            hitmag: 0,
            face_wear: std::sync::Arc::default(),
            squash: 0,
            nbsq: 0,
            dest: false,
            cntdest: 0,
            forca: 0.0,
            pmlt: 1,
            nmlt: 1,
            dominate: vec![false; 2],
            caught: vec![false; 2],
        }
    }
}

/// A tracker is the original axis-aligned collision volume plus its surface angles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tracker {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub radx: i32,
    pub rady: i32,
    pub radz: i32,
    pub xy: i32,
    pub zy: i32,
    pub skid: u8,
    pub damage: i32,
    pub notwall: bool,
    /// Stable placed-model identity; absent for standalone tracker fixtures and
    /// global stage boundaries. This is load-time metadata, not mutable contact state.
    pub source_object: Option<usize>,
}

/// Mad.drive's ordered material lookup. Height is deliberately absent: a
/// containing nonvertical tracker overrides the default soil class even when
/// it is not the supporting plane. Shared with read-only AI observations.
/// [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L690).
pub(crate) fn surface_skid(trackers: &[Tracker], position: [f32; 2]) -> u8 {
    // Java overwrites the class on each match. Reverse search returns the
    // same last authored match without visiting the earlier trackers.
    trackers
        .iter()
        .rfind(|t| material_covers(t, position))
        .map_or(1, |t| t.skid)
}

pub(crate) fn material_covers(t: &Tracker, position: [f32; 2]) -> bool {
    t.zy.abs() != 90
        && t.xy.abs() != 90
        && (position[0] - t.x as f32).abs() < t.radx as f32
        && (position[1] - t.z as f32).abs() < t.radz as f32
}

impl Mad {
    #[must_use]
    pub fn for_geometry(geometry: Geometry, cd: CarSpec) -> Self {
        let d = std::array::from_fn::<_, 4, _>(|k| {
            libm::sqrt(f64::from(
                geometry.keyz[k] * geometry.keyz[k] + geometry.keyx[k] * geometry.keyx[k],
            )) as f32
        });
        Self {
            forca: (d[0] + d[1] + d[2] + d[3]) / 10000.0 * ((f64::from(cd.bounce) - 0.3) as f32),
            ..Self::default()
        }
    }

    /// Mad.drive, longitudinal branch (Java lines 440–492). Integer division is intentional.
    pub fn accelerate(&mut self, input: Input, cd: CarSpec) {
        self.accelerate_scaled(input, cd, 1.0);
    }

    fn accelerate_scaled(&mut self, input: Input, cd: CarSpec, dt: f32) {
        if self.dest {
            return;
        }
        let power = self.power.max(40.0);
        if input.pressed(Input::DOWN) {
            if self.speed > 0.0 {
                self.speed -= (cd.handb / 2) as f32 * dt;
            } else {
                let mut n8 = 0;
                for l in 0..2 {
                    if self.speed
                        <= -((cd.swits[l] / 2) as f32 + power * cd.swits[l] as f32 / 196.0)
                    {
                        n8 += 1;
                    }
                }
                if n8 != 2 {
                    self.speed -= (cd.acelf[n8] / 2.0 + power * cd.acelf[n8] / 196.0) * dt;
                } else {
                    self.speed = -((cd.swits[1] / 2) as f32 + power * cd.swits[1] as f32 / 196.0);
                }
            }
        }
        if input.pressed(Input::UP) {
            if self.speed < 0.0 {
                self.speed += cd.handb as f32 * dt;
            } else {
                let mut n9 = 0;
                for n10 in 0..3 {
                    if self.speed
                        >= (cd.swits[n10] / 2) as f32 + power * cd.swits[n10] as f32 / 196.0
                    {
                        n9 += 1;
                    }
                }
                if n9 != 3 {
                    self.speed += (cd.acelf[n9] / 2.0 + power * cd.acelf[n9] / 196.0) * dt;
                } else {
                    self.speed = (cd.swits[2] / 2) as f32 + power * cd.swits[2] as f32 / 196.0;
                }
            }
        }
        if input.pressed(Input::HANDBRAKE) && self.speed.abs() > cd.handb as f32 {
            if self.speed < 0.0 {
                self.speed += cd.handb as f32 * dt;
            } else {
                self.speed -= cd.handb as f32 * dt;
            }
        }
    }

    /// One legacy update, corresponding to [Java `Mad.drive`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L255).
    /// Quantization, counters and random consumption are part of this step;
    /// this routine does not accept a variable frame delta.
    pub fn drive(
        &mut self,
        control: Input,
        body: &mut Body,
        cd: CarSpec,
        trackers: &[Tracker],
        rng: &mut PhysicsRandom,
    ) {
        self.drive_movement(control, body, cd, trackers, rng);
    }

    pub(crate) fn drive_movement(
        &mut self,
        control: Input,
        body: &mut Body,
        cd: CarSpec,
        trackers: &[Tracker],
        rng: &mut PhysicsRandom,
    ) -> bool {
        // The convenience reference entry point has no external Integration
        // resource. Preserve Java's existing integer counters across calls.
        let mut integration = crate::legacy_physics::Integration {
            ground_contact_time: self.cntouch as f32,
            skid_time: self.dcnt as f32,
            destruction_time: self.cntdest as f32,
            ..crate::legacy_physics::Integration::default()
        };
        self.advance_motion(
            control,
            body,
            cd,
            trackers,
            rng,
            &mut MotionStep::new(crate::legacy_physics::Step::SOURCE, &mut integration),
        )
        .is_some()
    }

    fn rotate_air_controls(&mut self, body: &mut Body, inverted: bool, step: &MotionStep<'_>) {
        // Mad.drive: air-control pitch/yaw/roll immediately after comp growth.
        // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409
        let pitch = self.dcomp - self.ucomp;
        self.pzy += step.source_integer(step.integrate_angular_rate(pitch * cos(self.pxy)));
        let yaw = pitch * sin(self.pxy);
        body.xz +=
            step.source_integer(step.integrate_angular_rate(if inverted { yaw } else { -yaw }));
        self.pxy += step.source_integer(step.integrate_angular_rate(self.rcomp - self.lcomp));
    }

    /// One source assignment; keep calls inside the ordered wheel loop.
    /// [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836).
    fn rough_road_assignment(&mut self, cd: CarSpec, surface: u8, rng: &mut PhysicsRandom) {
        let wheel = (rng.random() * 4.0) as usize;
        let scale = if surface == 3 { -100.0 } else { -150.0 };
        let target = (f64::from(scale * rng.random() * (self.speed / cd.swits[2] as f32))
            * (f64::from(cd.bounce) - 0.3)) as f32;
        self.scy[wheel] = target;
    }

    // Original branch ordering and formulas; adaptation supplies units/cadence.
    pub(crate) fn advance_motion(
        &mut self,
        control: Input,
        body: &mut Body,
        cd: CarSpec,
        trackers: &[Tracker],
        rng: &mut PhysicsRandom,
        step: &mut MotionStep<'_>,
    ) -> Option<super::WallContact> {
        let rough_bursts = step.rough_bursts();
        let dt = step.elapsed();
        let up = control.pressed(Input::UP);
        let down = control.pressed(Input::DOWN);
        let left = control.pressed(Input::LEFT);
        let right = control.pressed(Input::RIGHT);
        let handb = control.pressed(Input::HANDBRAKE);
        let mut n = 1;
        let mut n2 = 1;
        let mut i = self.pzy.abs();
        while i > 270.0 {
            i -= 360.0;
        }
        let zyinv = i.abs() > 90.0;
        let mut j = self.pxy.abs();
        while j > 270.0 {
            j -= 360.0;
        }
        let mut n3 = i32::from(j.abs() > 90.0);
        if n3 != 0 {
            n2 = -1;
        }
        let mut b = false;
        self.capsized = false;
        if zyinv {
            if n3 != 0 {
                n3 = 0;
                b = true;
            } else {
                n3 = 1;
                self.capsized = true;
            }
            n = -1;
        } else if n3 != 0 {
            self.capsized = true;
        }
        let grat = if self.capsized {
            cd.flipy + self.squash
        } else {
            body.geometry.grat
        };
        // Wall front-sidedness must use the pose before this update's steering
        // and aerial rotation. Sampling after rotation can put a corner inside
        // the face and incorrectly classify its entry as a back-side arrival.
        let previous_query = step.begin_contact_history(body, self, grat);
        let wall_previous = step.java_bug_fixes().then(|| {
            chassis::wheel_points(
                body.geometry,
                grat,
                Orientation {
                    heading: body.xz,
                    roll: self.pxy,
                    pitch: self.pzy,
                },
                [body.x, body.y, body.z],
            )
        });
        #[cfg(test)]
        super::contact_trace::record("entry", self, body, grat, None);
        // Source n4/n5/n6 are commanded air-translation velocities. They add
        // travel once over dt, separately from passive wheel momentum.
        let (mut n4, mut n5, mut n6) = (0.0, 0.0, 0.0);
        if self.mtouch {
            self.loop_state = 0;
        }
        if self.wtouch {
            if self.loop_state == 2 || self.loop_state == -1 {
                self.loop_state = -1;
                if left {
                    self.pl = true;
                }
                if right {
                    self.pr = true;
                }
                if up {
                    self.pu = true;
                }
                if down {
                    self.pd = true;
                }
            }
            self.ucomp = 0.0;
            self.dcomp = 0.0;
            self.lcomp = 0.0;
            self.rcomp = 0.0;
        }
        if handb {
            if !self.pushed {
                if !self.wtouch {
                    if self.loop_state == 0 {
                        self.loop_state = 1;
                    }
                } else if self.gtouch {
                    self.pushed = true;
                }
            }
        } else {
            self.pushed = false;
        }
        if self.loop_state == 1 {
            let n7 = (self.scy[0] + self.scy[1] + self.scy[2] + self.scy[3]) / 4.0;
            self.scy.fill(n7);
            self.loop_state = 2;
        }
        if !self.dest {
            if self.loop_state == 2 {
                if up {
                    if self.ucomp == 0.0 {
                        self.ucomp = (10.0 + (self.scy[0] + 50.0) / 20.0).clamp(5.0, 10.0);
                        self.ucomp *= cd.airs;
                    }
                    if self.ucomp < 20.0 {
                        self.ucomp =
                            step.air_growth(self.ucomp + ((0.5 * f64::from(cd.airs)) as f32) * dt);
                    }
                    n4 = -(cd.airc as f32) * sin(body.xz) * n2 as f32;
                    n5 = cd.airc as f32 * cos(body.xz) * n2 as f32;
                } else if self.ucomp != 0.0 && self.ucomp > -2.0 {
                    self.ucomp = step
                        .air_release(self.ucomp - ((0.5 * f64::from(cd.airs)) as f32) * dt, -2.0);
                }
                // Java tests ucomp while releasing dcomp. Keep the source
                // comparison without bug fixes; the repair uses its own state.
                let down_release = if step.java_bug_fixes() {
                    self.dcomp > -2.0
                } else {
                    self.ucomp > -2.0
                };
                if down {
                    if self.dcomp == 0.0 {
                        self.dcomp = (10.0 + (self.scy[0] + 50.0) / 20.0).clamp(5.0, 10.0);
                        self.dcomp *= cd.airs;
                    }
                    if self.dcomp < 20.0 {
                        self.dcomp =
                            step.air_growth(self.dcomp + ((0.5 * f64::from(cd.airs)) as f32) * dt);
                    }
                    n6 = -(cd.airc as f32);
                } else if self.dcomp != 0.0 && down_release {
                    self.dcomp = step
                        .air_release(self.dcomp - ((0.5 * f64::from(cd.airs)) as f32) * dt, -2.0);
                }
                if left {
                    if self.lcomp == 0.0 {
                        self.lcomp = 5.0;
                    }
                    if self.lcomp < 20.0 {
                        self.lcomp = step.air_growth(self.lcomp + (2.0 * cd.airs) * dt);
                    }
                    n4 = -(cd.airc as f32) * cos(body.xz) * n as f32;
                    n5 = -(cd.airc as f32) * sin(body.xz) * n as f32;
                } else if self.lcomp > 0.0 {
                    self.lcomp = step.air_release(self.lcomp - (2.0 * cd.airs) * dt, 0.0);
                }
                if right {
                    if self.rcomp == 0.0 {
                        self.rcomp = 5.0;
                    }
                    if self.rcomp < 20.0 {
                        self.rcomp = step.air_growth(self.rcomp + (2.0 * cd.airs) * dt);
                    }
                    n4 = cd.airc as f32 * cos(body.xz) * n as f32;
                    n5 = cd.airc as f32 * sin(body.xz) * n as f32;
                } else if self.rcomp > 0.0 {
                    self.rcomp = step.air_release(self.rcomp - (2.0 * cd.airs) * dt, 0.0);
                }
                self.rotate_air_controls(body, zyinv, step);
            } else {
                self.accelerate_scaled(control, cd, dt);
                if self.loop_state == -1 && body.y < 100.0 {
                    // Preserve the per-control release latch from Mad.drive.
                    for (pressed, latch, comp) in [
                        (left, &mut self.pl, &mut self.lcomp),
                        (right, &mut self.pr, &mut self.rcomp),
                        (up, &mut self.pu, &mut self.ucomp),
                        (down, &mut self.pd, &mut self.dcomp),
                    ] {
                        if pressed {
                            if !*latch {
                                if *comp == 0.0 {
                                    *comp = 5.0 * cd.airs;
                                }
                                if *comp < 20.0 {
                                    *comp = step.air_growth(*comp + (2.0 * cd.airs) * dt);
                                }
                            }
                        } else {
                            if *comp > 0.0 {
                                *comp = step.air_release(*comp - (2.0 * cd.airs) * dt, 0.0);
                            }
                            *latch = false;
                        }
                    }
                    self.rotate_air_controls(body, zyinv, step);
                }
            }
        }
        // Wheel steering is an authored rate, expressed by Java as degrees per
        // reference update. Keep fractional steering at arbitrary configured rates.
        body.wxz = step.steering(body.wxz, cd.turn, self.speed, left, right);
        let mut n12 = ((3600.0 / (self.speed * self.speed)) as i32 as f32).max(5.0);
        if self.speed < 0.0 {
            n12 = -n12;
        }
        if self.wtouch {
            if !self.capsized {
                // Java i32 multiplication wraps at low speeds; widened denominator has
                // the same quotient (zero) for the bounded steering numerator.
                self.fxz = (if handb {
                    body.wxz / n12
                } else {
                    body.wxz / (n12 * 3.0)
                }) as i32 as f32;
                body.xz += step.source_integer(step.integrate_angular_rate(body.wxz / n12));
            }
            self.wtouch = false;
            self.gtouch = false;
        } else {
            body.xz += step.integrate_angular_rate(self.fxz);
        }
        if self.speed > 30.0 || self.speed < -100.0 {
            while (self.mxz - self.cxz).abs() > 180.0 {
                if self.cxz > self.mxz {
                    self.cxz -= 360.0;
                } else if self.cxz < self.mxz {
                    self.cxz += 360.0;
                }
            }
            if (self.mxz - self.cxz).abs() < 30.0 {
                let error = self.mxz - self.cxz;
                self.cxz += if step.experimental() {
                    error * (1.0 - super::rates::retention(0.75, dt))
                } else {
                    (error / 4.0) as i32 as f32
                };
            } else {
                self.cxz += step.legacy_increment(if self.cxz > self.mxz { -10.0 } else { 10.0 });
            }
        }
        let (mut x, mut y, mut z) = ([0.0; 4], [0.0; 4], [0.0; 4]);
        for k in 0..4 {
            x[k] = body.geometry.keyx[k] as f32 + body.x;
            y[k] = grat as f32 + body.y;
            z[k] = body.z + body.geometry.keyz[k] as f32;
            self.scy[k] += 7.0 * dt;
        }
        rot(&mut x, &mut y, body.x, body.y, self.pxy);
        rot(&mut y, &mut z, body.y, body.z, self.pzy);
        rot(&mut x, &mut z, body.x, body.z, body.xz);
        let mut probes = [x, y, z];
        step.apply_contact_history(&mut probes);
        [x, y, z] = probes;
        #[cfg(test)]
        {
            let mut points = [x, y, z];
            super::contact_trace::probe_history::apply(&mut points);
            super::contact_trace::apply_probe_offset(&mut points);
            [x, y, z] = points;
        }
        let free_start_points = [x, y, z];
        // Lazily queried only when a later wall tries to override a surface.
        let mut prior_surface: [Option<Option<&Tracker>>; 4] = [None; 4];
        let mut wall_step = wall_previous
            .map(|rigid| super::walls::WallStep::new(rigid).with_query_previous(previous_query));
        let free_start_y = y;
        #[cfg(test)]
        if step.experimental() {
            super::contact_trace::record("probe_start", self, body, grat, Some(free_start_points));
        }
        let n15 = mean(self.scx) as i32;
        let n16 = mean(self.scz) as i32;
        let wheels = 0..4;
        #[cfg(test)]
        let wheels = if super::contact_trace::Horizontal::override_clamp(
            &mut self.scx,
            &mut self.scz,
            [n15, n16],
        ) {
            0..0
        } else {
            wheels
        };
        for k in wheels {
            if self.scx[k] - n15 as f32 > 200.0 {
                self.scx[k] = (200 + n15) as f32;
            }
            if self.scx[k] - (n15 as f32) < -200.0 {
                self.scx[k] = (n15 - 200) as f32;
            }
            if self.scz[k] - n16 as f32 > 200.0 {
                self.scz[k] = (200 + n16) as f32;
            }
            if self.scz[k] - (n16 as f32) < -200.0 {
                self.scz[k] = (n16 - 200) as f32;
            }
        }
        for k in 0..4 {
            // Predict travel using the same physical endpoint velocity that
            // grip, contact and observations use; no velocity-frame offset.
            y[k] += step.vertical_displacement(self.scy[k], 7.0);
            x[k] += mean(self.scx) * dt;
            z[k] += mean(self.scz) * dt;
        }
        #[cfg(test)]
        if super::contact_trace::translation_gate::enabled() {
            super::contact_trace::record("ungated_prediction", self, body, grat, Some([x, y, z]));
            super::contact_trace::translation_gate::apply(self.scy, free_start_y, &mut y);
        }
        let free_alignment_velocity = self.scy;
        // Mad's temporary probes carry deformation, not a predicted rigid pose.
        // Preserve their rate-driven travel; the authored angular response is
        // integrated later, after contact. Rigidifying here both removes the
        // compression signal and turns geometric prediction into new wheel rates.
        // Only the obvious elapsed-time displacement/gravity conversion belongs
        // at this boundary. See docs/compression-operator.md.
        let free_alignment_points = [x, y, z];
        #[cfg(test)]
        if step.experimental() {
            super::contact_trace::record(
                "virtual_prediction",
                self,
                body,
                grat,
                Some(free_alignment_points),
            );
        }
        #[cfg(test)]
        super::contact_trace::record("free", self, body, grat, Some(free_alignment_points));
        let mut n22 = surface_skid(trackers, [body.x, body.z]);
        let mut b3 = false;
        // The source flag describes the preceding contact update. It must not
        // keep applying tyre grip after the free trajectory has left support.
        // Source ordering: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L702
        let wheel_support = if step.java_bug_fixes() {
            chassis::supporting_wheels(free_alignment_points, Some(free_start_points), trackers)
        } else {
            [true; 4]
        };
        // mtouch is source driving readiness, including its timed partial-contact
        // latch. It does not establish current road support for every wheel.
        let drive_ready = self.mtouch;
        if let Some(wall) = &mut wall_step {
            wall.before_grip(self.scx, self.scz);
        }
        let heading_change = step.grip_heading_change(self.txz - body.xz, drive_ready);
        #[cfg(test)]
        super::contact_trace::record_drive(super::contact_trace::DriveEvent::Grip {
            enabled: drive_ready,
            heading_change,
        });
        if drive_ready {
            // Bounded tyre velocity correction: the correction is a rate,
            // while consecutive heading samples are normalized experimentally.
            // The first sample after skipped grip retains Java's finite error.
            let mut n25 = cd.grip - heading_change.abs() * self.speed / 250.0;
            if handb {
                n25 -= heading_change.abs() * 4.0;
            }
            if drive_ready && n25 < cd.grip {
                if self.skid != 2 {
                    self.skid = 1;
                }
                if step.uses_source_arithmetic() {
                    self.speed -= self.speed / 100.0;
                } else {
                    self.speed *= super::rates::retention(0.99, dt);
                }
            } else if drive_ready && self.skid == 1 {
                self.skid = 2;
            }
            if n22 == 1 {
                n25 = (f64::from(n25) * 0.75) as f32;
            }
            if n22 == 2 {
                n25 = (f64::from(n25) * 0.55) as f32;
            }
            let mut n26 = -((self.speed * sin(body.xz) * cos(self.pzy)) as i32 as f32);
            let mut n27 = (self.speed * cos(body.xz) * cos(self.pzy)) as i32 as f32;
            let mut n28 = -((self.speed * sin(self.pzy)) as i32 as f32);
            if self.capsized || self.dest {
                n26 = 0.0;
                n27 = 0.0;
                n28 = 0.0;
                n25 = cd.grip / 5.0;
                if drive_ready && self.speed > 0.0 {
                    self.speed -= 2.0 * dt;
                } else if drive_ready {
                    self.speed += 2.0 * dt;
                }
            }
            if drive_ready {
                approach(&mut self.speed, 0.0, 0.5 * dt);
            }
            n25 = n25.max(cd.minimum_grip);
            for k in 0..4 {
                // Traction is a road constraint. A hanging/departing wheel must
                // keep its channels, including gravity, rather than receiving
                // tyre correction from the historical whole-car drive latch.
                // Disabling Java bug fixes keeps all four source corrections,
                // independently of the timestep adaptation option.
                if !step.java_bug_fixes() || wheel_support[k] {
                    #[cfg(test)]
                    let horizontal_dt = if super::contact_trace::Horizontal::NoGrip.active() {
                        0.0
                    } else {
                        dt
                    };
                    #[cfg(not(test))]
                    let horizontal_dt = dt;
                    approach(&mut self.scx[k], n26, n25 * horizontal_dt);
                    approach(&mut self.scz[k], n27, n25 * horizontal_dt);
                    approach(&mut self.scy[k], n28, n25 * dt);
                }
                // Preserve skid/roughness cadence and RNG draws under the source drive latch.
                if !drive_ready {
                    continue;
                }
                if n25 < cd.grip {
                    self.dcnt = step.skid_counter((self.txz - body.xz).abs() > f32::EPSILON);
                    if self.dcnt as f32 > 40.0 * n25 / cd.grip || self.capsized {
                        if f64::from(rng.random()) > 0.65 {
                            // Mad.drive invokes xtGraphics.skid from this exact
                            // random pulse. xtGraphics accepts it only when
                            // this wheel's planar velocity exceeds 150; retain
                            // that accepted event instead of later testing the
                            // car's different scalar speed in presentation.
                            let wheel_speed =
                                f64::from(self.scx[k] * self.scx[k] + self.scz[k] * self.scz[k])
                                    .sqrt();
                            if !self.capsized && wheel_speed > 150.0 {
                                self.skid_events = self.skid_events.wrapping_add(1);
                                self.skid_surface = n22;
                            }
                            consume_dust(
                                rng,
                                k,
                                self.scx[k],
                                self.scz[k],
                                self.tilt,
                                self.capsized && self.mtouch,
                            );
                        }
                    } else {
                        if n22 == 1 && f64::from(rng.random()) > 0.8 {
                            consume_dust(
                                rng,
                                k,
                                self.scx[k],
                                self.scz[k],
                                self.tilt,
                                self.capsized && self.mtouch,
                            );
                        }
                        if (n22 == 2 || n22 == 3) && f64::from(rng.random()) > 0.6 {
                            consume_dust(
                                rng,
                                k,
                                self.scx[k],
                                self.scz[k],
                                self.tilt,
                                self.capsized && self.mtouch,
                            );
                        }
                    }
                } else if self.dcnt != 0 {
                    self.dcnt = step.decay_skid_counter();
                }
                // The source assigns an upward velocity, not a velocity increment.
                // Movement already integrates that velocity over elapsed time;
                // scaling this assignment by dt would shrink every rough kick.
                // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836
                if (n22 == 3 || n22 == 4) && rough_bursts != 0 {
                    self.rough_road_assignment(cd, n22, rng);
                }
            }
            // At 20 Hz a tick can straddle two authored burst times. Apply the
            // extra disturbances without repeating grip, control or collision
            // updates. At native/finer rates this loop normally has no work.
            if n22 == 3 || n22 == 4 {
                for _ in 1..rough_bursts {
                    for _ in 0..4 {
                        self.rough_road_assignment(cd, n22, rng);
                    }
                }
            }
            if drive_ready {
                self.txz = body.xz;
                let mut n29 = self.scx.iter().copied().sum::<f32>();
                let mut n30 = self.scz.iter().copied().sum::<f32>();
                self.mxz = step.source_double_integer(chassis::motion_heading(
                    n29,
                    n30,
                    step.java_bug_fixes(),
                ));
                if self.skid == 2 {
                    if !self.capsized {
                        n29 /= 4.0;
                        n30 /= 4.0;
                        let mut projected_speed = libm::sqrt(f64::from(n29 * n29 + n30 * n30))
                            as f32
                            * cos(self.mxz - body.xz);
                        if b {
                            projected_speed = -projected_speed;
                        }
                        #[cfg(test)]
                        super::contact_trace::record_drive(
                            super::contact_trace::DriveEvent::Reconciliation {
                                before: self.speed,
                                after: projected_speed,
                                complete: true,
                            },
                        );
                        self.speed = projected_speed;
                    }
                    self.skid = 0;
                }

                // Mad.drive disables rough-road visual kicks once a capsized car
                // has no horizontal wheel motion. Without this, the modern
                // separated stunt phase receives a spurious visual roll while
                // the Java body remains still.
                if self.capsized && n29 == 0.0 && n30 == 0.0 {
                    n22 = 0;
                }
                self.mtouch = false;
                b3 = true;
            }
        }
        if !drive_ready && self.skid != 2 {
            // Preserve Mad.drive's trigger at every configured rate: losing
            // full support arms speed reconciliation, including partial contact.
            // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L873
            self.skid = 2;
        }
        #[cfg(test)]
        super::contact_trace::record("collision", self, body, grat, Some([x, y, z]));
        let mut ground_count = 0;
        // Snap-to-flat needs the final support patch, not a count from before
        // later ramp projections. Entries are discarded when a slope moves a
        // previously horizontal contact. Heights identify a shared flat plane.
        let mut horizontal_planes = [None; 4];
        let mut geometric_projection = free_start_points;
        for k in 0..4 {
            let ground = 250.0;
            // The adapted projection retains the source reach without erasing
            // small outward substeps. Source comparison keeps its original test.
            if step.horizontal_contact(y[k], free_start_y[k], ground) {
                ground_count += 1;
                self.wtouch = true;
                self.gtouch = true;
                if !b3 && self.scy[k] != 7.0 * dt {
                    consume_dust(
                        rng,
                        k,
                        self.scx[k],
                        self.scz[k],
                        0.0,
                        self.capsized && self.mtouch,
                    );
                }
                y[k] = ground;
                if step.experimental()
                    && chassis::horizontal_contact(geometric_projection[1][k], ground)
                {
                    geometric_projection[1][k] = ground;
                }
                horizontal_planes[k] = Some(250);
                let n45 = ((sin(self.pxy).abs() + sin(self.pzy).abs()) / 3.0).min(0.4);
                let n46 = (n45 + cd.bounce).max(1.1);
                self.regy(k, (self.scy[k] * n46).abs(), body, cd, rng);
                #[cfg(test)]
                let contact_incoming = self.scy[k];
                self.scy[k] = super::impacts::horizontal_rebound(self.scy[k], n46);
                #[cfg(test)]
                super::contact_trace::patch::record(super::contact_trace::patch::Contact {
                    wheel: k,
                    tracker: None,
                    point: [x[k], ground, z[k]],
                    incoming: contact_incoming,
                    outgoing: self.scy[k],
                });
            }
        }
        // Original slope transforms. Tracker order is part of the simulation contract.
        let mut slope_count = 0;
        let mut handled = [false; 4];
        let mut handled_surface: [Option<&Tracker>; 4] = [None; 4];
        let mut wall_hit = false;
        let mut wall_contact = None;
        for (tracker_index, t) in trackers.iter().enumerate() {
            // Reject only trackers with no wheel inside the source's strict
            // contact box. Read the live probes here: earlier trackers may
            // have moved them. This keeps tracker order and all contact logic,
            // while avoiding slope setup for unrelated parts of the stage.
            if !(0..4).any(|k| {
                x[k] > (t.x - t.radx) as f32
                    && x[k] < (t.x + t.radx) as f32
                    && z[k] > (t.z - t.radz) as f32
                    && z[k] < (t.z + t.radz) as f32
                    && y[k] > (t.y - t.rady) as f32
                    && y[k] < (t.y + t.rady) as f32
            }) {
                if previous_query.is_some() && (t.xy.abs() == 90 || t.zy.abs() == 90) {
                    let mut eligible = 0_u8;
                    for k in 0..4 {
                        let solid_wall = step.java_bug_fixes()
                            && wall_override_allowed(
                                t,
                                handled_surface[k],
                                self.scx[k],
                                self.scz[k],
                            );
                        if handled[k] && !solid_wall {
                            continue;
                        }
                        if handled[k]
                            && solid_wall
                            && t.source_object.is_some()
                            && handled_surface[k].is_some_and(|surface| {
                                let previous = prior_surface[k].get_or_insert_with(|| {
                                    first_containing_surface(&free_start_points, k, trackers)
                                });
                                continues_support(*previous, surface)
                            })
                        {
                            continue;
                        }
                        eligible |= 1 << k;
                    }
                    if let Some(wall) = &mut wall_step {
                        wall.consider_rigid_face(tracker_index, t, eligible);
                    }
                }
                continue;
            }
            let mut n54 = 0;
            let mut n55 = 0;
            for k in 0..4 {
                // Repair a model's slope hiding its own solid side wall. Keep
                // Java's earlier-model ownership between overlapping objects:
                // resolving the next model's hidden end cap creates a barrier
                // at an otherwise traversable half-pipe join.
                // Retain the source's approach-direction condition for this
                // override. Rotation/reconstruction alone must not reintroduce
                // a back-facing cap after the slope has already handled it.
                let solid_wall = step.java_bug_fixes()
                    && wall_override_allowed(t, handled_surface[k], self.scx[k], self.scz[k]);
                if (!handled[k] || solid_wall)
                    && x[k] > (t.x - t.radx) as f32
                    && x[k] < (t.x + t.radx) as f32
                    && z[k] > (t.z - t.radz) as f32
                    && z[k] < (t.z + t.radz) as f32
                    && y[k] > (t.y - t.rady) as f32
                    && y[k] < (t.y + t.rady) as f32
                {
                    if step.java_bug_fixes()
                        && adjoining_support_owns_wheel(t, &[x, y, z], k, trackers)
                    {
                        continue;
                    }
                    if handled[k]
                        && solid_wall
                        // Global boundaries have no model seam to hand off.
                        && t.source_object.is_some()
                        && handled_surface[k].is_some_and(|surface| {
                            let previous = prior_surface[k].get_or_insert_with(|| {
                                first_containing_surface(&free_start_points, k, trackers)
                            });
                            continues_support(*previous, surface)
                        })
                    {
                        continue;
                    }
                    if t.xy == 0
                        && t.zy == 0
                        && t.y != 250
                        && step.horizontal_contact(y[k], free_start_y[k], t.y as f32)
                    {
                        handled[k] = true;
                        handled_surface[k] = Some(t);
                        n55 += 1;
                        self.wtouch = true;
                        self.gtouch = true;
                        // Mad.drive L954: elevated horizontal trackers consume
                        // the same landing-dust draw as the ground plane.
                        if !b3 && self.scy[k] != 7.0 * dt {
                            consume_dust(
                                rng,
                                k,
                                self.scx[k],
                                self.scz[k],
                                0.0,
                                self.capsized && self.mtouch,
                            );
                        }
                        y[k] = t.y as f32;
                        if step.experimental()
                            && chassis::within_tracker(&geometric_projection, k, t)
                            && chassis::horizontal_contact(geometric_projection[1][k], t.y as f32)
                        {
                            geometric_projection[1][k] = t.y as f32;
                        }
                        horizontal_planes[k] = Some(t.y);
                        let n59 = ((sin(self.pxy).abs() + sin(self.pzy).abs()) / 3.0).min(0.4);
                        let n60 = (n59 + cd.bounce).max(1.1);
                        self.regy(k, (self.scy[k] * n60).abs(), body, cd, rng);
                        #[cfg(test)]
                        let contact_incoming = self.scy[k];
                        self.scy[k] = super::impacts::horizontal_rebound(self.scy[k], n60);
                        #[cfg(test)]
                        super::contact_trace::patch::record(super::contact_trace::patch::Contact {
                            wheel: k,
                            tracker: Some(tracker_index),
                            point: [x[k], t.y as f32, z[k]],
                            incoming: contact_incoming,
                            outgoing: self.scy[k],
                        });
                    }
                    if self.wall_collision(
                        t,
                        k,
                        &mut z,
                        body,
                        cd,
                        rng,
                        b3,
                        true,
                        wall_step.as_mut().map(|wall| (tracker_index, wall)),
                    ) {
                        handled[k] = true;
                        handled_surface[k] = Some(t);
                        wall_hit = true;
                        if !t.notwall && wall_contact.is_none() {
                            wall_contact =
                                Some(super::WallContact::at([x[k], y[k], z[k]], t.zy, true));
                        }
                    }
                    if self.wall_collision(
                        t,
                        k,
                        &mut x,
                        body,
                        cd,
                        rng,
                        b3,
                        false,
                        wall_step.as_mut().map(|wall| (tracker_index, wall)),
                    ) {
                        handled[k] = true;
                        handled_surface[k] = Some(t);
                        wall_hit = true;
                        if !t.notwall && wall_contact.is_none() {
                            wall_contact =
                                Some(super::WallContact::at([x[k], y[k], z[k]], t.xy, false));
                        }
                    }
                    if t.zy != 0 && t.zy.abs() != 90 {
                        handled[k] = true;
                        handled_surface[k] = Some(t);
                        let angle = (90 + t.zy) as f32;
                        let divisor = (1.0 + (50 - t.zy.abs()) as f32 / 30.0).max(1.0);
                        let n92 = t.y as f32
                            + ((y[k] - t.y as f32) * cos(angle) - (z[k] - t.z as f32) * sin(angle));
                        let mut n93 = t.z as f32
                            + ((y[k] - t.y as f32) * sin(angle) + (z[k] - t.z as f32) * cos(angle));
                        #[cfg(test)]
                        let observed = (n93 - t.z as f32, self.scy[k]);
                        if n93 > t.z as f32 && n93 < (t.z + 200) as f32 {
                            if step.experimental() {
                                chassis::project_initial_slope(&mut geometric_projection, k, t, 2);
                            }
                            horizontal_planes[k] = None;
                            let start_depth = (free_start_y[k] - t.y as f32) * sin(angle)
                                + (free_start_points[2][k] - t.z as f32) * cos(angle);
                            self.scy[k] -= step.slope_feedback(
                                n93 - t.z as f32,
                                start_depth,
                                sin(angle),
                                divisor,
                                7.0,
                            );
                            n93 = t.z as f32;
                        }
                        #[cfg(test)]
                        super::contact_trace::record_slope(super::contact_trace::SlopeSample {
                            tracker: tracker_index,
                            wheel: k,
                            axis: 2,
                            slope: t.zy,
                            depth: observed.0,
                            start_depth: (free_start_y[k] - t.y as f32) * sin(angle)
                                + (free_start_points[2][k] - t.z as f32) * cos(angle),
                            divisor,
                            incoming: observed.1,
                            outgoing: self.scy[k],
                        });
                        if n93 > (t.z - 30) as f32 {
                            if t.skid == 2 {
                                n54 += 1;
                            } else {
                                slope_count += 1;
                            }
                            self.wtouch = true;
                            self.gtouch = false;
                            if !b3 && n22 != 0 {
                                consume_dust(
                                    rng,
                                    k,
                                    self.scx[k],
                                    self.scz[k],
                                    0.0,
                                    self.capsized && self.mtouch,
                                );
                            }
                        }
                        y[k] = t.y as f32
                            + ((n92 - t.y as f32) * cos(-angle) - (n93 - t.z as f32) * sin(-angle));
                        z[k] = t.z as f32
                            + ((n92 - t.y as f32) * sin(-angle) + (n93 - t.z as f32) * cos(-angle));
                    }
                    if t.xy != 0 && t.xy.abs() != 90 {
                        handled[k] = true;
                        handled_surface[k] = Some(t);
                        let angle = (90 + t.xy) as f32;
                        let divisor = (1.0 + (50 - t.xy.abs()) as f32 / 30.0).max(1.0);
                        let n97 = t.y as f32
                            + ((y[k] - t.y as f32) * cos(angle) - (x[k] - t.x as f32) * sin(angle));
                        let mut n98 = t.x as f32
                            + ((y[k] - t.y as f32) * sin(angle) + (x[k] - t.x as f32) * cos(angle));
                        #[cfg(test)]
                        let observed = (n98 - t.x as f32, self.scy[k]);
                        if n98 > t.x as f32 && n98 < (t.x + 200) as f32 {
                            if step.experimental() {
                                chassis::project_initial_slope(&mut geometric_projection, k, t, 0);
                            }
                            horizontal_planes[k] = None;
                            let start_depth = (free_start_y[k] - t.y as f32) * sin(angle)
                                + (free_start_points[0][k] - t.x as f32) * cos(angle);
                            self.scy[k] -= step.slope_feedback(
                                n98 - t.x as f32,
                                start_depth,
                                sin(angle),
                                divisor,
                                7.0,
                            );
                            n98 = t.x as f32;
                        }
                        #[cfg(test)]
                        super::contact_trace::record_slope(super::contact_trace::SlopeSample {
                            tracker: tracker_index,
                            wheel: k,
                            axis: 0,
                            slope: t.xy,
                            depth: observed.0,
                            start_depth: (free_start_y[k] - t.y as f32) * sin(angle)
                                + (free_start_points[0][k] - t.x as f32) * cos(angle),
                            divisor,
                            incoming: observed.1,
                            outgoing: self.scy[k],
                        });
                        if n98 > (t.x - 30) as f32 {
                            if t.skid == 2 {
                                n54 += 1;
                            } else {
                                slope_count += 1;
                            }
                            self.wtouch = true;
                            self.gtouch = false;
                            if !b3 && n22 != 0 {
                                consume_dust(
                                    rng,
                                    k,
                                    self.scx[k],
                                    self.scz[k],
                                    0.0,
                                    self.capsized && self.mtouch,
                                );
                            }
                        }
                        y[k] = t.y as f32
                            + ((n97 - t.y as f32) * cos(-angle) - (n98 - t.x as f32) * sin(-angle));
                        x[k] = t.x as f32
                            + ((n97 - t.y as f32) * sin(-angle) + (n98 - t.x as f32) * cos(-angle));
                    }
                }
            }
            if n54 == 4 {
                self.mtouch = true;
            }
            if n55 == 4 {
                ground_count = 4;
            }
        }
        if slope_count == 4 {
            self.mtouch = true;
        }

        if wall_hit {
            let mut a = (body.xz + 45.0).abs();
            while a > 180.0 {
                a -= 360.0;
            }
            self.pmlt = if a.abs() > 90.0 { 1 } else { -1 };
            let mut a = (body.xz - 45.0).abs();
            while a > 180.0 {
                a -= 360.0;
            }
            self.nmlt = if a.abs() > 90.0 { 1 } else { -1 };
        }
        body.xz += step.source_integer(step.integrate_angular_rate(
            self.forca
                * (self.scz[0] * self.nmlt as f32 - self.scz[1] * self.pmlt as f32
                    + self.scz[2] * self.pmlt as f32
                    - self.scz[3] * self.nmlt as f32
                    + self.scx[0] * self.pmlt as f32
                    + self.scx[1] * self.nmlt as f32
                    - self.scx[2] * self.nmlt as f32
                    - self.scx[3] * self.pmlt as f32),
        ));
        // Mad.drive L1274-L1368 uses the same compression candidates for
        // ramps, walls, flat ground, and flight. Preserve its narrowing and
        // strongest-pair selection at the source boundary.
        // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274
        #[cfg(test)]
        super::contact_trace::record("projected", self, body, grat, Some([x, y, z]));
        // Contact and grip update the same authored channels used for travel.
        // Geometry prediction no longer creates a second set of point rates.
        if step.experimental() {
            #[cfg(test)]
            super::contact_trace::record("response", self, body, grat, Some([x, y, z]));
        }

        #[cfg(test)]
        super::contact_trace::patch::finish(horizontal_planes);

        let shared_flat_patch = horizontal_planes[0].is_some()
            && horizontal_planes
                .iter()
                .all(|plane| *plane == horizontal_planes[0]);
        let alignment_frame = chassis::AlignmentFrame {
            orientation: Orientation {
                heading: body.xz,
                roll: self.pxy,
                pitch: self.pzy,
            },
            signs: [
                if zyinv { -1.0 } else { 1.0 },
                if n3 == 0 { 1.0 } else { -1.0 },
            ],
            free_velocity: free_alignment_velocity,
            start: free_start_points,
            geometric: geometric_projection,
            java_bug_fixes: step.java_bug_fixes(),
        };
        #[cfg(test)]
        if step.experimental() {
            super::contact_trace::record("geometric", self, body, grat, Some(geometric_projection));
        }
        let (pitch, roll) = if step.experimental() {
            chassis::experimental_alignment(
                body.geometry,
                self.scy,
                free_alignment_points,
                [x, y, z],
                dt,
                alignment_frame,
            )
        } else if step.java_bug_fixes() {
            chassis::corrected_source_alignment(
                body.geometry,
                self.scy,
                free_alignment_points,
                [x, y, z],
                alignment_frame,
            )
        } else {
            chassis::source_alignment(body.geometry, self.scy, [x, y, z])
        };
        if zyinv {
            self.pzy -= pitch;
        } else {
            self.pzy += pitch;
        }
        if n3 == 0 {
            self.pxy += roll;
        } else {
            self.pxy -= roll;
        }
        #[cfg(test)]
        if step.experimental() {
            super::contact_trace::record("compressed", self, body, grat, Some([x, y, z]));
        }
        #[cfg(test)]
        if !step.experimental() {
            super::contact_trace::record("aligned", self, body, grat, Some([x, y, z]));
        }
        // Mad.drive L1369-L1425 assumes its earlier floor count still describes
        // the final contacts. Keep that source path without bug fixes; the repair must
        // not erase a ramp-generated turn using stale flat-ground contacts.
        // This source snap can add to a near-90-degree coarse contact turn;
        // the active Masheen/edge regression records that separate discontinuity.
        // Physical near-flat classification retains Java's visual reset too.
        if ground_count == 4 && (!step.java_bug_fixes() || shared_flat_patch) {
            let mut n114 = 0;
            for (physical, visual) in [(&mut self.pzy, &mut body.zy), (&mut self.pxy, &mut body.xy)]
            {
                while *physical < 360.0 {
                    *physical += 360.0;
                    *visual += 360.0;
                }
                while *physical > 360.0 {
                    *physical -= 360.0;
                    *visual -= 360.0;
                }
                if *physical < 190.0 && *physical > 170.0 {
                    *physical = 180.0;
                    *visual = 180.0;
                    n114 += 1;
                }
                if *physical > 350.0 || *physical < 10.0 {
                    *physical = 0.0;
                    *visual = 0.0;
                    n114 += 1;
                }
            }
            if n114 == 2 {
                self.mtouch = true;
            }
        }
        if !self.mtouch && self.wtouch {
            step.add_ground_contact_time(dt);
            self.cntouch = step.ground_contact_time().min(10.0) as i32;
            if step.ground_contact_time() > 10.0 {
                self.mtouch = true;
            }
        } else {
            self.cntouch = 0;
            step.clear_ground_contact_time();
        }
        let final_orientation = Orientation {
            heading: body.xz,
            roll: self.pxy,
            pitch: self.pzy,
        };
        if step.experimental() {
            #[cfg(test)]
            super::contact_trace::record("pose", self, body, grat, Some([x, y, z]));
            #[cfg(test)]
            super::contact_trace::record("aligned", self, body, grat, Some([x, y, z]));
        }
        // Java's approximate inverse can translate an unchanged tilted car
        // once per evaluation. Repair that source coordinate bug independently
        // of the experimental motion clock; probes remain temporary.
        let position = if step.java_bug_fixes() {
            chassis::reconstruct_origin(body.geometry, grat, final_orientation, [x, y, z])
        } else {
            chassis::reconstruct(body.geometry, grat, final_orientation, zyinv, &x, &y, &z)
        };
        body.x = step.source_integer(position[0] + n4 * dt);
        body.y = step.source_integer(position[1] + n6 * dt);
        body.z = step.source_integer(position[2] + n5 * dt);
        if let Some(wall) = &wall_step {
            let support_offset = if self.capsized {
                cd.flipy + self.squash
            } else {
                body.geometry.grat
            };
            let correction = wall.constrain(body, support_offset, self.pzy, self.pxy, trackers);
            wall_contact = wall_contact.or(correction);
        }
        if step.java_bug_fixes() && horizontal_planes.contains(&Some(250)) {
            #[cfg(test)]
            super::contact_trace::record("before_floor_repair", self, body, grat, None);
            chassis::constrain_floor(body, grat, final_orientation);
        }
        #[cfg(test)]
        super::contact_trace::record("reconstructed", self, body, grat, None);
        #[cfg(test)]
        super::contact_trace::probe_history::finish([x, y, z], self, body, grat);
        step.finish_contact_history(body, self, grat, [x, y, z]);
        // The body follower has an authored-time settling response. Applying
        // its half-error correction on every fine tick accelerates the visible
        // rotation even when the physical target has the correct rate.
        if step.java_bug_fixes() || self.speed.abs() > 10.0 || !self.mtouch {
            for (physical, visual) in [(self.pxy, &mut body.xy), (self.pzy, &mut body.zy)] {
                if step.java_bug_fixes() {
                    *visual = chassis::follow_orientation(*visual, physical, dt);
                } else if !step.uses_source_arithmetic() {
                    *visual = physical - chassis::follow_error(physical - *visual, dt);
                } else if (physical - *visual).abs() >= 4.0 {
                    let correction =
                        (2.0 + (physical - *visual).abs() / 2.0) * (physical - *visual).signum();
                    *visual += correction as i32 as f32;
                } else {
                    *visual = physical;
                }
            }
        }
        #[cfg(test)]
        if step.experimental() {
            super::contact_trace::record("followed", self, body, grat, None);
        }
        if self.wtouch && !self.capsized {
            let n116 = (f64::from(self.speed / cd.swits[2] as f32 * 14.0)
                * (f64::from(cd.bounce) - 0.4)) as f32;
            if left && self.tilt < n116 && self.tilt >= 0.0 {
                self.tilt = (f64::from(self.tilt) + 0.4 * f64::from(dt)) as f32;
            } else if right && self.tilt > -n116 && self.tilt <= 0.0 {
                self.tilt = (f64::from(self.tilt) - 0.4 * f64::from(dt)) as f32;
            } else if f64::from(self.tilt.abs()) > 3.0 * (f64::from(cd.bounce) - 0.4) {
                let delta = (3.0 * (f64::from(cd.bounce) - 0.3)) as f32;
                if self.tilt > 0.0 {
                    self.tilt -= delta * dt;
                } else {
                    self.tilt += delta * dt;
                }
            } else {
                self.tilt = 0.0;
            }
            // Source bank terms accumulate in the followed body pose. Keep
            // their authored quantization, then integrate both angular and
            // kinematic height additions on the same clock. These are not
            // wheel impulses or geometric contact-projection distances.
            body.xy += step.legacy_increment(self.tilt as i32 as f32);
            if self.gtouch {
                body.y -= step.legacy_increment((self.tilt / 1.5) as i32 as f32);
            }
        } else if self.tilt != 0.0 {
            self.tilt = 0.0;
        }
        if self.wtouch && (n22 == 1 || n22 == 2) {
            let (scale, offset) = if n22 == 2 { (6.0, 3.0) } else { (4.0, 2.0) };
            let rock_z = (f64::from(
                rng.random() * scale * self.speed / cd.swits[2] as f32
                    - offset * self.speed / cd.swits[2] as f32,
            ) * (f64::from(cd.bounce) - 0.3)) as f32;
            let rock_x = (f64::from(
                rng.random() * scale * self.speed / cd.swits[2] as f32
                    - offset * self.speed / cd.swits[2] as f32,
            ) * (f64::from(cd.bounce) - 0.3)) as f32;
            body.zy += step.random_walk_increment(rock_z as i32 as f32);
            body.xy += step.random_walk_increment(rock_x as i32 as f32);
        }
        if self.hitmag >= cd.maxmag && !self.dest {
            let destruction_time = step.add_destruction_time(dt);
            self.cntdest = destruction_time.min(7.0) as i32;
            if destruction_time >= 8.0 {
                self.dest = true;
            }
        } else if self.cntdest == 0 {
            step.clear_destruction_time();
        }
        wall_contact
    }
}

#[cfg(all(test, feature = "legacy-oracle"))]
#[path = "contact_tests.rs"]
mod contact_tests;

fn approach(value: &mut f32, target: f32, step: f32) {
    if (*value - target).abs() > step {
        if *value < target {
            *value += step;
        } else {
            *value -= step;
        }
    } else {
        *value = target;
    }
}

// Preserve the shared-stream draw made by ContO.dust without storing particles in physics.
fn consume_dust(rng: &mut PhysicsRandom, wheel: usize, x: f32, z: f32, tilt: f32, capsized: bool) {
    let blocked = (tilt as i32 > 5 && (wheel == 0 || wheel == 2))
        || ((tilt as i32) < -5 && (wheel == 1 || wheel == 3));
    let x = x as i32;
    let z = z as i32;
    let n9 = ((libm::sqrt(f64::from(x.wrapping_mul(x).wrapping_add(z.wrapping_mul(z)))) - 40.0)
        / 160.0) as f32;
    if f64::from(n9) > 0.2 && !blocked && !capsized {
        rng.random();
    }
}

impl Mad {
    #[allow(clippy::too_many_arguments)]
    // The baseline retains the four ordered Java branches. The opt-in path
    // separates one-sided geometry, drive pressure and genuine impact response.
    // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L988
    fn wall_collision(
        &mut self,
        t: &Tracker,
        k: usize,
        positions: &mut [f32; 4],
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
        grounded: bool,
        z_axis: bool,
        wall_step: Option<(usize, &mut super::walls::WallStep)>,
    ) -> bool {
        let (angle, center, radius, speed) = if z_axis {
            (t.zy, t.z, t.radz, self.scz[k])
        } else {
            (t.xy, t.x, t.radx, self.scx[k])
        };
        if let Some((index, wall)) = wall_step {
            if !wall.project(index, t, k, positions, z_axis) {
                return false;
            }
            let sign = if angle < 0 { -1.0 } else { 1.0 };
            if sign * speed > 0.0 {
                if sign * wall.incoming(k, z_axis) > 0.0 {
                    let incoming_mean = sign * mean(if z_axis { self.scz } else { self.scx });
                    let factor =
                        self.wall_impact(t, k, body, cd, rng, grounded, z_axis, sign, speed);
                    let velocities = if z_axis { &mut self.scz } else { &mut self.scx };
                    super::walls::rebound_translation(velocities, sign, incoming_mean, factor);
                } else if z_axis {
                    self.scz[k] = 0.0;
                } else {
                    self.scx[k] = 0.0;
                }
            }
            return true;
        }
        if angle.abs() != 90 {
            return false;
        }
        let sign = if angle < 0 { -1 } else { 1 };
        let boundary = (center - sign * radius) as f32;
        let penetrated = if sign < 0 {
            positions[k] < boundary
        } else {
            positions[k] > boundary
        };
        let inward = if sign < 0 { speed < 0.0 } else { speed > 0.0 };
        let eligible = inward || radius == 287;
        if !penetrated || !eligible {
            return false;
        }
        for other in 0..4 {
            if other != k
                && (if sign < 0 {
                    positions[other] >= boundary
                } else {
                    positions[other] <= boundary
                })
            {
                positions[other] -= positions[k] - boundary;
            }
        }
        positions[k] = boundary;
        self.wall_impact(t, k, body, cd, rng, grounded, z_axis, sign as f32, speed);
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn wall_impact(
        &mut self,
        t: &Tracker,
        k: usize,
        body: &mut Body,
        cd: CarSpec,
        rng: &mut PhysicsRandom,
        grounded: bool,
        z_axis: bool,
        sign: f32,
        speed: f32,
    ) -> f32 {
        let mut n66 = ((cos(self.pxy).abs() + cos(self.pzy).abs()) / 4.0).min(0.3);
        if grounded {
            n66 = 0.0;
        }
        let n67 = ((f64::from(n66) + (f64::from(cd.bounce) - 0.2)) as f32).max(1.1);
        // Restitution and damage are collision events, not velocity rates.
        // Arm drive-speed reconciliation separately from this reflection.
        if t.skid == 5 {
            let _ = rng.random() > rng.random();
        }
        let force = -sign * (speed * n67 * t.damage as f32).abs();
        self.reg_horizontal(k, force, body, cd, rng, z_axis);
        if z_axis {
            self.scz[k] -= sign * (speed * n67).abs();
        } else {
            self.scx[k] -= sign * (speed * n67).abs();
        }
        self.skid = 2;
        n67
    }
}

// Authored trackers translated across the direction tangent to their slope
// describe the same support plane. Integer source coordinates make this exact.
fn same_support_plane(a: &Tracker, b: &Tracker) -> bool {
    a.xy == b.xy
        && a.zy == b.zy
        && a.y == b.y
        && (a.xy == 0 || a.x == b.x)
        && (a.zy == 0 || a.z == b.z)
}

/// An internal model cap can overlap the beginning of a matching support
/// surface belonging to a neighbouring model. Give the supported wheel to
/// that surface, even when the cap appears earlier in the tracker list.
/// An exposed wall or a wheel outside the neighbouring support stays solid.
fn adjoining_support_owns_wheel(
    wall: &Tracker,
    points: &[[f32; 4]; 3],
    wheel: usize,
    trackers: &[Tracker],
) -> bool {
    let point = [points[0][wheel], points[1][wheel], points[2][wheel]];
    trackers
        .iter()
        .filter(|other| support_contains(other, point))
        .any(|other| {
            trackers.iter().any(|surface| {
                support_seam_pair(wall, surface, other)
                    && support_seam_height_and_span(wall, surface, point)
            })
        })
}

/// Both finite model surfaces meet exactly and the wall volume covers their
/// common edge. Shared by the contact solver and AI's immutable navigation map.
pub(crate) fn support_seam_pair(wall: &Tracker, surface: &Tracker, other: &Tracker) -> bool {
    let Some(owner) = wall.source_object else {
        return false;
    };
    if (wall.xy.abs() == 90 && wall.zy.abs() == 90)
        || surface.source_object != Some(owner)
        || other.source_object.is_none_or(|id| id == owner)
        || surface.xy.abs() == 90
        || surface.zy.abs() == 90
        || (surface.xy == 0 && surface.zy == 0 && surface.y == 250)
        || !same_support_plane(surface, other)
    {
        return false;
    }
    let (
        center,
        radius,
        side,
        side_radius,
        tangent,
        tangent_radius,
        other_side,
        other_radius,
        other_tangent,
        other_tangent_radius,
    ) = if wall.xy.abs() == 90 {
        (
            wall.x,
            wall.radx,
            surface.x,
            surface.radx,
            surface.z,
            surface.radz,
            other.x,
            other.radx,
            other.z,
            other.radz,
        )
    } else if wall.zy.abs() == 90 {
        (
            wall.z,
            wall.radz,
            surface.z,
            surface.radz,
            surface.x,
            surface.radx,
            other.z,
            other.radz,
            other.x,
            other.radx,
        )
    } else {
        return false;
    };
    let side_min = i64::from(side) - i64::from(side_radius);
    let side_max = i64::from(side) + i64::from(side_radius);
    let other_min = i64::from(other_side) - i64::from(other_radius);
    let other_max = i64::from(other_side) + i64::from(other_radius);
    let seam = if side_max == other_min {
        side_max
    } else if side_min == other_max {
        side_min
    } else {
        return false;
    };
    (seam - i64::from(center)).abs() < i64::from(radius)
        && (i64::from(tangent) - i64::from(other_tangent)).abs()
            < i64::from(tangent_radius) + i64::from(other_tangent_radius)
}

pub(crate) fn support_contains(surface: &Tracker, point: [f32; 3]) -> bool {
    surface.xy.abs() != 90
        && surface.zy.abs() != 90
        && (surface.xy != 0 || surface.zy != 0 || surface.y != 250)
        && chassis::within_tracker(&point.map(|v| [v; 4]), 0, surface)
}

pub(crate) fn support_seam_height_and_span(
    wall: &Tracker,
    surface: &Tracker,
    point: [f32; 3],
) -> bool {
    let (coordinate, center, radius) = if wall.xy.abs() == 90 {
        (point[2], surface.z, surface.radz)
    } else {
        (point[0], surface.x, surface.radx)
    };
    (coordinate - center as f32).abs() < radius as f32
        && (point[1] - surface.y as f32).abs() < surface.rady as f32
}

fn wall_override_allowed(
    current: &Tracker,
    surface: Option<&Tracker>,
    x_velocity: f32,
    z_velocity: f32,
) -> bool {
    let same_object = surface
        .and_then(|s| s.source_object)
        .zip(current.source_object)
        .is_none_or(|(earlier, current)| earlier == current);
    let approaching = (current.xy.abs() == 90 && x_velocity * current.xy as f32 > 0.0)
        || (current.zy.abs() == 90 && z_velocity * current.zy as f32 > 0.0);
    same_object && approaching
}

fn continues_support(previous: Option<&Tracker>, current: &Tracker) -> bool {
    previous.is_some_and(|previous| {
        previous
            .source_object
            .zip(current.source_object)
            .is_some_and(|(a, b)| a != b)
            && same_support_plane(previous, current)
    })
}

fn first_containing_surface<'a>(
    points: &[[f32; 4]; 3],
    wheel: usize,
    trackers: &'a [Tracker],
) -> Option<&'a Tracker> {
    trackers.iter().find(|t| {
        t.xy.abs() != 90
            && t.zy.abs() != 90
            && (t.xy != 0 || t.zy != 0 || t.y != 250)
            && chassis::within_tracker(points, wheel, t)
    })
}

#[cfg(test)]
mod adjoining_support_tests {
    use super::*;

    fn tracker(
        x: i32,
        y: i32,
        z: i32,
        radx: i32,
        rady: i32,
        radz: i32,
        xy: i32,
        zy: i32,
        owner: usize,
    ) -> Tracker {
        Tracker {
            x,
            y,
            z,
            radx,
            rady,
            radz,
            xy,
            zy,
            skid: 0,
            damage: 1,
            notwall: false,
            source_object: Some(owner),
        }
    }

    #[test]
    fn only_a_supported_wheel_on_a_continuous_adjoining_surface_owns_the_seam() {
        let wall = tracker(875, 187, 235, 140, 70, 954, -90, 0, 0);
        let first = tracker(0, 169, -529, 980, 140, 315, 0, -14, 0);
        let second = tracker(1960, 169, -529, 980, 140, 315, 0, -14, 1);
        let at_join = [[1014.0; 4], [162.0; 4], [-446.0; 4]];
        assert!(adjoining_support_owns_wheel(
            &wall,
            &at_join,
            0,
            &[first.clone(), second.clone()]
        ));
        assert!(!adjoining_support_owns_wheel(
            &wall,
            &[[1014.0; 4], [-200.0; 4], [-446.0; 4]],
            0,
            &[first.clone(), second.clone()]
        ));
        assert!(!adjoining_support_owns_wheel(
            &wall,
            &at_join,
            0,
            std::slice::from_ref(&second)
        ));
        let mut gap = second.clone();
        gap.x += 1;
        assert!(!adjoining_support_owns_wheel(
            &wall,
            &at_join,
            0,
            &[first.clone(), gap]
        ));
        let mut different_slope = second;
        different_slope.zy = -13;
        assert!(!adjoining_support_owns_wheel(
            &wall,
            &at_join,
            0,
            &[first, different_slope]
        ));

        // The same source geometry rotated into the other horizontal axis has
        // the same ownership, without a track-specific orientation exception.
        let wall_z = tracker(235, 187, 875, 954, 70, 140, 0, -90, 0);
        let first_z = tracker(-529, 169, 0, 315, 140, 980, -14, 0, 0);
        let second_z = tracker(-529, 169, 1960, 315, 140, 980, -14, 0, 1);
        let rotated = [[-446.0; 4], [162.0; 4], [1014.0; 4]];
        assert!(adjoining_support_owns_wheel(
            &wall_z,
            &rotated,
            0,
            &[first_z, second_z]
        ));
    }
}
