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
use super::random::PhysicsRandom;
use super::trig::{cos, sin};
use crate::input::Input;
use crate::stage::DriveSurface;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarSpec {
    pub swits: [i32; 3],
    pub acelf: [f32; 3],
    pub handb: i32,
    pub airs: f32,
    pub airc: i32,
    pub turn: i32,
    pub grip: f32,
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

/// Instantaneous air-control rates, sampled before their per-update growth.
#[derive(Clone, Copy)]
struct AirControlRates {
    up: f32,
    down: f32,
    left: f32,
    right: f32,
}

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

/// The state is deliberately not split into a replacement rigid-body model.
#[derive(Clone, Debug, PartialEq)]
pub struct Mad {
    pub speed: f32,
    pub power: f32,
    pub scx: [f32; 4],
    pub scy: [f32; 4],
    pub scz: [f32; 4],
    pub pxy: f32,
    pub pzy: f32,
    pub mtouch: bool,
    pub wtouch: bool,
    pub gtouch: bool,
    pub capsized: bool,
    pub cntouch: i32,
    pub fxz: f32,
    pub txz: f32,
    pub mxz: f32,
    pub cxz: f32,
    pub skid: i32,
    pub dcnt: i32,
    /// Monotonic record of the source `xtGraphics.skid` call site.  Audio is
    /// presentation-only, but it must observe the same random wheel-slip
    /// pulse rather than infer sounds from a persistent physics counter.
    pub skid_events: u32,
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
}

fn surface_height(surfaces: &[DriveSurface], x: f32, z: f32) -> f32 {
    surfaces
        .iter()
        .filter_map(|surface| surface.height_at(x, z))
        .fold(250.0_f32, f32::min)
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
        self.advance_motion(
            control,
            body,
            cd,
            trackers,
            &[],
            rng,
            &mut MotionStep::new(
                crate::legacy_physics::Step::SOURCE,
                &mut crate::legacy_physics::Integration::default(),
            ),
        )
    }

    fn rotate_air_controls(
        &mut self,
        body: &mut Body,
        previous: AirControlRates,
        inverted: bool,
        step: &MotionStep<'_>,
    ) {
        // Mad.drive: air-control pitch/yaw/roll immediately after comp growth.
        // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409
        let previous_pitch = previous.down - previous.up;
        let pitch = self.dcomp - self.ucomp;
        self.pzy += step.control_angle(previous_pitch * cos(self.pxy), pitch * cos(self.pxy));
        let previous_yaw = previous_pitch * sin(self.pxy);
        let yaw = pitch * sin(self.pxy);
        body.xz += if inverted {
            step.control_angle(previous_yaw, yaw)
        } else {
            step.control_angle(-previous_yaw, -yaw)
        };
        self.pxy += step.control_angle(previous.right - previous.left, self.rcomp - self.lcomp);
    }

    // Original branch ordering and formulas; adaptation supplies units/cadence.
    pub(crate) fn advance_motion(
        &mut self,
        control: Input,
        body: &mut Body,
        cd: CarSpec,
        trackers: &[Tracker],
        surfaces: &[DriveSurface],
        rng: &mut PhysicsRandom,
        step: &mut MotionStep<'_>,
    ) -> bool {
        let dt = step.scale();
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
            if !self.wtouch {
                // A held handbrake can carry from the ground into a jump. The
                // ground skid latch must not require a release/re-press before
                // airborne controls become active.
                self.pushed = false;
                if self.loop_state == 0 {
                    self.loop_state = 1;
                }
            } else if !self.pushed && self.gtouch {
                self.pushed = true;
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
            let mut previous_controls = AirControlRates {
                up: self.ucomp,
                down: self.dcomp,
                left: self.lcomp,
                right: self.rcomp,
            };
            if self.loop_state == 2 {
                if up {
                    if self.ucomp == 0.0 {
                        self.ucomp = (10.0 + (self.scy[0] + 50.0) / 20.0).clamp(5.0, 10.0);
                        self.ucomp *= cd.airs;
                        previous_controls.up = self.ucomp;
                    }
                    if self.ucomp < 20.0 {
                        self.ucomp += ((0.5 * f64::from(cd.airs)) as f32) * dt;
                    }
                    n4 = -(cd.airc as f32) * sin(body.xz) * n2 as f32;
                    n5 = cd.airc as f32 * cos(body.xz) * n2 as f32;
                } else if self.ucomp != 0.0 && self.ucomp > -2.0 {
                    self.ucomp -= ((0.5 * f64::from(cd.airs)) as f32) * dt;
                }
                if down {
                    if self.dcomp == 0.0 {
                        self.dcomp = (10.0 + (self.scy[0] + 50.0) / 20.0).clamp(5.0, 10.0);
                        self.dcomp *= cd.airs;
                        previous_controls.down = self.dcomp;
                    }
                    if self.dcomp < 20.0 {
                        self.dcomp += ((0.5 * f64::from(cd.airs)) as f32) * dt;
                    }
                    n6 = -(cd.airc as f32);
                } else if self.dcomp != 0.0 && self.ucomp > -2.0 {
                    // The source checks ucomp here, even though it updates dcomp.
                    self.dcomp -= ((0.5 * f64::from(cd.airs)) as f32) * dt;
                }
                if left {
                    if self.lcomp == 0.0 {
                        self.lcomp = 5.0;
                        previous_controls.left = self.lcomp;
                    }
                    if self.lcomp < 20.0 {
                        self.lcomp += (2.0 * cd.airs) * dt;
                    }
                    n4 = -(cd.airc as f32) * cos(body.xz) * n as f32;
                    n5 = -(cd.airc as f32) * sin(body.xz) * n as f32;
                } else if self.lcomp > 0.0 {
                    self.lcomp -= (2.0 * cd.airs) * dt;
                }
                if right {
                    if self.rcomp == 0.0 {
                        self.rcomp = 5.0;
                        previous_controls.right = self.rcomp;
                    }
                    if self.rcomp < 20.0 {
                        self.rcomp += (2.0 * cd.airs) * dt;
                    }
                    n4 = cd.airc as f32 * cos(body.xz) * n as f32;
                    n5 = cd.airc as f32 * sin(body.xz) * n as f32;
                } else if self.rcomp > 0.0 {
                    self.rcomp -= (2.0 * cd.airs) * dt;
                }
                self.rotate_air_controls(body, previous_controls, zyinv, step);
            } else {
                self.accelerate_scaled(control, cd, dt);
                if self.loop_state == -1 && body.y < 100.0 {
                    // Preserve the per-control release latch from Mad.drive.
                    for (pressed, latch, comp, previous) in [
                        (
                            left,
                            &mut self.pl,
                            &mut self.lcomp,
                            &mut previous_controls.left,
                        ),
                        (
                            right,
                            &mut self.pr,
                            &mut self.rcomp,
                            &mut previous_controls.right,
                        ),
                        (up, &mut self.pu, &mut self.ucomp, &mut previous_controls.up),
                        (
                            down,
                            &mut self.pd,
                            &mut self.dcomp,
                            &mut previous_controls.down,
                        ),
                    ] {
                        if pressed {
                            if !*latch {
                                if *comp == 0.0 {
                                    *comp = 5.0 * cd.airs;
                                    *previous = *comp;
                                }
                                if *comp < 20.0 {
                                    *comp += (2.0 * cd.airs) * dt;
                                }
                            }
                        } else {
                            if *comp > 0.0 {
                                *comp -= (2.0 * cd.airs) * dt;
                            }
                            *latch = false;
                        }
                    }
                    self.rotate_air_controls(body, previous_controls, zyinv, step);
                }
            }
        }
        // Wheel steering is an authored rate, expressed by Java as degrees per
        // reference update. Keep fractional steering at arbitrary configured rates.
        body.wxz = step.steering(body.wxz, cd.turn, self.speed, left, right);
        let mut n12 = (3600.0 / (self.speed * self.speed)).max(5.0);
        if self.speed < 0.0 {
            n12 = -n12;
        }
        if self.wtouch {
            if !self.capsized {
                // Java i32 multiplication wraps at low speeds; widened denominator has
                // the same quotient (zero) for the bounded steering numerator.
                self.fxz = if handb {
                    body.wxz / n12
                } else {
                    body.wxz / (n12 * 3.0)
                };
                body.xz += step.angle(body.wxz / n12);
            }
            self.wtouch = false;
            self.gtouch = false;
        } else {
            body.xz += step.angle(self.fxz);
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
                self.cxz += step.angle((self.mxz - self.cxz) / 4.0);
            } else {
                self.cxz += step.angle(if self.cxz > self.mxz { -10.0 } else { 10.0 });
            }
        }
        let (mut x, mut y, mut z) = ([0.0; 4], [0.0; 4], [0.0; 4]);
        let vertical_velocity_before_gravity = self.scy;
        for k in 0..4 {
            x[k] = body.geometry.keyx[k] as f32 + body.x;
            y[k] = grat as f32 + body.y;
            z[k] = body.z + body.geometry.keyz[k] as f32;
            self.scy[k] += 7.0 * dt;
        }
        rot(&mut x, &mut y, body.x, body.y, self.pxy);
        rot(&mut y, &mut z, body.y, body.z, self.pzy);
        rot(&mut x, &mut z, body.x, body.z, body.xz);
        let passive_position =
            reconstructed_position(body, grat, self.pxy, self.pzy, zyinv, &x, &y, &z);
        let pose_drift = [
            passive_position[0] - body.x,
            passive_position[1] - body.y,
            passive_position[2] - body.z,
        ];
        let n15 = mean(self.scx) as i32;
        let n16 = mean(self.scz) as i32;
        for k in 0..4 {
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
            // This is the exact continuous extension of Java's
            // `scy += 7; y += scy` recurrence. The half-step offset preserves
            // both the source-rate displacement and partition independence.
            y[k] += vertical_velocity_before_gravity[k].midpoint(self.scy[k]) * dt + 3.5 * dt;
            x[k] += mean(self.scx) * dt;
            z[k] += mean(self.scz) * dt;
        }
        let mut n22 = 1;
        for t in trackers {
            if t.zy.abs() != 90
                && t.xy.abs() != 90
                && (body.x - t.x as f32).abs() < t.radx as f32
                && (body.z - t.z as f32).abs() < t.radz as f32
            {
                n22 = t.skid;
            }
        }
        let mut b3 = false;
        if self.mtouch {
            let heading_rate = step.heading_change(self.txz, body.xz).abs() / dt;
            let mut n25 = cd.grip - heading_rate * self.speed / 250.0;
            if handb {
                n25 -= heading_rate * 4.0;
            }
            if n25 < cd.grip {
                if self.skid != 2 {
                    self.skid = 1;
                }
                self.speed = if step.is_source_step() {
                    // Preserve Java's operation order at the authored rate.
                    self.speed - self.speed / 100.0
                } else {
                    (f64::from(self.speed) * libm::pow(0.99, f64::from(dt))) as f32
                };
            } else if self.skid == 1 {
                self.skid = 2;
            }
            if n22 == 1 {
                n25 = (f64::from(n25) * 0.75) as f32;
            }
            if n22 == 2 {
                n25 = (f64::from(n25) * 0.55) as f32;
            }
            let mut n26 = -(self.speed * sin(body.xz) * cos(self.pzy));
            let mut n27 = self.speed * cos(body.xz) * cos(self.pzy);
            let mut n28 = -(self.speed * sin(self.pzy));
            if self.capsized || self.dest {
                n26 = 0.0;
                n27 = 0.0;
                n28 = 0.0;
                n25 = cd.grip / 5.0;
                if self.speed > 0.0 {
                    self.speed -= 2.0 * dt;
                } else {
                    self.speed += 2.0 * dt;
                }
            }
            if self.speed.abs() > 0.5 * dt {
                if self.speed > 0.0 {
                    self.speed -= 0.5 * dt;
                } else {
                    self.speed += 0.5 * dt;
                }
            } else {
                self.speed = 0.0;
            }
            if n25 < 1.0 {
                n25 = 1.0;
            }
            for k in 0..4 {
                approach(&mut self.scx[k], n26, n25 * dt);
                approach(&mut self.scz[k], n27, n25 * dt);
                approach(&mut self.scy[k], n28, n25 * dt);
                if n25 < cd.grip {
                    self.dcnt = step.skid_counter((self.txz - body.xz).abs() > f32::EPSILON);
                    if self.dcnt as f32 > 40.0 * n25 / cd.grip || self.capsized {
                        if step.random_above(rng, 0.65) {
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
                        if n22 == 1 && step.random_above(rng, 0.8) {
                            consume_dust(
                                rng,
                                k,
                                self.scx[k],
                                self.scz[k],
                                self.tilt,
                                self.capsized && self.mtouch,
                            );
                        }
                        if (n22 == 2 || n22 == 3) && step.random_above(rng, 0.6) {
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
                if n22 == 3 || n22 == 4 {
                    let wheel = (rng.random() * 4.0) as usize;
                    let scale = if n22 == 3 { -100.0 } else { -150.0 };
                    let target =
                        (f64::from(scale * rng.random() * (self.speed / cd.swits[2] as f32))
                            * (f64::from(cd.bounce) - 0.3)) as f32;
                    self.scy[wheel] += (target - self.scy[wheel]) * dt;
                }
            }
            self.txz = body.xz;
            step.retain_heading(body.xz);
            let mut n29 = self.scx.iter().copied().sum::<f32>();
            let mut n30 = self.scz.iter().copied().sum::<f32>();
            let n39 = if n29 > 0.0 { -1.0 } else { 1.0 };
            let horizontal = libm::sqrt(f64::from(n29 * n29 + n30 * n30));
            self.mxz = if horizontal == 0.0 {
                // Java narrows this NaN angle to zero. Keep the same stable
                // no-motion heading without introducing NaN into live state.
                0.0
            } else {
                let cosine = (f64::from(n30) / horizontal).clamp(-1.0, 1.0);
                (libm::acos(cosine) / 0.017_453_292_519_943_295 * n39) as f32
            };
            if self.skid == 2 {
                if !self.capsized {
                    n29 /= 4.0;
                    n30 /= 4.0;
                    self.speed = libm::sqrt(f64::from(n29 * n29 + n30 * n30)) as f32
                        * cos(self.mxz - body.xz);
                    if b {
                        self.speed = -self.speed;
                    }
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
        } else if self.skid != 2 {
            self.skid = 2;
        }
        let mut ground_count = 0;
        for k in 0..4 {
            let ground = surface_height(surfaces, x[k], z[k]);
            if touches_horizontal_surface(y[k], ground, self.scy[k]) {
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
                let n45 = ((sin(self.pxy).abs() + sin(self.pzy).abs()) / 3.0).min(0.4);
                let n46 = (n45 + cd.bounce).max(1.1);
                self.regy(k, (self.scy[k] * n46).abs(), body, cd, rng);
                if self.scy[k] > 0.0 {
                    self.scy[k] -= (self.scy[k] * n46).abs();
                }
            }
        }
        // Original slope transforms. Tracker order is part of the simulation contract.
        let mut slope_count = 0;
        let mut handled = [false; 4];
        let mut wall_hit = false;
        let mut wall_contact = false;
        for t in trackers {
            let mut n54 = 0;
            let mut n55 = 0;
            for k in 0..4 {
                if !handled[k]
                    && x[k] > (t.x - t.radx) as f32
                    && x[k] < (t.x + t.radx) as f32
                    && z[k] > (t.z - t.radz) as f32
                    && z[k] < (t.z + t.radz) as f32
                    && y[k] > (t.y - t.rady) as f32
                    && y[k] < (t.y + t.rady) as f32
                {
                    if t.xy == 0
                        && t.zy == 0
                        && t.y != 250
                        && touches_horizontal_surface(y[k], t.y as f32, self.scy[k])
                    {
                        handled[k] = true;
                        n55 += 1;
                        self.wtouch = true;
                        self.gtouch = true;
                        y[k] = t.y as f32;
                        let n59 = ((sin(self.pxy).abs() + sin(self.pzy).abs()) / 3.0).min(0.4);
                        let n60 = (n59 + cd.bounce).max(1.1);
                        self.regy(k, (self.scy[k] * n60).abs(), body, cd, rng);
                        if self.scy[k] > 0.0 {
                            self.scy[k] -= (self.scy[k] * n60).abs();
                        }
                    }
                    if self.wall_collision(t, k, &mut z, body, cd, rng, b3, true, step) {
                        handled[k] = true;
                        wall_hit = true;
                        wall_contact |= !t.notwall;
                    }
                    if self.wall_collision(t, k, &mut x, body, cd, rng, b3, false, step) {
                        handled[k] = true;
                        wall_hit = true;
                        wall_contact |= !t.notwall;
                    }
                    if t.zy != 0 && t.zy.abs() != 90 {
                        handled[k] = true;
                        let angle = (90 + t.zy) as f32;
                        let divisor = (1.0 + (50 - t.zy.abs()) as f32 / 30.0).max(1.0);
                        let n92 = t.y as f32
                            + ((y[k] - t.y as f32) * cos(angle) - (z[k] - t.z as f32) * sin(angle));
                        let mut n93 = t.z as f32
                            + ((y[k] - t.y as f32) * sin(angle) + (z[k] - t.z as f32) * cos(angle));
                        if n93 > t.z as f32 && n93 < (t.z + 200) as f32 {
                            self.scy[k] -= (n93 - t.z as f32) / divisor;
                            n93 = t.z as f32;
                        }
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
                        let angle = (90 + t.xy) as f32;
                        let divisor = (1.0 + (50 - t.xy.abs()) as f32 / 30.0).max(1.0);
                        let n97 = t.y as f32
                            + ((y[k] - t.y as f32) * cos(angle) - (x[k] - t.x as f32) * sin(angle));
                        let mut n98 = t.x as f32
                            + ((y[k] - t.y as f32) * sin(angle) + (x[k] - t.x as f32) * cos(angle));
                        if n98 > t.x as f32 && n98 < (t.x + 200) as f32 {
                            self.scy[k] -= (n98 - t.x as f32) / divisor;
                            n98 = t.x as f32;
                        }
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
        let pitch_a = wheel_angle(
            self.scy[2],
            self.scy[0],
            &x,
            &y,
            &z,
            0,
            2,
            body.geometry.keyz,
        );
        let pitch_b = wheel_angle(
            self.scy[3],
            self.scy[1],
            &x,
            &y,
            &z,
            1,
            3,
            body.geometry.keyz,
        );
        let roll_a = wheel_angle(
            self.scy[1],
            self.scy[0],
            &x,
            &y,
            &z,
            0,
            1,
            body.geometry.keyx,
        );
        let roll_b = wheel_angle(
            self.scy[3],
            self.scy[2],
            &x,
            &y,
            &z,
            2,
            3,
            body.geometry.keyx,
        );
        let pitch = if pitch_b.abs() > pitch_a.abs() {
            pitch_b
        } else {
            pitch_a
        };
        let roll = if roll_b.abs() > roll_a.abs() {
            roll_b
        } else {
            roll_a
        };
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
        body.xz += step.angle(
            self.forca
                * (self.scz[0] * self.nmlt as f32 - self.scz[1] * self.pmlt as f32
                    + self.scz[2] * self.pmlt as f32
                    - self.scz[3] * self.nmlt as f32
                    + self.scx[0] * self.pmlt as f32
                    + self.scx[1] * self.nmlt as f32
                    - self.scx[2] * self.nmlt as f32
                    - self.scx[3] * self.pmlt as f32),
        );
        // Wheel alignment is a supported response, not airborne torque.
        let (pitch, roll) = if ground_count != 0 || slope_count != 0 || wall_contact {
            (step.angle(pitch), step.angle(roll))
        } else {
            (0.0, 0.0)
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
        if ground_count == 4 {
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
            self.cntouch = step.ground_contact_time() as i32;
            if step.ground_contact_time() > 10.0 {
                self.mtouch = true;
            }
        } else {
            self.cntouch = 0;
            step.clear_ground_contact_time();
        }
        let position = reconstructed_position(body, grat, self.pxy, self.pzy, zyinv, &x, &y, &z);
        // The source reconstruction produces a small per-update translation
        // from the model's off-center wheel anchors even without velocity or
        // contact. It is an authored motion rate, unlike the contact projection
        // already contained in `position`.
        body.x = position[0] - pose_drift[0] * (1.0 - dt) + n4 * dt;
        body.y = position[1] - pose_drift[1] * (1.0 - dt) + n6 * dt;
        body.z = position[2] - pose_drift[2] * (1.0 - dt) + n5 * dt;
        if !step.is_source_step() && ground_count != 0 && !self.mtouch {
            let penetration = rigid_wheel_points(body, grat, self.pxy, self.pzy)
                .into_iter()
                .map(|[x, y, z]| y - surface_height(surfaces, x, z))
                .fold(0.0_f32, f32::max);
            body.y -= penetration.max(0.0);
        }
        if self.speed.abs() > 10.0 || !self.mtouch {
            for (physical, visual) in [(self.pxy, &mut body.xy), (self.pzy, &mut body.zy)] {
                if (physical - *visual).abs() >= 4.0 {
                    let correction =
                        (2.0 + (physical - *visual).abs() / 2.0) * (physical - *visual).signum();
                    *visual += step.angle(correction);
                } else {
                    *visual = physical;
                }
            }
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
            // This visual roll is a rate, not a discrete legacy event. Retain
            // its fractional angle at arbitrary fixed rates just like the
            // chassis alignment above.
            body.xy += step.angle(self.tilt);
            if self.gtouch {
                // This source correction is per original update. Applying it
                // unscaled after every modern fixed tick drove cars into the
                // ground at high rates.
                body.y -= self.tilt / 1.5 * dt;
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
            body.zy += rock_z * dt;
            body.xy += rock_x * dt;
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

    // Java Mad.drive stunt bookkeeping: https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1703
    pub(crate) fn stunts(
        &mut self,
        body: &mut Body,
        cd: CarSpec,
        wall_contact: bool,
        dt: f32,
        integration: &mut crate::legacy_physics::Integration,
    ) {
        if !self.mtouch {
            if self.trcnt != 1 {
                self.trcnt = 1;
                self.lxz = body.xz;
                integration.stunt_landing_time = 0.0;
            }
            if self.loop_state == 2 || self.loop_state == -1 {
                self.travxy += (self.rcomp - self.lcomp) * dt;
                if self.travxy.abs() > 135.0 {
                    self.rtab = true;
                }
                self.travzy += (self.ucomp - self.dcomp) * dt;
                if self.travzy > 135.0 {
                    self.ftab = true;
                }
                if self.travzy < -135.0 {
                    self.btab = true;
                }
            }
            if self.lxz != body.xz {
                self.travxz += self.lxz - body.xz;
                self.lxz = body.xz;
            }
            if integration.stunt_surface_time < 10.0 {
                if wall_contact {
                    self.surfer = true;
                }
                integration.stunt_surface_time += dt;
                self.srfcnt = integration.stunt_surface_time.min(10.0) as i32;
            }
            integration.stunt_landing_time = 0.0;
        } else if !self.dest {
            if !self.capsized {
                if self.capcnt != 0 {
                    self.capcnt = 0;
                    integration.capsized_time = 0.0;
                }
                if self.gtouch && self.trcnt != 0 {
                    let previous_landing_phase = self.trcnt;
                    integration.stunt_landing_time += dt;
                    self.trcnt = (1 + integration.stunt_landing_time as i32).min(10);
                    if integration.stunt_landing_time >= 9.0 && previous_landing_phase < 10 {
                        let mut powerup = 0.0;
                        if self.travxy.abs() > 90.0 {
                            powerup += self.travxy.abs() / 24.0;
                        } else if self.rtab {
                            powerup += 30.0;
                        }
                        if self.travzy.abs() > 90.0 {
                            powerup += self.travzy.abs() / 18.0;
                        } else {
                            if self.ftab {
                                powerup += 40.0;
                            }
                            if self.btab {
                                powerup += 40.0;
                            }
                        }
                        if self.travxz.abs() > 90.0 {
                            powerup += self.travxz.abs() / 18.0;
                        }
                        if self.surfer {
                            powerup += 30.0;
                        }
                        self.power += powerup;
                        if self.power > 98.0 {
                            self.power = 98.0;
                            self.xtpower = if powerup > 150.0 { 200 } else { 100 };
                            integration.power_boost_remainder = 0.0;
                        }
                    }
                    if integration.stunt_landing_time >= 10.0 {
                        self.reset_stunt(integration);
                    }
                }
            } else {
                if self.trcnt != 0 {
                    self.reset_stunt(integration);
                }
                // `capcnt` is the legacy integer display/state field. At a
                // higher fixed rate its fractional elapsed time can still
                // truncate to zero, so use the integration clock to tell a
                // newly capsized car from one already waiting to self-right.
                if integration.capsized_time == 0.0 {
                    if (0..4).all(|k| self.scz[k].abs() < 70.0 && self.scx[k].abs() < 70.0) {
                        self.capcnt = 1;
                        integration.capsized_time = dt;
                    }
                } else {
                    integration.capsized_time += dt;
                    self.capcnt = integration.capsized_time as i32;
                    if integration.capsized_time >= 30.0 {
                        self.speed = 0.0;
                        body.y += cd.flipy as f32;
                        self.pxy += 180.0;
                        body.xy += 180.0;
                        self.capcnt = 0;
                        integration.capsized_time = 0.0;
                    }
                }
            }
            if self.trcnt == 0 && self.speed != 0.0 {
                if self.xtpower == 0 {
                    if self.power > 0.0 {
                        if dt == 1.0 {
                            self.power -=
                                self.power * self.power * self.power / cd.powerloss as f32;
                        } else {
                            // Continuous solution of dp/dt = -p^3 / powerloss.
                            // Euler-applying the Java decrement at each configured
                            // tick made power loss depend on tick size.
                            let denominator = libm::sqrt(f64::from(
                                1.0 + 2.0 * self.power * self.power * dt / cd.powerloss as f32,
                            )) as f32;
                            self.power /= denominator;
                        }
                    } else {
                        self.power = 0.0;
                    }
                } else {
                    let elapsed = integration.power_boost_remainder + dt;
                    let whole = elapsed as i32;
                    self.xtpower = (self.xtpower - whole).max(0);
                    integration.power_boost_remainder = if self.xtpower == 0 {
                        0.0
                    } else {
                        elapsed - whole as f32
                    };
                }
            }
        }
    }
    fn reset_stunt(&mut self, integration: &mut crate::legacy_physics::Integration) {
        self.travxy = 0.0;
        self.travzy = 0.0;
        self.travxz = 0.0;
        self.ftab = false;
        self.rtab = false;
        self.btab = false;
        self.trcnt = 0;
        self.srfcnt = 0;
        self.surfer = false;
        integration.stunt_surface_time = 0.0;
        integration.stunt_landing_time = 0.0;
    }
}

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

fn reconstructed_position(
    body: &Body,
    grat: i32,
    roll: f32,
    pitch: f32,
    zyinv: bool,
    x: &[f32; 4],
    y: &[f32; 4],
    z: &[f32; 4],
) -> [f32; 3] {
    let reconstructed_y = mean(*y) - grat as f32 * cos(pitch) * cos(roll);
    let n115 = if zyinv { -1 } else { 1 };
    let mut xs = [0.0; 4];
    let mut zs = [0.0; 4];
    for k in 0..4 {
        xs[k] = body.geometry.keyx[k] as f32 * cos(body.xz);
        zs[k] = (n115 * body.geometry.keyz[k]) as f32 * sin(body.xz);
    }
    let bx =
        x[0] - xs[0] + zs[0] + x[1] - xs[1] + zs[1] + x[2] - xs[2] + zs[2] + x[3] - xs[3] + zs[3];
    let reconstructed_x =
        bx / 4.0 + grat as f32 * sin(roll) * cos(body.xz) - grat as f32 * sin(pitch) * sin(body.xz);
    for k in 0..4 {
        xs[k] = (n115 * body.geometry.keyz[k]) as f32 * cos(body.xz);
        zs[k] = body.geometry.keyx[k] as f32 * sin(body.xz);
    }
    let bz =
        z[0] - xs[0] - zs[0] + z[1] - xs[1] - zs[1] + z[2] - xs[2] - zs[2] + z[3] - xs[3] - zs[3];
    let reconstructed_z =
        bz / 4.0 + grat as f32 * sin(roll) * sin(body.xz) - grat as f32 * sin(pitch) * cos(body.xz);
    [reconstructed_x, reconstructed_y, reconstructed_z]
}

/// Use the source's five-unit skin to acquire approaching contact, while
/// allowing separating wheels to leave it at any configured timestep.
fn touches_horizontal_surface(position: f32, surface: f32, velocity: f32) -> bool {
    let contact_edge = surface - 5.0;
    position > surface || (position > contact_edge && velocity >= 0.0)
}

fn rigid_wheel_points(body: &Body, grat: i32, roll: f32, pitch: f32) -> [[f32; 3]; 4] {
    std::array::from_fn(|wheel| {
        let local_x = body.geometry.keyx[wheel] as f32;
        let local_z = body.geometry.keyz[wheel] as f32;
        let rolled_x = local_x * cos(roll) - grat as f32 * sin(roll);
        let rolled_y = local_x * sin(roll) + grat as f32 * cos(roll);
        let pitched_y = rolled_y * cos(pitch) - local_z * sin(pitch);
        let pitched_z = rolled_y * sin(pitch) + local_z * cos(pitch);
        [
            body.x + rolled_x * cos(body.xz) - pitched_z * sin(body.xz),
            body.y + pitched_y,
            body.z + rolled_x * sin(body.xz) + pitched_z * cos(body.xz),
        ]
    })
}

#[must_use]
pub fn mean(a: [f32; 4]) -> f32 {
    (a[0] + a[1] + a[2] + a[3]) / 4.0
}

pub(super) fn rot(a: &mut [f32; 4], b: &mut [f32; 4], x: f32, y: f32, angle: f32) {
    if angle != 0.0 {
        for k in 0..4 {
            let n5 = a[k];
            let n6 = b[k];
            a[k] = x + ((n5 - x) * cos(angle) - (n6 - y) * sin(angle));
            b[k] = y + ((n5 - x) * sin(angle) + (n6 - y) * cos(angle));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn wheel_angle(
    a: f32,
    b: f32,
    x: &[f32; 4],
    y: &[f32; 4],
    z: &[f32; 4],
    i: usize,
    j: usize,
    key: [i32; 4],
) -> f32 {
    if a == b {
        return 0.0;
    }
    let sign = if a < b { -1 } else { 1 };
    let dx = x[i] - x[j];
    let dy = y[i] - y[j];
    let dz = z[i] - z[j];
    let ratio =
        libm::sqrt(f64::from(dz * dz + dy * dy + dx * dx)) / f64::from(key[i].abs() + key[j].abs());
    if ratio >= 0.9998 {
        sign as f32
    } else {
        (libm::acos(ratio) / 0.017_453_292_519_943_295 * f64::from(sign)) as f32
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
        step: &mut MotionStep<'_>,
    ) -> bool {
        let (angle, center, radius, speed) = if z_axis {
            (t.zy, t.z, t.radz, self.scz[k])
        } else {
            (t.xy, t.x, t.radx, self.scx[k])
        };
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
        if !penetrated || (!inward && radius != 287) {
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
        // Motion below one source update's maximum acceleration could not
        // leave and re-enter this contact in Java. Treat it as continuing
        // resting contact instead of manufacturing a higher-rate impact.
        let drive_step = cd.acelf.into_iter().fold(0.0_f32, f32::max);
        let impact = step.is_source_step() || speed.abs() > drive_step;
        let mut n66 = ((cos(self.pxy).abs() + cos(self.pzy).abs()) / 4.0).min(0.3);
        if grounded {
            n66 = 0.0;
        }
        let n67 = ((f64::from(n66) + (f64::from(cd.bounce) - 0.2)) as f32).max(1.1);
        if impact {
            if t.skid == 5 {
                let _ = rng.random() > rng.random();
            }
            let force = -(sign as f32) * (speed * n67 * t.damage as f32).abs();
            self.reg_horizontal(k, force, body, cd, rng, z_axis);
            if step.is_source_step() {
                if z_axis {
                    self.scz[k] -= sign as f32 * (speed * n67).abs();
                } else {
                    self.scx[k] -= sign as f32 * (speed * n67).abs();
                }
            } else {
                // Resolve the rigid chassis's complete inward normal velocity.
                // Otherwise its trailing wheel points manufacture additional
                // impacts that the coarser source update observes together.
                let velocities = if z_axis { &mut self.scz } else { &mut self.scx };
                for velocity in velocities {
                    let inward = if sign < 0 {
                        *velocity < 0.0
                    } else {
                        *velocity > 0.0
                    };
                    if inward {
                        *velocity -= sign as f32 * (*velocity * n67).abs();
                    }
                }
            }
            self.skid = 2;
        } else if inward {
            if z_axis {
                self.scz[k] = 0.0;
            } else {
                self.scx[k] = 0.0;
            }
        }
        true
    }
}
