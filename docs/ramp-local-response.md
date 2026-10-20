# Short ramp response tests

A complete jump can contain compensating errors. Improving one operation may
make the final landing look worse until another operation is corrected. We now
separate component qualification, short coupled response, and complete-jump
integration instead of rejecting every candidate from landing distance alone.

The contact conversion below records an earlier experiment and is not enabled
in the game. Protocol 31 subsequently simplified reconstruction to an averaged
per-tick offset; see [the current physics description](physics.md). The unused
experimental contact solver and its model-only tests were removed. These
historical results remain useful context, not current runtime qualification.

## Short complete-solver windows

```sh
cargo test --locked -p nfm-sim report_short_ramp_rates -- --ignored --nocapture
```

The report captures original-rule snapshots at ramp entry, sustained climbing,
slope transitions, and exit on stage 26. Three approach phases produce 21 starting
states. Every rate starts from the same snapshot, including velocities, support
flags, adapter state, power, and RNG. Full-power protection removes power-history
differences from these short comparisons.

Each state runs for exactly one, two, or four authored updates: approximately
48, 96, or 193 ms. Configured steps target 30, 60, 120, and 240 Hz; only the last
measurement step is shortened to reach the identical end time. This avoids
confusing a different sampling time with a physics error. The report runs 252
configured windows and 63 original-rule reference windows. It exercises the
real simulation schedule, not a second movement implementation.

It reports absolute position error (legacy units, presented as centimetres),
RMS error over all 12 wheel-velocity components (authored velocity units), circular
pitch error (degrees), scalar speed error, and whether full-support flags differ.
The optional report checks finite results but does not assert physics parity.

## Isolating the velocity law

The historical fixed-plane experiment prescribed body geometry and cleared full
support before each step to remove grip and chassis-reconstruction feedback. Wheel velocities
remained live. The original solver performed wheel construction, gravity,
tracker detection, and ramp projection. The fixture measured the resulting
contact impulse from gravity-adjusted before/after wheel velocities and replaced
only that impulse with the experimental conversion. Prescribed geometry was an
explicit test boundary, not how the game runs.

An independent source-step run supplied the expected final normal velocity.
The experiment covered six slopes (10–75 degrees), three incoming normal
velocities, three existing compressions, and four subdivision counts: 216
comparisons.
The model passed a 0.002 authored-velocity-unit bound. Additional checks covered
separating wheels and the vertical-plane limit. This demonstrated the model's
internal consistency, not sufficient evidence to replace Java's contact rule;
the model-only test code is no longer maintained as part of the runtime suite.

The initial zero-compression study across four slopes found worst subdivision
error about 12.03 units with the current response, 0.228 with damping alone, and
0.00044 with gravity and damping converted together. Thus the affine model is
useful locally even though its first whole-jump results were worse.

## Why existing compression matters

Let `p0` be existing compressive penetration, `p` predicted penetration, `c` the
vertical component of the plane normal, `D` Java's softness divisor, and `h`
elapsed authored updates. Under fixed geometry, the source normal-velocity map is:

```text
r = 1 - c/D
v_next = r*(v + 7*c) - c*p0/D
```

This is an affine recurrence, whose fractional-time extension uses `r^h` for
retention and `(1-r^h)/(1-r)` for its constant forcing. Gravity must be included
with damping. Existing compression acts as a load; newly accumulated penetration
estimates incoming motion. Treating all `p/h` as incoming motion amplifies the
existing geometric compression when the timestep gets smaller.

With `s = 1-r^h`, the experimental upward correction to vertical wheel velocity is:

```text
correction = s/c * ((p-p0)/h + p0)
             - 7 * (s*((h+1)/2 + r/(1-r)) - h)
```

Existing compression is unilateral (`p0 >= 0`), and the resulting correction is
clamped to be repulsive. The one-authored-update case retains the original
`p/D` arithmetic directly. The gravity term accounts for the port's current
increment-before-position displacement convention. `log1p`/`expm1` evaluate small
fractional steps without subtracting nearly equal floating-point numbers.

This derivation qualifies fixed geometry and sustained contact. Changing normals,
contact entry/exit, drive grip, and pose reconstruction remain additional work.
It must not be generalized silently to all contacts from the component result.

## Coupled experiment and remaining blocker

Temporarily applying that conversion to the complete solver while preserving
Java's compression alignment produced these mean errors at 120 Hz across the
21 shared starting states:

| Window | Position: baseline / candidate | Wheel velocity RMS: baseline / candidate | Pitch: baseline / candidate |
| --- | ---: | ---: | ---: |
| 48 ms | 28.11 / 24.11 | 10.05 / 7.81 | 9.34 / 8.10 |
| 96 ms | 37.07 / 27.11 | 17.67 / 17.16 | 12.76 / 12.04 |
| 193 ms | 47.12 / 58.22 | 26.86 / 21.36 | 14.51 / 14.15 |

These are absolute errors in the units above, not percentages. Position error
still grows at the longer window; scalar speed error also remains mixed.
Complete-jump mean 120 Hz errors improve from 18.80/26.44/16.03% to
14.40/22.76/13.74% for forward velocity, upward velocity, and travel. Those
improvements support continuing this model, not declaring the solver finished.

The half-pipe scenario exposes an interaction that blocks activation: from the
same initial height it rises about 5.04 m on the original-rule path, 4.76 m with
the current 120 Hz solver, and only 3.53 m with the experimental conversion.
Adding the compression-rate candidate does not resolve that case. The half-pipe
assertion remains intact; no expected values or bounds were changed to admit it.
The runtime experiment was reverted. The candidate remains documented here;
its unused prototype and tests were removed during the simplification.

The current direction is to keep Java's contact/compression rules and scale
clear motion rates, rather than build a fractional solver around the old update.
The source compression candidates and angular-rate conversion remain unchanged:
applying geometric candidate angles immediately increased short-window rotation
errors. Reconstruction uses a small average of the tick's two orientations,
without angular-path integration or extra inversion events. Short-window reports
remain available for investigating the unresolved takeoff differences.
