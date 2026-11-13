// Independent test-only support geometry and first-rebound observations.
use nfm_sim::race::CarSnapshot;

pub fn support_points(car: &CarSnapshot, roof: i32) -> [[f64; 3]; 4] {
    let (sr, cr) = f64::from(car.physics.pxy).to_radians().sin_cos();
    let (sp, cp) = f64::from(car.physics.pzy).to_radians().sin_cos();
    let (sh, ch) = f64::from(car.body.xz).to_radians().sin_cos();
    let height = if car.physics.capsized {
        roof + car.physics.squash
    } else {
        car.body.geometry.grat
    };
    std::array::from_fn(|k| {
        let x = f64::from(car.body.geometry.keyx[k]);
        let z = f64::from(car.body.geometry.keyz[k]);
        let rx = x * cr - f64::from(height) * sr;
        let ry = x * sr + f64::from(height) * cr;
        let y = ry * cp - z * sp;
        let rz = ry * sp + z * cp;
        [
            f64::from(car.body.x) + rx * ch - rz * sh,
            f64::from(car.body.y) + y,
            f64::from(car.body.z) + rx * sh + rz * ch,
        ]
    })
}
#[allow(
    dead_code,
    reason = "Some integration harnesses use full points instead of the height-only view"
)]
pub fn support_heights(car: &CarSnapshot, roof: i32) -> [f64; 4] {
    support_points(car, roof).map(|p| p[1])
}

#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub xy: f64,
    pub zy: f64,
    pub radx: f64,
    pub radz: f64,
    pub rady: f64,
}
impl Plane {
    pub fn normal_clearance(self, p: [f64; 3]) -> f64 {
        let a = self.xy.to_radians().tan();
        let b = self.zy.to_radians().tan();
        (self.y + (p[0] - self.x) * a + (p[2] - self.z) * b - p[1]) / (1.0 + a * a + b * b).sqrt()
    }
    pub fn contains(self, p: [f64; 3]) -> bool {
        (p[0] - self.x).abs() < self.radx && (p[2] - self.z).abs() < self.radz
    }
}

