# Experimental ramp motion damping

Historical investigation. The [current v68 contract](physics-model.md) defines
the active architecture and complete slope-controller clock. The measurements
and intermediate model descriptions below are preserved for comparison.

The later [support-plane fit](support-plane-fit.md) addresses one reconstruction
case without changing this damping law.

Model v60 / protocol 107 extends the slope's motion damping using elapsed time.
It is active under the existing `[race] experimental_scaling = true` option;
ordinary/source execution keeps the original `depth / divisor` feedback.
It adds no setting, integration state, fitted strength or artificial substeps.

The [preceding investigation](ramp-takeoff-trace.md) records the baseline and
component evidence. The larger compression/rotation limitation is still open.

## Intent and derivation

A ramp projects wheel points out of its plane and changes their vertical
velocity. These remain separate ordered operations: this change only adapts the
velocity feedback, retaining source projection, softness divisor, tracker bounds,
support counters and the positive-depth correction window.

For an upward-facing slope, let `c` be the vertical component of its unit normal,
`D` the authored softness divisor, and `h` elapsed authored updates. One source
update retains `r = 1 - c/D` of a difference in approaching normal velocities.
Smaller Euler updates previously retained `(1 - c*h/D)` each time, changing the
cumulative damping over a complete authored interval. This is measurable with a
fixed chassis pose and no grip, so it is not solely an angular problem.

The candidate preserves that authored retention over time:

```text
lambda = -ln(r)
retention(h) = exp(-lambda*h) = r^h
normal_velocity_dot = -lambda*normal_velocity + gravity*c
```

Gravity is integrated continuously during contact, instead of fitting the source
kick-then-drift endpoint. For contacting duration `t` and entering normal velocity
`w`, the change subtracted from vertical velocity is:

```text
fade = 1 - exp(-lambda*t)
motion_correction = fade*w/c + gravity*(t - fade/lambda)
```

The implementation uses `log1p` and `expm1` in `f64` for small durations. It infers
the initial normal velocity from the same observed trajectory as the source:
`(depth - start_depth)/h - gravity*c*h/2`. When starting outside, it solves the
constant-acceleration plane crossing and integrates damping only after entry.
A step ending before reaching the plane receives no slope velocity response.

Existing overlap keeps the original single geometric correction
`max(start_depth, 0)/D`. It is not divided by timestep or reinterpreted as a
continuing spring load. The combined correction is unilateral: a ramp may push
outward but cannot pull a separating point inward. This does not remove the
source's ability to push an already separating point out of existing overlap.
Overhanging/degenerate planes without `0 < c/D < 1` retain the source response;
no invalid retention is clamped into the new model.

The calculation is centralized in `MotionStep::slope_feedback`; both longitudinal
and lateral source-shaped ramp branches call it. The ordinary branch still
returns the original `f32 depth / divisor` arithmetic directly.

## The rejected extra assumption

The first trial also integrated existing overlap as a continuing restorative
load. That goes beyond extending the motion damper: source overlap is generated
again by geometric reconstruction, not stored spring deformation with an
independent physical lifetime. It changed a second operation while we were
trying to qualify the first. The retained candidate keeps that source operation
and isolates motion damping instead.

The observations make the distinction visible. Starting from the same saved
source climbing state on the smooth ramp, mean upward velocity after one
authored interval is:

| Experimental run | Before | Overlap-as-load trial | Retained geometric-overlap candidate |
|---|---:|---:|---:|
| One subdivision | 149.57 | 149.79 | 149.79 |
| Six subdivisions | 124.74 | 114.72 | 127.43 |
| Twelve subdivisions | 124.14 | 109.85 | 127.32 |

These are descriptive authored-velocity units. They are not acceptance targets.
The first trial's weaker launch alone is not a reason to reject it; the reason
for narrowing the change is the additional, unqualified spring interpretation.
Its removal also restores the existing static-overlap regression.

## What improves, and what remains different

For the fixed 30° plane with incoming normal velocity 80 and no initial overlap:

| Uniform subdivisions of one authored interval | Before | Candidate |
|---|---:|---:|
| 1 | 42.918 | 42.727 |
| 6 | 51.137 | 42.727 |
| 12 | 51.736 | 42.728 |

The source update gives 41.343. The remaining difference from that coarse result
includes gravity integration; it is not removed with a fitted gain. Incoming
velocity differences retain the authored 0.48038 fraction across subdivisions.

The complete approaches remain much less alike than this component:

| First airborne upward velocity | Source | Before experimental 21 / 120 / 240 Hz | Candidate experimental 21 / 120 / 240 Hz |
|---|---:|---:|---:|
| Smooth ramp | 153.50 | 139.23 / 116.30 / 114.83 | 141.39 / 117.02 / 111.62 |
| Dirt ramp | 75.00 | 61.08 / 65.95 / 67.07 | 61.08 / 63.95 / 67.08 |

These event samples occur at different times and positions. In particular, this
is **not a fix for the complete launch discrepancy**. Coupled pose and support
history remain important: on the smooth ramp, the first airborne 21 Hz pitch
changes from 25.01° to 33.15°, while 120 Hz changes from 26.07° to 24.82°.
The stretched-pair compression-angle blind spot remains unchanged.

Retaining the geometric overlap correction also retains its limitations. If
reconstruction repeatedly recreates an overlap, it is a new correction on each
update. This candidate does not make that entire coupled sequence invariant
under timestep subdivision. Next investigate supported contact direction and
reconstruction with the per-wheel traces, without tuning this damper to make
up for those effects.

## Verification

The component tests advance the actual movement solver. They cover both slope
axes, 15°/30°/60° inclines, stationary and approaching normal motion, gravity,
contact entry partway through a step, steps that remain outside, single existing
overlap corrections and separating contact. The ordinary sampled-recurrence
control retains the old law with its kick-then-drift gravity ordering. The new
experimental assertions use the independent closed-form response; no landing or
ramp trajectory tolerance was loosened and no Java fixture was regenerated.

```sh
cargo test -p nfm-sim --lib slope_response_tests
cargo test -p nfm-sim --lib report_fixed_slope_feedback -- --ignored --nocapture
cargo test -p nfm-sim --lib ramp_entry::contact_report -- --include-ignored
cargo test -p nfm-sim --features legacy-oracle --test physics --test rollback
```

Simulation units: 242 pass, the same 13 failures, 57 ignored. All four Java
reference integration tests and seven rollback tests pass. Landing-matrix checks
remain 6 passing / 1 existing failure; landing-sweep checks remain 7 passing /
6 existing failures. The targeted static-overlap, source-ramp fixture,
mixed-contact rollback and experimental ramp-entry regressions pass.

The descriptive 20,208-row matrix has identical Java and ordinary rows before
and after. All 9,024 experimental cases remain finite with zero motion alarms;
1,821 experimental rows change. Cases exceeding 0.1 cm penetration change from
7,507 to 7,514, all seven additional cases in the authored-ramp family. This is
not an endpoint acceptance criterion and does not qualify every contact.
Protocol tests (4), manifest agreement tests (9), and strict Clippy across the
affected simulation/network/content crates pass.
