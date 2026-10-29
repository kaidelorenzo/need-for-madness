# Short ramp response tests

Historical investigation: measurements and proposed next steps belong to the
revisions recorded below. Use the [current testing and playtesting workflow](physics-testing.md)
to decide what to investigate; cross-rate agreement is not an acceptance target.
The later [ramp-contact investigation](ramp-contact-ownership.md) adds an independent
Java entry fixture and corrects stale flat-ground snapping in the current model.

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
48, 96, or 193 ms. Configured steps target 30, 60, 120, 240, 480, and 960 Hz; only the last
measurement step is shortened to reach the identical end time. The 480/960 Hz
steps are diagnostic-only refinements; launch configuration still supports
20–240 Hz. This avoids
confusing a different sampling time with a physics error. The report runs 378
configured windows and 63 original-rule reference windows. It exercises the
real simulation schedule, not a second movement implementation.

It reports absolute position error (legacy units, presented as centimetres),
RMS error over all 12 wheel-velocity components (authored velocity units), circular
pitch error (degrees), scalar speed error, and whether full-support flags differ.
`REFINEMENT` rows compare each pair of successive configured rates over the same
duration and initial state. This measures timestep convergence separately from
agreement with a coarse Java update. A justified conversion may worsen that
coarse comparison while converging more consistently as resolution increases.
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

## Follow-up: compression falls back to minimum rotation

The protocol-31 investigation identifies a specific feedback problem on the
steeper sections, rather than a uniform takeoff-speed multiplier. Reproduce it
with the command above: the report now begins with `APPROACH` rows from independent
source, 20, 120 and 240 Hz approaches. These use ordinary power decay and no trick
input. The existing `LOCAL` rows still use protected power and identical starting
snapshots. Position samples are the first tick beyond each landmark; the report
prints their actual position and time. `reset` rows identify updates entered with
full support and `skid == 2`, before Java's horizontal speed reconciliation.

At 1.5 seconds into the unprotected approach, the two configured runs are almost
at the same position, so this comparison is not an arbitrary post-ramp sample:

| Observation | 20 Hz | 120 Hz |
| --- | ---: | ---: |
| Forward position | 24,209.30 cm | 24,207.66 cm |
| Chassis pitch | 66.42° | 22.83° |
| Largest minus smallest vertical wheel velocity | 23.46 | 226.09 |
| Full support | yes | no |

The source-step path also makes large pitch corrections on this section. It is
not smooth rotation that the higher rate should reproduce point for point; the
problem is that high-rate alignment falls behind while wheel velocities separate.

Temporary instrumentation of the actual projected wheel points confirmed why.
At 120 Hz, around z=22,938, the front/rear length ratio is 0.94268 and Java selects
19 degrees, which the port scales to 3.29 degrees. After a few such updates, near
z=23,081, the ratio exceeds one: the wheel pair is stretched rather than
compressed. Java's [candidate rule](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274)
then selects its signed one-degree minimum instead of an `acos` correction.
The one-degree response accounts for 36 of the 41 instrumented ticks between
z=22,900 and 24,500. At 120 Hz that contributes about 0.173 degrees each tick, or
20.75 degrees per second, while the front wheel's vertical velocity becomes much
more negative than the rear's. In the 20 Hz trace, compressed geometry continues
to produce large corrections of both signs, including +18, -20 and +34 degrees.
The diagnostic instrumentation was removed; the retained report exposes the
resulting pitch, wheel-velocity spread, support and reconciliation history.

This establishes a mechanism, not a complete causal proof or a new response law.
In particular, the minimum response also operates without contact in Java; it
must not be multiplied globally to make the ramp look right. Speed resets are
consequences of the changed support history and remain unchanged.

### Small conversion experiments

All temporary runtime changes were removed after measuring the short windows,
nine-scenario ramp report and simulation tests. No expectations were changed to
accept them. Results below use mean 120 Hz position error over the 21 shared
starting states; distances are centimetres.

| Temporary change | After one authored update | After four authored updates |
| --- | ---: | ---: |
| Unchanged solver | 28.11 | 47.12 |
| Multiply slope velocity correction by elapsed time | 25.30 | 58.32 |
| Scale only the existing-penetration contribution by time | 25.11 | 58.56 |
| Multiply selected rotation by square root of elapsed time | 28.86 | 52.12 |
| Apply compressed rotation immediately; time-scale the minimum | 34.62 | 83.98 |
| Immediate compressed rotation plus time-scaled slope correction | 32.39 | 79.05 |