#[derive(Clone)]
pub struct Sample {
    pub physical: [f64; 2],
    pub visual: [f64; 2],
    pub vy: [f64; 4],
    pub contact: bool,
    pub full: bool,
    pub points: [[f64; 3]; 4],
    pub up: f64,
}
impl Sample {
    pub fn new(car: &CarSnapshot, roof: i32) -> Self {
        Self {
            physical: [f64::from(car.physics.pxy), f64::from(car.physics.pzy)],
            visual: [f64::from(car.body.xy), f64::from(car.body.zy)],
            vy: car.physics.scy.map(f64::from),
            contact: car.physics.wtouch,
            full: car.physics.mtouch,
            points: support_points(car, roof),
            up: f64::from(car.physics.pxy).to_radians().cos()
                * f64::from(car.physics.pzy).to_radians().cos(),
        }
    }
    pub fn outgoing(&self) -> u8 {
        self.vy
            .iter()
            .enumerate()
            .fold(0, |mask, (i, v)| mask | if *v < 0.0 { 1 << i } else { 0 })
    }
    pub fn finite(&self) -> bool {
        self.physical
            .iter()
            .chain(&self.visual)
            .chain(&self.vy)
            .chain(self.points.iter().flatten())
            .all(|v| v.is_finite())
    }
}
fn delta(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

#[derive(Clone, Debug)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent observed outcomes, not mutually exclusive state variants"
)]
pub struct Metrics {
    pub first: Option<u32>,
    pub first_pose: [f64; 2],
    pub first_mask: u8,
    pub incoming: f64,
    pub all_up_pose: Option<[f64; 2]>,
    pub upward: f64,
    pub clearance: f64,
    pub travel: [f64; 2],
    pub visual_travel: [f64; 2],
    pub departed: bool,
    pub returned: bool,
    pub penetration: f64,
    pub recovery: Option<u32>,
    pub runs: u32,
    pub final_up: f64,
    pub final_contact: bool,
    pub max_step: [f64; 2],
    pub exited: bool,
    pub finite: bool,
    seen: u8,
    stable: u32,
}
impl Default for Metrics {
    fn default() -> Self {
        Self {
            first: None,
            first_pose: [0.0; 2],
            first_mask: 0,
            incoming: 0.0,
            all_up_pose: None,
            upward: 0.0,
            clearance: 0.0,
            travel: [0.0; 2],
            visual_travel: [0.0; 2],
            departed: false,
            returned: false,
            penetration: 0.0,
            recovery: None,
            runs: 0,
            final_up: 0.0,
            final_contact: false,
            max_step: [0.0; 2],
            exited: false,
            finite: true,
            seen: 0,
            stable: 0,
        }
    }
}
impl Metrics {
    pub fn observe(
        &mut self,
        before: &Sample,
        after: &Sample,
        tick: u32,
        hz: f64,
        plane: Plane,
        support: &[Plane],
    ) {
        self.finite &= after.finite();
        if !self.finite {
            return;
        }
        self.final_up = after.up;
        self.final_contact = after.contact;
        if after.contact && !before.contact {
            self.runs += 1;
        }
        for p in after.points {
            let mut clearance = 250.0 - p[1];
            for surface in support {
                if surface.contains(p) && (p[1] - surface.y).abs() < surface.rady {
                    clearance = clearance.min(surface.normal_clearance(p));
                }
            }
            self.penetration = self.penetration.max(-clearance);
        }
        for axis in 0..2 {
            self.max_step[axis] =
                self.max_step[axis].max(delta(before.physical[axis], after.physical[axis]).abs());
        }
        if self.first.is_none() && after.contact {
            self.first = Some(tick);
            self.first_pose = before.physical;
            self.first_mask = after.outgoing();
            self.incoming = before.vy.into_iter().sum::<f64>() / 4.0 + 7.0 * (1100.0 / 53.0) / hz;
        }
        let Some(first) = self.first else {
            return;
        };
        self.exited |= after.points.into_iter().any(|p| !plane.contains(p));
        if after.up > 0.95 && after.full {
            self.stable += 1;
        } else {
            self.stable = 0;
        }
        if self.recovery.is_none() && f64::from(self.stable) >= (hz / 4.0).ceil() {
            self.recovery = Some(tick - first);
        }
        if self.returned {
            return;
        }
        for axis in 0..2 {
            self.travel[axis] += delta(before.physical[axis], after.physical[axis]).abs();
            self.visual_travel[axis] += delta(before.visual[axis], after.visual[axis]).abs();
        }
        let clearance = after
            .points
            .into_iter()
            .map(|p| plane.normal_clearance(p))
            .fold(f64::INFINITY, f64::min);
        self.clearance = self.clearance.max(clearance);
        let all_before = self.seen == 15;
        self.seen |= after.outgoing();
        if !all_before && self.seen == 15 {
            self.all_up_pose = Some(before.physical);
            self.upward = -after.vy.into_iter().sum::<f64>() / 4.0;
        }
        if self.departed && after.contact {
            self.returned = true;
        }
        self.departed |= self.seen == 15 && !after.contact;
    }
    pub fn fields(&self) -> Vec<String> {
        let number = |v: f64| format!("{v:.6}");
        let optional = |v: Option<u32>| v.map_or_else(String::new, |n| n.to_string());
        vec![
            optional(self.first),
            number(self.first_pose[0]),
            number(self.first_pose[1]),
            self.first_mask.to_string(),
            number(self.incoming),
            self.all_up_pose.map_or_else(String::new, |p| number(p[0])),
            self.all_up_pose.map_or_else(String::new, |p| number(p[1])),
            number(self.upward),
            number(self.clearance),
            number(self.travel[0]),
            number(self.travel[1]),
            number(self.visual_travel[0]),
            number(self.visual_travel[1]),
            u8::from(self.departed).to_string(),
            u8::from(self.returned).to_string(),
            number(self.penetration),
            optional(self.recovery),
            self.runs.to_string(),
            number(self.final_up),
            u8::from(self.final_contact).to_string(),
            number(self.max_step[0]),
            number(self.max_step[1]),
            u8::from(self.exited).to_string(),
            u8::from(self.finite).to_string(),
        ]
    }
}
pub const METRIC_HEADER: &str = "first_step,first_roll,first_pitch,first_outgoing_mask,incoming_vertical,all_up_roll,all_up_pitch,mean_upward,clearance_cm,roll_travel,pitch_travel,visual_roll_travel,visual_pitch_travel,departed,returned,penetration_cm,recovery_step,contact_runs,final_up,final_contact,max_roll_step,max_pitch_step,surface_exit,finite";

