//! Test-only observations of actual directed contact pairs, before drive/grip.
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub ids: [usize; 2],
    pub wheels: [usize; 2],
    pub before: [[f32; 3]; 2],
    pub after: [[f32; 3]; 2],
    pub damage: [i32; 2],
    pub x_damage: [i32; 2],
    pub probe_delta: [f32; 3],
    pub probe_distance: f32,
    pub envelope: f32,
    pub transfers: u8,
    pub lift: f32,
    /// Positive means the horizontal center distance was growing at call entry.
    pub center_separation: f32,
    pub pair_separation: f32,
}

thread_local! {
    static TRACE: RefCell<Option<Vec<Sample>>> = const {RefCell::new(None)};
}

pub(crate) fn record(sample: Sample) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(sample);
        }
    });
}

pub(crate) fn capture(run: impl FnOnce()) -> Vec<Sample> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACE.with_borrow_mut(|trace| *trace = None);
        }
    }
    TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none(), "nested collision capture");
        *trace = Some(Vec::new());
    });
    let _reset = Reset;
    run();
    TRACE.with_borrow_mut(Option::take).unwrap()
}

/// Two-car diagnostic only. Each directed pass saves its own pair of
/// reconstructed world-space probe sets, before dominance selection.
pub(crate) type Probes = [[[f32; 4]; 3]; 2];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Envelope {
    /// Replace the speed term with squared travel during this tick.
    Travel,
    /// Preserve the guaranteed lateral reach of a straight pass sampled
    /// at the worst phase (half a step from closest approach).
    Coverage,
    /// Sweep the static radius along the chords between observed poses.
    Sweep,
    /// Keep Java reach unless the centers are already opening.
    Closing,
    /// Use tick travel for the speed bonus only while centers separate.
    OpeningTravel,
    /// Use tick travel only for the receding component of relative velocity.
    RadialTravel,
}

impl Envelope {
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub fn squared_radius(self, speed_sq: f32, scale: f32, h: f32, receding_sq: f32) -> f32 {
        let java = (28000 + speed_sq as i32) as f32 * scale;
        match self {
            Self::Coverage => java + 0.25 * speed_sq * (h * h - 1.0),
            Self::Closing | Self::OpeningTravel if receding_sq == 0. => java,
            Self::Travel | Self::OpeningTravel => {
                (28000 + (speed_sq * h * h) as i32) as f32 * scale
            }
            Self::RadialTravel => {
                let radial = receding_sq.min(speed_sq);
                let adjusted = speed_sq + radial * (h * h - 1.);
                (28000 + adjusted as i32) as f32 * scale
            }
            Self::Sweep | Self::Closing => 28000.0 * scale,
        }
    }
}

pub(crate) fn closest_squared(start: [f32; 3], end: [f32; 3]) -> f32 {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let travel = std::array::from_fn(|i| end[i] - start[i]);
    let length_sq = dot(travel, travel);
    if length_sq == 0.0 {
        return dot(start, start);
    }
    let t = (-dot(start, travel) / length_sq).clamp(0.0, 1.0);
    let nearest = std::array::from_fn(|i| start[i] + t * travel[i]);
    dot(nearest, nearest)
}

/// Two-car diagnostics. Each directed pass owns its 16 wheel pairs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub delta: [f32; 3],
    pub depth: f32,
    pub entry_radius_sq: f32,
    pub interrupted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progression {
    Depth,
    HeldDepth,
    EntryDepth,
    ReturnDepth,
    Once,
    HeldOnce,
    BlockReturns,
    HalfTrack,
    Growth,
}

impl Progression {
    // A radius contraction can interrupt eligibility even if the probes
    // have never moved clear of the first transfer's envelope.
    pub fn miss(self, slot: &mut Option<Anchor>, separation_sq: f32) {
        if matches!(
            self,
            Self::HeldDepth
                | Self::EntryDepth
                | Self::ReturnDepth
                | Self::HeldOnce
                | Self::BlockReturns
        ) && let Some(old) = slot
            && separation_sq < old.entry_radius_sq
        {
            old.interrupted = true;
        } else {
            *slot = None;
        }
    }

