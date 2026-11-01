# Rigid pose fitting for a fully projected support patch

**Historical experiment, removed in v84.** The full-plane orientation replacement
lacked evidence justifying that source-rule change. See the current
[physics option audit](physics-options.md); measurements below describe the
removed implementation.

The later [virtual-probe revision](virtual-probe-clock.md) restores source-shaped
temporary probe motion while retaining this full-patch fit. The measurements
below describe its earlier rigid-prediction context. Fitting itself remains an
explicit experimental model choice, not a uniquely derived timestep extension.

Model v61 / protocol 108 adds an experimental positional fit when a car already
has full support and all four corners are projected onto one upward-facing
plane. This is under the existing `experimental_scaling` option. The ordinary
Java path is unchanged, and no additional setting or persistent state is added.

## The bug

Java estimates rotation from the shortening of wheel-pair distances. The
experimental impact path separates authored free response from contact shortening
and applies its existing square-root clock. This can miss direction changes
entirely when the compliant wheel pair stretches beyond its rest length.

The preceding [ramp trace](ramp-takeoff-trace.md) identifies this at high rates.
There is a separate reconstruction problem: even after every wheel point has
been projected onto a feasible common plane, the old angular estimate can leave
the rigid car tilted away from it. Rebuilding the wheel points then reintroduces
overlap. Restoring the actual source climbing state and advancing the game at
21 Hz reproduces **19.29 cm** of normal error on the smooth ramp, despite all
four projected points lying on its plane. The regression fails with the new fit
disabled and passes with it enabled.

## Why the fit is scoped

Two trial approaches clarified the boundary:

- Applying signed wheel-edge direction changes to every impact produced ninety
  motion alarms in the comparison matrix, principally coarse-step rotation snaps
  on edges and slopes. Projected compliant points can collapse or disagree during
  an impact; fitting their direction as if they were an established rigid patch
  is not a qualified collision response. No angular cap was added to hide this.
- Even on a full patch, subtracting the compliant free shape's angle was wrong.
  That shape contains strain which was never applied as body rotation. This
  overcorrected the coarse climbing pose. The retained fit starts from the actual
  rigid body's orientation and the support plane instead.

The new path requires all of the following in the same update:

1. Continuing non-separating support according to the existing prediction query.
2. Full-support eligibility from the preceding contact state and current free
   prediction (the same eligibility used by grip).
3. All four corners actually projected onto one plane: a common horizontal height
   or the same incline tracker/axis.
4. No wall resolution during this update; incline normals must face upward.

This is conservative geometric provenance, not a tolerance chosen to reproduce
Java's launch distance. Mixed heights, partial patches, new airborne impacts,
separating rebounds and wall responses retain the existing compression response.
A first impact that projects every corner onto flat ground therefore does not
become a grounded pose fit merely because its final points are coplanar.

The full-support marker and prediction query are existing source/adaptation
signals; this does not introduce a new persistent contact-lifecycle solver.
In particular, it is not a general replacement for every partial contact.

## The geometric operation

Preserve heading. Transform the plane normal into the car's heading frame, choose
its polarity nearest the current body normal, and solve the corresponding roll
and pitch. Choose the Euler branch nearest the existing roll representation and
apply shortest angle differences. Roof support therefore stays roof support;
this does not automatically turn an overturned car upright.

The original origin reconstruction then preserves the projected wheel centroid
using the fitted orientation. This makes the rigid anchor plane coincide with
the feasible support plane, including asymmetric front/rear anchors and cars
approaching the incline from a different heading.

This is positional constraint fitting, not an angular velocity or a force:
there is no timestep multiplier, relaxation strength or new limit. Wheel velocity
channels are untouched by the fit. The actual-simulation regression checks their
bits across this phase as well as exact GGRS replay.

Source branch ordering, contact windows, ramp damping, grip and free/impact
angular response remain intact. The old equal-velocity rotation guard continues
to apply to the impact model; a fully constrained positional fit does not infer
its geometry from unequal wheel velocities.

## Qualification and limits

The actual-simulation regression covers both authored ramps at 20/21/60/120/240
Hz, with longitudinal and quarter-turn approaches, and replay through the real
rollback adapter. It checks independently reconstructed support points against
the plane, not just the intermediate projected points. Geometry checks cover
other headings and inverted Euler representations. Dedicated cases verify that
first full impacts retain their landing angles and mixed-height patches stay on
the impact path. No previous motion or trajectory bounds were loosened.

Independent full-throttle approach observations, in authored velocity units:

| First airborne upward velocity | Source | Before 21 / 120 / 240 Hz | Candidate 21 / 120 / 240 Hz |
|---|---:|---:|---:|
| Smooth ramp | 153.50 | 141.39 / 117.02 / 111.62 | 134.37 / 128.30 / 111.62 |
| Dirt ramp | 75.00 | 61.08 / 63.95 / 67.08 | 73.86 / 65.96 / 67.16 |

These are events at different times and positions, not acceptance targets. The
240 Hz smooth-ramp approach never enters the eligible full projected patch;
its remaining partial-support behavior is unchanged. The coarse smooth-ramp
upward speed moves farther from the source while its supported geometry becomes
correct. The initial fixed-source climbing window fits 30° at every measured
rate, but subsequent partial support and free angular motion can diverge again.
**This does not resolve the complete ramp/takeoff discrepancy.**

The controlled combined-angle flat-landing case retains identical first-bounce
clearance, outgoing speed and roll/pitch travel at 21/60/120/240 Hz. This supports
the intended scope; it does not qualify every rebound style or impact.

The descriptive matrix has 20,208 cases. Java and ordinary rows are identical
before/after; 1,630 experimental rows change. All 9,024 experimental cases remain
finite with zero motion alarms. Cases above 0.1 cm penetration change from 7,514
to 7,428; those counts are descriptive and did not determine the fit.

Simulation units: 245 pass, the same 13 failures, 57 ignored. The full ramp group,
including optional reports, has 15 passes and its existing ordinary-path failure.
Java-reference integration (4), rollback (7), protocol (4) and manifest (9) checks
pass, as does strict Clippy. Landing matrix/sweep retain their existing 1/6
failures respectively.

## Reproduce

```sh
cargo test -p nfm-sim --lib a_full_ramp_patch
cargo test -p nfm-sim --lib first_impacts_and_mixed_support_planes
cargo test -p nfm-sim --lib full_support_normal_fit
cargo test -p nfm-sim --lib report_ramp_contact_phases -- --ignored --nocapture
```

The existing `nfm-ramp-angles.csv` report now includes `support_fit`, identifying
normal fits versus compression candidates. Other phase and per-wheel reports
remain available for investigating the unresolved partial-contact sequence.