pub const POSES: [(f32, f32); 10] = [
    (0.0, 0.0),
    (0.0, 15.0),
    (0.0, 45.0),
    (0.0, -45.0),
    (0.0, 90.0),
    (45.0, 0.0),
    (-45.0, 0.0),
    (25.0, 40.0),
    (0.0, 180.0),
    (90.0, 0.0),
];
pub const POSE_NAMES: [&str; 10] = [
    "upright", "bank15", "bank45", "bank-45", "side", "nose45", "rear45", "combined", "roof",
    "vertical",
];
pub const SURFACE_NAMES: [&str; 5] = ["flat", "rough3", "rough4", "slope15", "edge"];
pub const REFERENCE: &str = include_str!("../fixtures/landing_matrix.csv");
#[derive(Clone, Debug)]
pub struct Case {
    pub car: usize,
    pub pose: usize,
    pub descent: f32,
    pub gap: u32,
    pub surface: usize,
    pub forward: f32,
    pub initial_y: f32,
    pub reference: Vec<String>,
}
impl Case {
    pub fn all() -> Vec<Self> {
        assert_eq!(
            REFERENCE.lines().next().unwrap(),
            format!("car,pose,descent,gap,surface,forward,initial_y,{METRIC_HEADER}")
        );
        REFERENCE
            .lines()
            .skip(1)
            .map(|line| {
                let f: Vec<_> = line.split(',').collect();
                assert_eq!(f.len(), 31);
                Self {
                    car: f[0].parse().unwrap(),
                    pose: f[1].parse().unwrap(),
                    descent: f[2].parse().unwrap(),
                    gap: f[3].parse().unwrap(),
                    surface: f[4].parse().unwrap(),
                    forward: f[5].parse().unwrap(),
                    initial_y: f[6].parse().unwrap(),
                    reference: f[7..].iter().map(|v| (*v).to_owned()).collect(),
                }
            })
            .collect()
    }
    pub fn plane(&self) -> Plane {
        Plane {
            x: 0.0,
            y: if self.surface >= 3 { -300.0 } else { 250.0 },
            z: 0.0,
            xy: 0.0,
            zy: if self.surface == 3 { -15.0 } else { 0.0 },
            radx: if self.surface == 4 {
                600.0
            } else {
                f64::INFINITY
            },
            rady: match self.surface {
                0 => f64::INFINITY,
                1 | 2 => 0.0,
                3 => 10000.0,
                _ => 200.0,
            },
            radz: if self.surface == 4 {
                20000.0
            } else {
                f64::INFINITY
            },
        }
    }
    pub fn track(&self) -> nfm_sim::race::Track {
        let mut track = nfm_sim::race::Track::default();
        track.trackers.clear();
        for checkpoint in &mut track.checkpoints {
            checkpoint.z += 1_000_000;
        }
        if self.surface != 0 {
            track.trackers.push(nfm_sim::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: if self.surface >= 3 { -300 } else { 250 },
                z: 0,
                xy: 0,
                zy: if self.surface == 3 { -15 } else { 0 },
                radx: if self.surface == 4 { 600 } else { 20000 },
                radz: 20000,
                rady: match self.surface {
                    3 => 10000,
                    4 => 200,
                    _ => 0,
                },
                skid: match self.surface {
                    1 => 3,
                    2 => 4,
                    _ => 0,
                },
                damage: 0,
                notwall: false,
            });
        }
        track
    }
    pub fn install(&self, car: &mut CarSnapshot, panels: bool) {
        let (pitch, roll) = POSES[self.pose];
        car.body.x = if self.surface == 4 { 590.0 } else { 0.0 };
        car.body.y = self.initial_y;
        car.body.z = 0.0;
        car.body.xz = 0.0;
        car.body.xy = roll;
        car.body.zy = pitch;
        car.physics.pxy = roll;
        car.physics.pzy = pitch;
        car.physics.scy = [self.descent; 4];
        car.physics.scz = [self.forward; 4];
        car.physics.scx = [0.0; 4];
        car.physics.speed = self.forward;
        car.physics.power = 98.0;
        car.physics.capsized =
            f64::from(pitch).to_radians().cos() * f64::from(roll).to_radians().cos() < 0.0;
        car.physics.mtouch = false;
        car.physics.wtouch = false;
        if !panels {
            car.body.polygons = std::sync::Arc::from([]);
        }
    }
}