    pub fn allows(self, old: Anchor, new: Anchor, half_track: f32) -> bool {
        let travel_sq = (0..3)
            .map(|i| (new.delta[i] - old.delta[i]).powi(2))
            .sum::<f32>();
        match self {
            Self::ReturnDepth if !old.interrupted => true,
            Self::EntryDepth | Self::ReturnDepth => {
                // Keep the depth comparison independent of speed changes.
                let distance = |v: [f32; 3]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
                let outer = distance(old.delta).max(distance(new.delta));
                travel_sq >= (old.entry_radius_sq.sqrt() - outer).max(0.0).powi(2)
            }
            Self::Once | Self::HeldOnce => false,
            Self::BlockReturns => !old.interrupted,
            Self::Depth | Self::HeldDepth => travel_sq >= old.depth.min(new.depth).powi(2),
            Self::HalfTrack => travel_sq >= half_track.powi(2),
            Self::Growth => {
                let norm = |v: [f32; 3]| v.iter().map(|x| x * x).sum::<f32>();
                new.depth <= old.depth || norm(new.delta) < norm(old.delta)
            }
        }
    }
}

/// All 16 tests from one dominant directed pass, including misses. Keep the
/// solver's squared, narrowed distances so grazing decisions stay exact.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SquaredScan {
    pub distances: [f32; 16],
    pub radius: f32,
    pub radius_after: f32,
}
thread_local! {
    static SCANS: RefCell<Option<[Option<SquaredScan>;2]>> = const { RefCell::new(None) };
}

pub(super) fn scan(slot: usize, read: impl FnOnce() -> SquaredScan) {
    SCANS.with_borrow_mut(|active| {
        if let Some(scans) = active {
            assert!(scans[slot].replace(read()).is_none());
        }
    });
}

pub(crate) fn capture_scans(run: impl FnOnce()) -> ([Option<SquaredScan>; 2], Vec<Sample>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            SCANS.with_borrow_mut(|s| *s = None);
        }
    }
    SCANS.with_borrow_mut(|s| assert!(s.replace([None; 2]).is_none()));
    let _reset = Reset;
    let samples = capture(run);
    (SCANS.with_borrow_mut(|s| s.take().unwrap()), samples)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    Carry,
    Encounter,
    Fade,
    Divide,
    HalfTrack,
    SpeedBonus,
    Limited,
}

impl Reach {
    // Project each pair onto the incoming path. Measure the patch from
    // the first sphere crossing, so sampling deeper never extends it.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub fn neighbors(
        self,
        probes: Probes,
        velocity: [f32; 2],
        opening: f32,
        radius_sq: f32,
        static_radius: f32,
        half_track: f32,
    ) -> [f32; 16] {
        let [dx, dz] = velocity;
        let norm = dx.hypot(dz);
        if opening >= 0. || norm == 0. {
            return [0.; 16];
        }
        let [attacker, target] = probes;
        let mut first = 0_f32;
        let mut actual = 0_u16;
        let mut crossings = [f32::INFINITY; 16];
        for (idx, entry) in crossings.iter_mut().enumerate() {
            let (source_wheel, target_wheel) = (idx / 4, idx % 4);
            let [x, y, z] =
                [0, 1, 2].map(|axis| target[axis][target_wheel] - attacker[axis][source_wheel]);
            let squared = x * x + y * y + z * z;
            let along = (x * dx + z * dz) / norm;
            let chord_sq = radius_sq - (squared - along * along);
            if chord_sq <= 0. || along <= 0. {
                continue;
            }
            *entry = along - chord_sq.sqrt();
            if (squared as i32 as f32) < radius_sq {
                first = first.min(*entry);
                actual |= 1 << idx;
            }
        }
        if actual == 0 {
            return [0.; 16];
        }
        let bonus = radius_sq.sqrt() - static_radius;
        let reach = match self {
            Self::HalfTrack | Self::Carry | Self::Encounter | Self::Fade | Self::Divide => {
                half_track
            }
            Self::SpeedBonus => bonus,
            Self::Limited => bonus.min(half_track),
        };
        let mut weights = [0.; 16];
        for (idx, t) in crossings.into_iter().enumerate() {
            if t > 0. && t <= first + reach && actual & (1 << idx) == 0 {
                weights[idx] = if self == Self::Fade {
                    1. - (t - first) / reach
                } else {
                    1.
                };
            }
        }
        weights
    }
}

