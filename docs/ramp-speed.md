# Ramp speed investigation

Historical investigation: measurements and proposed next steps belong to the
revisions recorded below. Use the [current testing and playtesting workflow](physics-testing.md)
to decide what to investigate; cross-rate agreement is not an acceptance target.

Status: cross-rate equivalence unresolved. Geometric ramp/wall alignment has
now been removed; every contact kind uses Java compression alignment. The pitched-speed reconstruction introduced in `c09a4bb`
was reverted because it changed the physical rule rather than establishing a
justified timestep conversion. Its improved jump-distance measurements are not
proof of correctness.

## Reproduction and observations

Use Tornado Shark on stage 26, yaw zero, x=0 and z=16,000, full throttle,
scalar speed 282, and four forward wheel velocities of 282. Compare 20 and
120 Hz at the first tick past z=25,000. Test both ordinary power decay and a
200-authored-update full-power protection reserve.

In the unprotected approach, 20 Hz encountered no speed-reconciliation events
on the ramp and 120 Hz encountered two. Near z=23,983 at pitch 27.8 degrees,
scalar speed changed from 268.7 to 235.8; near z=24,105 at pitch 42.3 degrees,
it changed from 237.1 to 225.4. These are observations from the investigation,
not asserted target values.

Java's [drive target](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L722)
resolves speed along chassis pitch. Its [reconciliation](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854)
uses horizontal velocity. The port preserves those formulas. The rejected
change instead inverted the pitched drive target on non-level, non-wall support.
That made repeated measurements stable but changed the reset's meaning and
required a separate level-road exception. Neither establishes equivalence to
the original behavior under a change of timestep.

## Original update ordering at 20 Hz

`Mad.drive` first advances wheel positions with their existing velocities and
gravity. It then uses the previous update's `mtouch` flag to decide whether to
apply ground grip toward the pitched drive target. If `skid == 2`, it replaces
scalar speed with the horizontal, heading-aligned wheel velocity after that grip
step; otherwise lack of full support arms `skid == 2` for a later update.

Only afterward does the solver correct ground and ramp penetration, modify
wheel velocities, derive chassis orientation, and establish support for the next
update. `mtouch` is not simply a current geometric four-wheel contact test:
Java also sets it through near-level chassis alignment and a partial-contact
counter. Those paths and their ordering must be included in the comparison.

The slope correction subtracts penetration divided by an angle-dependent divisor
from vertical wheel velocity, then clamps the wheel to the surface. This couples
position correction and velocity response. Its effective time dependence needs
to be derived from the 20 Hz update, rather than assuming it is either a force
or an instantaneous bounce. No replacement law has yet been qualified.

## Next qualification

Trace support flags, wheel penetration, chassis alignment, grip corrections,
and speed resets together through the same ramp segment. Distinguish genuine
landing or skid events from transitions caused by the discretization of contact.

Adapt quantities according to their meaning: additive rates scale with elapsed
time; multiplicative retention uses elapsed-time exponentiation; event impulses
and state resets are not automatically scaled. A repeated response needs a
justified time model before introducing a blend or multiplier. Preserve the
Java formulas and structure unless the timestep analysis justifies a change.

The independently added wall-response adaptation remains separate and is not
qualified by this investigation. Takeoff pitch, vertical velocity, and landing
range still differ across rates. Do not treat a matching endpoint as proof that
the intermediate dynamics are correct.

## Follow-up experiments

These experiments used the reproduction above with the full-power protection
reserve, unchanged speed-reset rules, and rates 20, 30, 60, 120, and 240 Hz.
Each altered one mechanism temporarily. The measurements below predate the
subsequent baseline restoration and are retained as historical experiments,
not current production recordings.

An important distinction: configured 20 Hz is not the reference execution path.
The authored interval is 530/11 milliseconds (about 20.75 Hz). The reference
path also preserves Java integer narrowing and wheel-compression alignment;
the pre-restoration configured execution used fractional state and geometric
ramp alignment.

Running `Simulation::step_legacy_reference` from the same initial snapshot
encountered one support-reacquisition reset near the steep-ramp transition.
At the first tick beyond z=25,000 it recorded scalar speed 224 and forward
velocity 173. Configured 20 Hz recorded no resets, scalar speed 282, and forward
velocity 195.35. Thus absence of resets at configured 20 Hz is not an original
Java invariant. This is the Rust reference path, not a new complete-race Java
oracle qualification. Endpoint pitch is especially phase-sensitive in flight.

At configured 20 Hz the port aligns to the first incline in one update, jumping
to 10 degrees. The original-rule trace instead starts at 6 degrees and approaches
the incline with smaller corrections. That is evidence to investigate the
existing alignment adaptation before changing support bookkeeping.

### Candidate results

Values below are mean wheel velocities in authored units at the first tick
beyond z=25,000. Upward velocity is shown as a positive magnitude. Sampling
position differs by up to one tick; these are diagnostic observations, not
acceptance targets.

