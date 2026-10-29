# Ramp takeoff: velocity and support history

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

## Next change to investigate

Separate two short experiments before tuning whole jumps:

1. For sustained sloped support, measure rotation toward the projected edge even
   when it is stretched. A candidate should use signed geometric direction and
   a justified response clock, retain the authored free angular response, and
   keep separating impacts/bounces out of support alignment. Do not globally
   increase the weak fallback or instantly flatten every contact.
2. Isolate the slope's `depth/divisor` velocity feedback from changing body pose.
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
```

The report writes five CSV files under the temporary directory:
`nfm-ramp-phases.csv` (including scalar speed and all forward wheel velocities),
`nfm-ramp-slopes.csv`, `nfm-ramp-angles.csv`, `nfm-ramp-drive.csv` (grip and reset
decisions), and `nfm-ramp-windows.csv` (equal-time snapshots and velocity budgets).
The existing ordinary ramp-entry sweep still fails; the experimental sweep and
mixed-contact/rollback regression pass. No runtime behavior or protocol changed.
