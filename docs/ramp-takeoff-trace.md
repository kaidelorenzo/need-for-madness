# Ramp takeoff: velocity and support history

The [full-patch fit](support-plane-fit.md) subsequently corrects rigid pose on an
eligible fully projected support plane while retaining the impact response.

The later [damping candidate](ramp-damping-candidate.md) implements the motion
retention extension and records its qualification and remaining limits.

Investigation at `3484745` (model v59, protocol 106), after the
[mixed-contact snap fix](ramp-contact-ownership.md). This follow-up changes
observations and independent reference coverage, **not runtime physics**.

## What was compared

Full-power Tornado Shark, straight throttle only, starting at z=5000 with speed
282; isolated authored `ramp30.rad` and `dramp15.rad` at `(0,250,9000)`.
Independent approaches use Java's source clock, ordinary 21 Hz, and experimental
21/120/240 Hz. The source clock is 1100/53 updates per second, not exactly 21.

The Java runner now includes the dirt ramp's five authored tracker boxes. Both
runners execute extracted `Mad.drive`/stunt code and compare the observed run
against an uninstrumented source run every update. Rust's source path matches
all 252 phase rows for each ramp. This qualifies these inputs and isolated
tracker geometry; it does not qualify complete Java races or all ramp phases.

## First useful divergence: direction can change without compression

In the independent experimental 120 Hz smooth-ramp approach, update 73 has:

| Observation | Front/rear spacing | Edge inclination | Chassis pitch |
|---|---:|---:|---:|
| Entry | 201.99 cm | 21.40° | 21.40° |
| Free prediction | 204.43 cm | 23.08° | 21.40° |
| Ramp projection | 204.51 cm | 30.00° | 21.40° |
| Angular response | — | — | 21.58° |

The rest spacing is 202 cm. The actual projected edge points along the ramp,
but both free and corrected edges are longer than rest. The experimental contact
angle uses the difference of Java's compression function at those two lengths:
`Phi(s)=asin(sqrt(clamp(s,0,1)))`, with `s=1-length²/rest²`.
Both arguments clamp to zero. Its direction changes by almost seven degrees,
but this particular angular contribution is zero. The authored free-response
curve also falls back to its weak turn; together they yield about 0.173° here.

This begins before driving-speed reconciliation resumes on update 74. On the
coarse source trajectory the entry instead produces 18° then 42°, followed by
41° and 28° during climbing. It passes through different compressed geometries
and overshoots the 30° slope. Fine sampling does not reproduce that sequence.
The dirt ramp gets much closer to its 15° slope at both experimental rates.

This is a concrete limitation of inferring contact rotation solely from pair
compression. It is **not proof that every high-rate angular difference is a bug**,
or that the full angular gap should be applied immediately. The source itself
uses a weak fallback for stretched pairs. Immediate alignment could erase the
landing bounce and rotation we are trying to preserve.

## Equal-time velocity accounting

To remove approach history, a second report restores the same source snapshot
just after all four wheels first receive slope feedback. It advances exactly
one or two authored updates using uniform subdivisions. These diagnostic rates
are 20.7547, 124.5283 and 249.0566 Hz; they deliberately avoid a tiny final
measurement step and are separate from the actual 21/120/240 Hz approaches.

For the smooth ramp, after 48.1818 ms:

| Run from the same snapshot | Pitch | Mean upward velocity | Forward velocity | Driving speed |
|---|---:|---:|---:|---:|
| Java source update | 41.00° | 151.39 | 264.00 | 264.00 |
| Experimental, one subdivision | 41.00° | 149.57 | 264.00 | 264.00 |
| Experimental, six subdivisions | 31.52° | 124.74 | 264.00 | 264.00 |
| Experimental, twelve subdivisions | 29.32° | 124.14 | 264.00 | 264.00 |

Velocities use authored-update units, not centimetres per second. The ledger
uses Java's downward-positive convention:

| Mean vertical-velocity change | Source | Experimental ×1 | Experimental ×6 | Experimental ×12 |
|---|---:|---:|---:|---:|
| Prediction, including gravity | +7.00 | +7.00 | +7.00 | +7.00 |
| Tyre grip | -20.00 | -20.00 | -18.95 | -20.00 |
| Contact projection | -74.88 | -73.06 | -49.28 | -47.63 |
| Point-rate resolution / shared rebound | 0 | 0 | 0 | 0 |