| Temporary variant | 20 Hz forward / upward | 120 Hz forward / upward | 240 Hz forward / upward |
| --- | ---: | ---: | ---: |
| Current configured solver | 195.35 / 237.03 | 175.04 / 206.47 | 170.04 / 200.87 |
| Ramp velocity correction multiplied by authored-step fraction | 194.88 / 238.08 | 176.05 / 178.66 | 164.94 / 164.64 |
| Ramp velocity correction divided by authored-step fraction | 195.82 / 235.75 | 228.59 / 297.06 | 269.28 / 265.22 |
| Original compression alignment, all angles scaled by time | 179.95 / 261.00 | 232.98 / 247.57 | 257.32 / 257.48 |
| Original compression alignment without time scaling on ramps | 210.13 / 250.00 | 211.79 / 257.37 | 196.56 / 129.89 |
| Compression angle applied directly, only minimum rotation time-scaled | 185.10 / 230.04 | 260.42 / 232.39 | 167.22 / 209.06 |
| Derived normal-velocity retention | 195.49 / 236.48 | 175.17 / 218.51 | 173.49 / 216.64 |

The unscaled-compression variant overturned the car at 240 Hz. Separating the
one-degree minimum from the geometric compression angle was also insufficient:
120 Hz spent about 0.33 seconds in partial support, versus 0.058 in the baseline.
A single endpoint improvement would conceal those changes in contact behavior.

### Most defensible direction

For a fixed plane and a wheel initially on its surface, temporarily ignore
gravity, grip, chassis reconstruction, and contact-boundary crossings. Let `h`
be elapsed time in authored updates, `c = cos(slope)`, `D` the original
angle-dependent divisor, and `v_n` incoming normal velocity. Predicted normal
penetration is then approximately `v_n * h`. Java changes vertical velocity by
`-penetration / D`; vertical velocity contributes `c` times that amount to
normal velocity. At one authored update, this gives the scalar recurrence:

```text
r = 1 - c / D
v_n_next = r * v_n
```

Under these restricted assumptions, the partition-independent extension is:

```text
v_n_after_h = r^h * v_n
vertical_velocity_correction = -(v_n / c) * (1 - r^h)
```

The experimental retention variant estimated `v_n` from penetration divided by
`h`, preserving the one-update coefficient. It reduced the upward-velocity gap
but did not resolve forward speed or support transitions. Existing penetration,
gravity, and wheel reconstruction violate that simple estimate; this is a
candidate time model, not a proven replacement for the full ramp solver.

The next useful derivation should include forcing rather than scaling damping
alone. For example, an isolated authored affine recurrence `v_next = r*v + b`
has extension `r^h*v + b*(1-r^h)/(1-r)` for `0 < r < 1`, with the `r = 1`
limit `v + b*h`. That illustrates how gravity and damping must be extended
together; the full solver's `b` has not been derived and must not be assumed.

Before choosing a production tweak:

1. Qualify the fixed-plane response at several angles, speeds, initial normal
   velocities, and partial-step contact-entry phases against original-rule
   updates. Measure support duration, wheel velocities, and angular response.
2. Derive the coupled velocity and chassis-alignment behavior. The original
   `acos(length/rest_length)` response is nonlinear; multiplying the resulting
   angle by `h` does not generally extend the same positional correction.
3. Validate repeated subdivision of a stable contact interval, then incline
   seams, ramp exit, and landings. Contact events may occur at different sample
   times; they must retain their original meaning.
4. Use the complete stage-26 jump as an integration check after the local laws
   are justified, without compensating its endpoint or suppressing resets.

## Java alignment baseline restored (protocol 29)

The production solver no longer selects geometric fitting for ramp/wall contact.
It uses Java's compression candidates, integer narrowing, stronger-pair selection,
and signs in all cases. The existing elapsed-time conversion of the chosen
increment remains visibly separate. The unused fitting helper and its tests were
removed. A new test compares source and nearly-source intervals on both tracker
rotation axes so that a different constraint solver cannot silently reappear.

This restores that part of the Java algorithm, not complete unmodified Java
behavior in configured execution. The remaining time/numeric adaptations are
listed in [the audit](physics-audit.md). The exact reference path and its Java
fixtures remain unchanged. Protocol 29 avoids connecting incompatible builds,
including the short-lived protocol-28 projection experiment.

The restored full-speed unprotected approach/trick jump lands at z=46,125.25 at
20 Hz and z=47,898.12 at 120 Hz; their travel from z=16,000 differs by about 5.9%.
That difference is unresolved. The stage-26 advanced-driver completion test now
fails at 30 Hz; its assertion remains intact. Its previous success depended on
the former physics behavior, so it must not be used to retune the restored solver.

## Multi-scenario qualification

The [follow-up qualification](ramp-qualification.md) compares nine scenarios at
five configured rates with the exact source-step path. The eight initial
candidates were not enabled because their complete-jump results remained mixed.
That is not a component-level rejection: the [local response work](ramp-local-response.md)
now separates contact-law qualification from chassis and landing integration.
The restored production physics is unchanged.

## Reconstruction simplification (protocol 31)

Chassis reconstruction now scales its original anchor offset using the average
of the tick's two orientations. The angular integration/subdivision machinery
and unused experimental contact solver were removed. Java's compression
candidates, support/speed-reset rules, slope projection and restitution are
unchanged. Gameplay verification favors similar handling and bounded sampling
error rather than exact trajectory equality; see [physics](physics.md).