The plain time-scaled slope response reduces the unprotected 20/120 Hz forward
velocity gap from about 11% to about 2%, but changes 120 Hz upward launch velocity
from 240.85 to 167.07, versus 236.57 at 20 Hz. Its complete travel difference grows
to roughly 16%. That is not a sound improvement. Immediate compression alone
looks close in the single 120 Hz jump but overturns the car at 240 Hz. Combining
it with either simple slope conversion does not resolve the local rotation
errors; the existing-penetration combination also overturns at 120 Hz.

Keeping fractional compression candidates had almost no effect on the 120 Hz
short-window error and changed the 20 Hz approach/contact history substantially.
It does not address the stretched-wheel fallback. Candidate narrowing therefore
remains as in Java.

The next useful change needs to address the coupling of projected wheel geometry,
vertical response and the angular increment. A larger minimum, suppressed speed
reset, or a multiplier chosen for one landing distance would conceal that issue.
Qualify a simple interpretation of that coupling first; these measurements do
not justify enabling any of the attempted replacements.


## Coupled scaling review and reconstruction endpoint (protocol 32)

The earlier table is not a list of individually disproven conversions. It records
incomplete configurations. In particular, source-rate agreement alone cannot
identify the correct continuous model: the Java solver itself takes large,
oscillating orientation steps. Short component behavior, progressively refined
timesteps, contact history and integrated gameplay all matter.

The follow-up tested changes together: immediate compression geometry with
spring-rate or affine contact response; wheel-pair direction deflection with
those responses; and both families with revised reconstruction and gravity
integration. The review also tested compensating the position-before-grip
ordering alongside geometric rotation and spring response. Gravity's isolated
recurrence extension does not, by itself, qualify the timing of all combined
forces. Direction deflection improves local pitch and wheel-velocity errors
in several configurations but changes source-like landing rebound significantly.
A contact force and angular response evaluated in authored units improves several
combined error averages but still fails landing/half-pipe behavior. These remain
unqualified interpretations, rather than evidence that every component is wrong.
No experimental response implementation or alternative solver is retained.

One concrete mismatch in the existing adapter has been corrected. Chassis
reconstruction used the final pitch/roll, but its translation-offset correction
averaged the starting orientation with an intermediate pose **before** contact
alignment and ground snapping. Both now use the final physical orientation.
The original Java reconstruction, offset formula, integration factor, discrete
inversion flag, source compression and contact response are unchanged. This is a
correction to the adapter's endpoint, not a new contact law or fitted coefficient.

Mean 120 Hz position error over the 21 source snapshots changes from 28.11,
37.07 and 47.12 cm to 27.56, 36.25 and 43.12 cm after one, two and four authored
updates. Pitch and velocity errors remain mixed; the stretched-wheel problem is
not solved. The unprotected approach with trick input beyond the ramp changes
its 20/120 Hz travel difference from about 18.35 m (6.1%) to 15.38 m (5.1%).
The pure-flight, inversion, angled-landing and half-pipe checks retain their
acceptance bounds. Rust trajectory recordings and replay checksum change;
Java fixtures do not. Protocol 32 separates incompatible simulations.

## Shared-state landing qualification

```sh
cargo test --locked -p nfm-sim shared_state_landings_settle_across_tick_rates
cargo test --locked -p nfm-sim report_short_landing_rates -- --ignored --nocapture
```

The landing cases run the real ECS simulation, with no renderer or replacement
contact implementation. Nine initial poses cover level, front/rear-first,
side-first and combined-angle drops. The Rust source-step path captures the last
state before first contact. Every configured run restores that complete state,
including wheel velocities, controls, geometry and RNG, rather than independently
arriving at a different impact state. All use neutral input.

The ordinary test exercises 20, 30, 59, 60, 120, 144 and 240 Hz: 63 equal-state
landings. After approximately four seconds, every case must have full and wheel
support, both orientation axes within ten degrees of a flat orientation, and
vertical wheel velocities below one authored gravity increment. Finite-state
checks accompany those physical conditions. These assertions check settling;
they do not claim matching rebound or trajectory.