Thus the bulk of the vertical gap in this window appears in projected contact
feedback, while the scalar driving-speed reset and forward velocity finish
identically. Removing speed reconciliation would not address that gap.
The source and experimental ×1 also differ, so subdivision alone does not
explain every difference; reconstruction and constant-acceleration prediction
are already different from the ordinary port.

For the dirt ramp's corresponding window, source contact projection contributes
-23.48, experimental ×1 -21.92, ×6 -13.31, and ×12 -12.79. Its orientation stays
near 15°, so the smooth ramp's angular lag is **not a complete explanation** for
the contact-velocity difference. The coupled penetration feedback needs its own
qualification, including the initial compression and reconstruction between
updates. Smaller observed penetration must not simply be divided by the timestep:
that also amplifies pre-existing overlap.

In the independent approaches, first fully airborne mean upward velocities are
153.50 (source), 160.37 (ordinary 21), 139.23 (experimental 21), and 116.30
(experimental 120) on the smooth ramp. Dirt-ramp values are 75.00, 75.08, 61.08,
and 65.95 respectively. These are event samples at different times/positions,
not equal-time targets or bounce-height predictions. They argue against a single
launch-strength multiplier.

## Fixed-pose follow-up: the local damping clock

Measured at `6dd87cc`; the added diagnostics do not change runtime physics.

A component fixture now calls the actual movement solver with a prescribed,
aligned, zero-compression pose. Horizontal wheel velocity stays at 200; vertical
wheel velocities remain live. Each update resets only the pose and support
latches to exclude grip and reconstruction. It covers 15°, 30° and 60° planes,
two approaching normal velocities, and uniform subdivisions of one authored
update. This is deliberately an isolated boundary, not a playable trajectory.

Let `w` be downward-positive normal velocity, `c=cos(slope)`, `D` Java's ramp
softness divisor, and `h` elapsed authored time. With no initial penetration,
the experimental predictor produces depth `w*h + 7*c*h²/2`. The actual vertical
feedback is `depth/D`, so normal velocity follows:

```text
w_next = (1 - c*h/D)*w + 7*c*h - 7*c²*h²/(2*D)
```

The active component test checks this derived recurrence against every actual
movement update, not against an endpoint selected for closeness to Java.
It confirms a timing mechanism independent of the compression-angle heuristic.

For a 30° plane, start with normal velocity 80 and run one authored interval:

| Solver / uniform subdivisions | Remaining normal velocity |
|---|---:|
| Rust source update | 41.343 |
| Experimental ×1 | 42.918 |
| Experimental ×6 | 51.137 |
| Experimental ×12 | 51.736 |
| Experimental ×48 | 52.169 |
| Continuous limit of the current sampled rule | 52.308 |

The source result here is the actual Rust source path, whose ramp operations
have independent Java fixture coverage; this prescribed-pose case is not itself
an independently executed Java fixture. Source and experimental ×1 differ in
gravity integration. To isolate damping from that difference, subtract results
from incoming normal velocities 80 and 20, then divide by 60. Source and
experimental ×1 retain **0.48038**; ×6 retains **0.58071**; the fine-step limit
retains **0.59475**. No car rotation or speed reset is needed for this difference.

This follows from Euler subdivision: the native retention is `r=1-c/D`, while
`n` smaller steps retain `(1-c/(D*n))^n`, approaching `exp(-c/D)`. Repeatedly
using a smaller sampled penetration is a coherent fine-step limit, but it does
not preserve the authored interval's damping strength. This is a design boundary,
not by itself evidence of a motion glitch.

A natural source-retention extension is `r^h` (equivalently a damping rate
`-ln(r)`). That has a reason independent of launch height: successive smaller
updates compose to the same retention over elapsed time. It is not sufficient
to multiply the entire observed penetration by a number. Gravity forcing,
contact entry partway through a step, and pre-existing geometric overlap must
be handled deliberately. No fractional damping law has been deployed by this
investigation.

## Reconstruction follow-up: where overlap returns