impl Reach {
    pub fn shares_motion(self) -> bool {
        matches!(
            self,
            Self::Carry | Self::Encounter | Self::Fade | Self::Divide
        )
    }
    // Apply only the outward component of the actual wheel response. Read
    // every donor before writing any recipient so sharing cannot cascade.
    pub fn carry(
        self,
        car: &mut super::movement::Mad,
        before: [[f32; 4]; 2],
        direction: [f32; 2],
        weights: [f32; 4],
    ) {
        let [dx, dz] = direction;
        let norm = dx.hypot(dz);
        if norm == 0. {
            return;
        }
        let (x, z) = (dx / norm, dz / norm);
        let change: [f32; 4] = std::array::from_fn(|i| {
            (car.scx[i] - before[0][i]) * x + (car.scz[i] - before[1][i]) * z
        });
        let count = change.iter().filter(|&&v| v > 0.).count();
        if count == 0 {
            return;
        }
        let mut recipients = weights;
        for (i, w) in recipients.iter_mut().enumerate() {
            if change[i] != 0. {
                *w = 0.;
            }
        }
        let extra = recipients.iter().sum::<f32>();
        if extra == 0. {
            return;
        }
        let donors = f32::from(u8::try_from(count).unwrap());
        let total = change.iter().map(|v| v.max(0.)).sum::<f32>();
        let split = self == Self::Divide;
        let average = total / if split { donors + extra } else { donors };
        for i in 0..4 {
            let mut impulse = average * recipients[i];
            if split {
                impulse -= change[i].max(0.) * extra / (donors + extra);
            }
            car.scx[i] += impulse * x;
            car.scz[i] += impulse * z;
        }
    }
}

#[test]
fn sharing_requires_entry_and_excludes_opening_or_missed_pairs() {
    // Two probes are on the path, one just in contact, the other 3 cm away.
    let mut b = [[0., 0., 11., 0.], [0., 0., 0., 11.], [9., 13., 11., 11.]];
    let neighbors = |b, opening| {
        Reach::HalfTrack.neighbors([[[0.; 4]; 3], b], [0., 1.], opening, 100., 10., 5.)
    };
    assert_eq!(&neighbors(b, -1.)[..4], &[0., 1., 0., 0.]);
    assert_eq!(neighbors(b, 1.), [0.; 16]);
    b[2][0] = 11.;
    assert_eq!(neighbors(b, -1.), [0.; 16]);
    b[2][0] = 6.;
    assert_eq!(neighbors(b, -1.), [0.; 16]);
}

#[test]
fn carrying_uses_only_original_outward_motion() {
    let mut car = super::movement::Mad {
        scz: [90., 0., 0., -10.],
        scx: [10.; 4],
        ..Default::default()
    };
    let before = [[10.; 4], [0.; 4]];
    Reach::Carry.carry(&mut car, before, [0., 1.], [1., 1., 0.5, 1.]);
    assert_eq!(car.scz, [90., 90., 45., -10.]);
    assert_eq!(car.scx, [10.; 4]);
    car.scz = [90., 0., 0., -10.];
    Reach::Divide.carry(&mut car, before, [0., 1.], [1., 1., 1., 1.]);
    assert_eq!(car.scz, [30., 30., 30., -10.]);
}

// Hold only the velocity term of the detection radius at tick entry. The
// dominance comparison and impulse still read the live wheel channels.
type Channels = [[f32; 4]; 2];
thread_local! {
    static ENTRY: RefCell<Option<Vec<Channels>>> = const {RefCell::new(None)};
}

pub(crate) fn with_entry_channels<R>(cars: Vec<Channels>, run: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ENTRY.take();
        }
    }
    assert!(ENTRY.with_borrow(Option::is_none));
    ENTRY.set(Some(cars));
    let _reset = Reset;
    run()
}

pub(super) fn entry_channels(ids: [usize; 2]) -> Option<[Channels; 2]> {
    ENTRY.with_borrow(|cars| cars.as_ref().map(|cars| ids.map(|i| cars[i])))
}