The optional report measures one, two, four and eight authored updates after
the common pre-impact state, clipping only the last measurement step. It prints
position, wheel-velocity RMS, pitch, roll, speed and full-support differences:

- `LANDING`: configured run versus the original-rule Rust reference path.
- `LANDING_COARSE`: configured run versus configured 20 Hz.
- `LANDING_REFINEMENT`: configured run versus the preceding rate in
  20, 30, 60, 120, 240, 480, 960 Hz order. The final two are diagnostic-only.

This separates source fidelity, the actual 20/120 Hz symptom, and convergence.
It also exposes roll errors which a pitch-only ramp report cannot detect.
The reference states are not newly collected Java fixtures; the existing Java
oracle remains a separate check of the source-step implementation.

### Coupled model results

The investigation compared relative-wheel-velocity angular rates, signed geometric
deflection, compliant position/velocity response, penetration-derived constraint
velocity, and retained angular response. Each was tested with related contact
conversions where appropriate. The response-memory experiment also checked
physical angle coordinates across inversion and retained the original coarse
response; neither extra state nor experimental solver code is enabled.

For example, after four authored updates (about 193 ms), these are mean absolute
differences between configured 20 and 120 Hz over the nine shared landing states:

| Temporary model | Position (cm) | Wheel velocity RMS | Pitch (degrees) | Roll (degrees) |
| --- | ---: | ---: | ---: | ---: |
| Current solver | 37.09 | 10.34 | 6.42 | 4.65 |
| Relative-wheel-velocity angular rate | 68.00 | 9.17 | 6.40 | 16.81 |
| Signed wheel-pair deflection | 38.98 | 9.22 | 5.32 | 11.37 |
| Angular response with memory | 33.35 | 6.10 | 4.41 | 11.07 |

These are incomplete models, not individually disproven components. The response-memory
model improves three measurements but needs a consistent roll response and
fine-step behavior before activation. The velocity model reduces several source
errors as well, yet does not reduce the actual configured-rate position gap.
Adding spring-rate or constraint-velocity conversions did not complete those
models; some combinations fail half-pipe climbing or overturn on the ramp.

A separate hard-impact interpretation applies compression rotation immediately
when a wheel newly crosses a horizontal contact skin with incoming velocity,
while retaining rate scaling elsewhere. It improves several landing measurements
and preserves the ramp takeoff velocities. However, the steep combined landing's
20/120 Hz roll difference at 193 ms grows from 22.23 to 75.96 degrees. That is a
specific coupled-response problem that aggregate position improvement conceals.
The prototype was removed; no impact thresholds, source rules, acceptance bounds
or trajectory recordings were changed to admit it.

The remaining work is still the coupled model: distinguish angular motion carried
by wheel velocities from geometric contact correction, and integrate both with
the same position/velocity timing. Changing just the compression multiplier,
restitution, or speed reset is not supported by these results. The source's
integer candidate selection, minimum drift and inversion signs remain the
production baseline while that interpretation is qualified.


## Flat-to-incline transition: isolate the first 96 ms

```sh
cargo test --locked -p nfm-sim report_incline_transition -- --ignored --nocapture
```

This smaller reproducer starts Tornado Shark level on the global floor, with its
front axle 10 cm before a 30-degree incline meets that floor. All wheel forward
velocities and scalar speed start at 200 legacy units; steering and throttle are
neutral, power is protected, and heading is zero. Each clock restores the same
complete initial state. A second track without the incline checks that the fixture
stays level on the floor. The report samples every actual update for two authored
intervals (96.364 ms), clipping only the final measurement step. `source` is the
original-rule Rust path, not a new Java fixture.

At the end of this short window, the protocol 32 solver gave:

| Clock | Pitch | Front/rear vertical velocity difference |
| --- | ---: | ---: |
| Source interval | 30.00 degrees | 48.59 |
| 20 Hz | 31.06 degrees | 49.17 |
| 60 Hz | 14.11 degrees | 90.38 |
| 120 Hz | 14.47 degrees | 122.88 |
| 240 Hz | 12.89 degrees | 161.00 |
| 960 Hz (diagnostic only) | 8.28 degrees | 165.34 |

Velocity differences use Java's centimetres per authored interval. This exposes
an early contact problem without including the rest of the ramp, air controls,
power loss, or landing distance.

### What the short trace establishes