The per-wheel report distinguishes depth before prediction, after prediction,
after contact projection and after reconstructing the rigid car. In the saved
source climbing snapshot on the smooth ramp, the initial depths are 10.739 cm
at the front and 52.737 cm at the rear. This initial overlap belongs to a saved
coarse source state; it must not be described as typical of a native high-rate
approach.

After the first of six experimental subdivisions, all projected corners lie on
the plane. Reconstruction then puts the front 17.597 cm outside and the rear
17.597 cm inside. Its mean is effectively zero: the problem is the angular fit,
not a uniform downward translation. The next update starts with those new
opposing depths, so the per-wheel penalty receives geometric overlap again.
For the saved dirt-ramp state the corresponding pair depths are only ±0.294 cm.

This also occurs without restoring a source snapshot. In the independent 120 Hz
smooth-ramp approach, update 73 projects all four points onto the plane and then
reconstructs them at ±14.795 cm, alongside the angular blind spot described above.
At native experimental 21 Hz, the first corresponding event ends at ±7.857 cm.
The first full projection on the dirt ramp ends at ±6.779 cm at 120 Hz and
±2.161 cm at 21 Hz; later supported dirt-ramp samples settle much closer to the
plane. These are observations, not new penetration acceptance bounds.

The residual supports investigating contact direction independently of damping.
It does not justify snapping every landing flat or multiplying residual
penetration by inverse timestep. The same projections and reconstruction also
serve bouncing and separating cars.

## Next change to investigate

Separate these short experiments before tuning whole jumps:

1. Qualify a source-retention damping clock on the fixed-pose fixture, including
   gravity, contact entry/exit and existing overlap, before using it in the
   coupled solver. Compare against the recorded local recurrence, then both
   ramps and independent native approaches. Whole-jump height is not its target.
2. For sustained sloped support, measure rotation toward the projected edge even
   when it is stretched. A candidate should use signed geometric direction and
   a justified response clock, retain the authored free angular response, and
   keep separating impacts/bounces out of support alignment. Do not globally
   increase the weak fallback or instantly flatten every contact.
3. Isolate the slope's `depth/divisor` velocity feedback from changing body pose.
   Start with the same compression and incoming motion on both ramps. Separate
   existing overlap from newly accumulated travel, then verify the candidate
   through reconstruction and support transitions. The old fixed-plane proposal
   in [ramp-local-response.md](ramp-local-response.md) is historical evidence,
   not a qualified replacement for the current coupled solver.

The trace establishes where differences accumulate; it does not yet establish a
complete replacement law. No launch gain, cap, extra fixed-frequency loop, or
physics setting was added for these measurements.

## Reproduce

```sh
cargo test -p nfm-sim --lib authored_ramp_phases_match
cargo test -p nfm-sim --lib report_ramp_contact_phases -- --ignored --nocapture
cargo run -p nfm-tools -- oracle
cargo test -p nfm-sim --lib fixed_slope_feedback_follows
cargo test -p nfm-sim --lib report_fixed_slope_feedback -- --ignored --nocapture
cargo test -p nfm-sim --lib report_ramp_reconstruction_feedback -- --ignored --nocapture
```

The report writes five CSV files under the temporary directory:
`nfm-ramp-phases.csv` (including scalar speed and all forward wheel velocities),
`nfm-ramp-slopes.csv`, `nfm-ramp-angles.csv`, `nfm-ramp-drive.csv` (grip and reset
decisions), and `nfm-ramp-windows.csv` (equal-time snapshots and velocity budgets).
The follow-up additionally writes `nfm-ramp-reconstruction.csv` with per-wheel
depths before/after each contact and reconstruction, starting from shared source
climbing snapshots. Uniform diagnostic subdivisions may imply rates above the
supported launch range; they do not change launch validation.

The existing ordinary ramp-entry sweep still fails; the experimental sweep and
mixed-contact/rollback regression pass. No runtime behavior or protocol changed.

Follow-up validation: both component checks and all thirteen passing ramp checks
(including optional reports) complete successfully. The ordinary standard/table
ramp sweep remains the one failing ramp check. Strict simulation Clippy passes;
the original five trace files are byte-for-byte unchanged by the setup refactor.