Java's first source update shortens the front/rear wheel-pair span from 202 to
175.04 cm. Its compression formula produces 29 degrees, close to the actual
projected pair tilt of about 28 degrees. In the first 120 Hz update, the span is
196.14 cm: the same formula produces 13 degrees, while the pair itself tilts only
about 3 degrees. The current adapter multiplies the 13-degree candidate by the
0.173 timestep fraction. Flat-ground snapping then clears that first small turn.
Later, the front/rear velocity difference stretches the pair beyond its authored
length, causing the compression calculation to select its one-degree fallback.

The compression formula is nonlinear: `acos(1 - epsilon)` behaves approximately
as `sqrt(2 * epsilon)` for small compression. Measuring a different amount of
wheel deformation at a shorter interval and then scaling the resulting angle
linearly does not simply reproduce the same response more frequently. This does
**not** establish a universal square-root timestep multiplier: deformation also
contains projection, relative wheel motion and previous reconstruction feedback.

Removing flat snapping while slope contact is present changes the final 120 Hz
pitch from 14.47 to only 15.17 degrees. It is a secondary effect, not the main fix.
That diagnostic ablation is not enabled.

### Focused conversion checks

A temporary geometric-direction model rotates the chassis by the actual change
in wheel-pair direction. Every tested rate reaches 30 degrees in the simple
incline window. At 120 Hz, the vertical velocity difference falls from 122.88 to
33.93 units, closer to the source's 48.59. Body-position disagreement remains
about 19 cm. This is useful evidence that orientation feedback is involved.

However, replacing compression with geometric alignment changes the contact law,
including Java's exaggerated rebound. Checking roll in the final pitch frame
rather than the initial frame does not cure this: the steep rear-first landing
still violates the existing rebound bound, and the adapted response no longer
approaches the source response near a timestep fraction of one. It is not a
qualified replacement merely because this incline's pitch becomes correct.

A second temporary model extrapolates the deformed wheel points to one authored
interval before calling the unchanged Java compression calculation. It retains
the source calculation but makes the 120 Hz result worse: only 2.86 degrees after
96 ms, and several landing-settling checks fail. Extrapolating an already
projected pair also magnifies stretching; it is not a consistent way to normalize
the measurement.

No production physics, source rules, acceptance bounds, protocol version or
trajectory recordings changed in this investigation. The narrower result is
that the orientation adapter's input and output cannot be treated as independent
rate conversions. A further model needs to account for the wheel-pair deformation
and its velocity/reconstruction feedback together, while retaining the source's
non-geometric angular response. Neither immediate geometric alignment nor a
multiplier fitted to the final pitch is justified by these checks.


## Protocol 33 playtesting baseline

The agreed baseline keeps Java's compression calculation, integer narrowing,
strongest-pair selection, velocity-derived signs and inversion handling.
Compression-derived rotation is applied directly on every simulation tick.
Only the fixed one-degree fallback is scaled by elapsed time. Candidates retain
which branch produced them: a compression candidate narrowed to one degree must
not accidentally receive the fallback's time scaling. Pair selection uses the
original magnitudes before that conversion.

No slope-force, grip, restitution, ground-snap, support-transition or
reconstruction rules change here. The exact source-step behavior and all 35 Java
reference groups remain unchanged. Protocol 33 prevents mixing this simulation
with the previous network version; the fingerprint encoding stays at v10.
Trajectory recordings and the canonical replay digest are updated deliberately.
The full-jump test now allows landing anywhere within its existing eight-second
simulation window, rather than requiring the previous baseline's 4.5–5.5-second
landing times at every rate.

The small incline report now reaches 29.96 degrees at 20 Hz and 29.62 degrees
at 120 Hz after 96 ms, versus the source's 30 degrees. This is an observation,
not a new acceptance target or proof of equivalent contact response. Position,
wheel velocities and full-jump behavior still vary. Further tuning should follow
playtesting for meaningful handling problems, while simulation tests continue
to check settling, finite state, source behavior and deterministic rollback.

At the time of this baseline experiment, `expanded_driver_finishes_stage_26`
did not finish at 120 Hz within its ten-minute limit. Subsequent AI changes have
resolved that completion regression: it passes at 30/120 Hz on `b631226`.
The [2026-10-21 review](physics-ai-review.md) records current measurements;
the values above describe the historical physics experiment.
