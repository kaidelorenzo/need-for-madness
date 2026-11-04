# Physics foundation: state, clocks and source operators

Current model: **v86 / protocol 129**. This page defines the implementation
contract. [Physics testing](physics-testing.md) explains how to check it.

## Option ownership

The [current option audit](physics-options.md) separates timestep adaptation
from independently reproduced source-defect repairs. The base port retains
Java's decisions with deterministic math, fractional live state and obvious
elapsed-time conversions. `experimental_scaling` owns additional numerical
interpretations and discrete-operator adaptations with demonstrated subdivision
failures. `java_bug_fixes` owns qualified source repairs. Both default on; no
third flag is added. `scheduled_roughness` remains a separate disturbance clock.

## State and units

A race advances on agreed fixed ticks, independently of presentation. One
Java update is the authored time unit. Each configured tick covers
`h = (1100 / 53) / tick_hz` authored updates; `Step.authored_dt` names that
positive duration explicitly. It is not a general correction-strength factor.
Spatial units are authored centimetres, with Y down. The world adapter changes
coordinates for gameplay/rendering; conversion does not feed back into physics.

| State | Meaning |
| --- | --- |
| `scx/scy/scz` | Source response channels in cm/authored update. They drive virtual probe travel and the authored angular response; they are not four physical masses with an inertia tensor. |
| Mean channel velocity | Passive translation before geometric corrections and commanded air translation. |
| `speed` | Scalar drivetrain demand; grip transfers it into physical channels with a bounded rate; source contact handoff synchronizes it to wheel speed. |
| `pxy/pzy`, `body.xz` | Physical roll, pitch and heading, in degrees. |
| Air-control components | Authored control rates, integrated over elapsed time. |
| `body.xy/body.zy` | Source followed-body angles, read by rendering, collision and deformation. These are deterministic simulation state, distinct from render interpolation. |
| `Integration` | Saved elapsed clocks, roughness phase, grip-sample validity and previous wall contact. No second position, angular momentum or persistent wheel geometry. |

The car has one persistent model origin, its physical orientation and the
source's followed-body angles. Each movement pass constructs fresh rigid
anchors, advances temporary probes, resolves contact, derives rotation and
reconstructs the next pose. Temporary probes may deform as in Java. They do not
have to reproduce the instantaneous derivatives of the reconstructed rigid
anchors: the source is an ordered arcade response model, not a rigid-body solver.

This preserves Java's temporary-probe architecture. The alternative persistent
patch is saved on `experiment/persistent-impact-patch` at `f14b9c7`. Its improved
combined-angle rebound did not establish a lifetime or reconstruction rule;
its pending mask and release/reset logic are removed from the current engine.
The peak-reference response is preserved there too. No additional flag is added.

## Operators and ownership

The source sequence stays visible in `legacy_physics/movement.rs`, `collision.rs`
and `stunts.rs`. ECS ownership and ordering live in `race`; the numerical
operators use plain Rust values without I/O or a game loop.

1. Apply directed car interactions in stable roster/pair order.
2. Update drive demand, steering and air-control state.
3. Construct temporary probes; apply gravity and predict free travel.
4. Apply source-order supported grip and scheduled roughness assignments.
5. Project contacts geometrically; apply rebound events and slope feedback.
6. Evaluate the authored angular response, reconstruct the model origin, then
   reapply an encountered floor to the rebuilt anchors under `java_bug_fixes`.
7. Evolve the followed-body angles used by source collisions and rendering;
   update stunt, power, repair, recovery and destruction state; save the tick.

The engine retains this ordered splitting. It does not introduce a hidden
20 Hz loop, event-batching deadline or replay-dependent correction. All saved
state and RNG participate in deterministic restore/replay at a fixed configuration.

### Timed motion and relaxation

`legacy_physics/rates.rs` contains stateless elapsed-time operators:

- Constant rate: `change = rate*h`.
- Constant acceleration with an endpoint velocity: `travel = v_end*h - g*h²/2`.
- Proportional retention: `remaining = r^h`.
- First plane entry: solve `depth + velocity*t + acceleration*t²/2 = 0`, returning
  no event for an unreachable trajectory, including zero-acceleration cases.

Source-sized ordinary execution retains Java kick/drift and narrowing. The
experimental path uses instantaneous velocities and constant-acceleration travel.
This intentionally differs from the coarse trajectory even at `h=1`; velocity
has the same zero and units everywhere. There is no half-gravity velocity offset
or geometric displacement written back as a new velocity.

Bounded grip, steering/control buildup, heading slew and elapsed bookkeeping
remain rates/durations. Integrated state-dependent rates use the actual step;
nonlinear evolution need not be identical under subdivision. Exact composition
is required for the constant-rate and affine operators where it follows from
their stated laws, not for every coupled game trajectory.

The source bank terms are repeated additions to the followed angle and model
height. Both use the same elapsed-time conversion after source quantization;
scaling the angle but adding a full height increment every tick was inconsistent.
This remains a kinematic source input, not momentum added to wheel channels.

### Followed-body response

Java's physical near-flat classification resets its followed body angles too.
That reset is retained. The source half-error-plus-two-degrees follower advances
in authored time: its remaining error is `max((abs(error)+4)*2^(-h)-4,0)` after
`h` authored updates. This is the fractional iterate of Java's affine recurrence,
not an additional smoothing setting. Applying the entire recurrence at every
fine tick made the visible body converge faster as the tick rate increased.
The elapsed-time conversion applies independently of physics flags; source-step
fixtures retain original integer narrowing. `java_bug_fixes` separately repairs
the independently observed at-rest follow guard and full-turn alias handling;
it does not bypass the physical reset.
Body angles also feed collision and damage geometry, so changes here require
source evidence even when their motivation is visual. Render interpolation is
separate. The [native evidence review](physics-test-contracts.md#native-candidate-review)
distinguishes these cases from the removed follower-preservation policy.

### Grip heading samples

Java's `txz` stores the heading from the last **grip update**, not necessarily the
last simulation tick. Its penalty at [Mad.java L703](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L703)
uses this retained difference; the sample is refreshed only within the supported
branch at [L845](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L845).

The experimental extension normalizes consecutive grip samples by `h`, retaining
the same authored turning-rate input as tick duration changes. After any skipped
grip pass, the next sample retains Java's finite accumulated heading error. That
error is not divided by one short tick: a ten-degree aerial turn previously
became a 57.8-degree reference-update penalty at 120 Hz and 115.6 degrees at
240 Hz. It now remains ten degrees on the first supported sample.

One saved Boolean records whether the preceding experimental movement pass ran
grip. It is sampling validity, not a collision episode or a new force. Unsupported
passes invalidate it, and normal consecutive-sample conversion resumes after
reacquisition. The original `txz` update stays in its Java location. Updating it
while airborne would erase source landing behavior; averaging the difference
across an added flight timer would also reinterpret the source input.

At an authored duration of one, both cases return exactly Java's heading
difference. Ordinary comparisons keep their raw source input at every rate.
The validity flag participates in snapshots and hashing. Unit checks cover the
consecutive-sample law, skipped intervals and native/source identity; a real
movement-schedule fixture checks prescribed ground/air/ground transitions and
replay at 21/60/120/240 Hz. This corrects a Rust clock-conversion error and changes
no contact geometry, restitution coefficient or angular-response curve.

### Geometric corrections and discrete responses

Contact skins, tracker envelopes, projection depths, support normals and model
anchors are lengths or geometry. Projection remains unscaled. Exact inversion
of the rotated anchor centroid corrects the asymmetric model origin; it is a
coordinate operation, not a force or a bounce-strength term.
The [Java evidence audit](physics-test-contracts.md#independent-evidence-for-the-java-bug-fix-branches)
lists independent source reproducers; the [option audit](physics-options.md)
separately identifies unqualified candidate repairs.
The [partial-support grip correction](partial-support-grip.md) distinguishes the
historical driving latch from current support for each wheel. With
`[race] java_bug_fixes = true`, tyre correction only affects supported,
non-separating channels, retaining the same grip rate and target. Disabling that
option keeps Java's whole-car correction, independently of `experimental_scaling`.
Both options default on and participate in shared configuration and fingerprinting.
The [floor-rebuild repair](floor-rebuild-repair.md) additionally applies the
minimum normal translation after rigid reconstruction reintroduces an encountered
floor violation. It adds no impulse or velocity change and is independent of
the duration extension. The inverse preserves the projected centroid before
this separate physical constraint. The exact source step disables both. This is an intentional source-behavior repair,
not a duration conversion. The option also gates the independently reproduced
[Java contact-direction error](contact-reentry.md#source-direction-bug-and-independent-flag-v75),
on both ordinary and experimental motion. All other geometry-policy changes
are also gated by this option, with qualification recorded separately. The
[origin-drift repair](contact-reconstruction.md#missing-ground-contact-source-origin-drift-v76)
also places the exact rotated-anchor inverse under this flag. Source fixtures
retain Java's approximate inverse; experimental scaling alone does not repair it.
The [re-entry fix](contact-reentry.md) directs contact turns from the actual saved
rigid pose, rather than the deformed free probes. It fixes a direction reversal
already visible at native and 20/21 Hz durations, without changing angular
magnitudes or restitution.
The [contact reconstruction audit](contact-reconstruction.md) derives the
centroid and per-wheel residual contracts, including why partial projection can
leave overlap after rebuilding in both source and experimental paths. Its three
new checks cover analytical one-/two-probe cases and the actual next-tick boundary;
the audit adds no runtime correction or physics-version change.

`legacy_physics/impacts.rs` applies the source horizontal rebound only to an
arriving positive channel. It accepts no duration. The source impulse multiplier
is `1 + restitution`; the outgoing response is `v - abs(v*multiplier)`. A
separating channel is unchanged. Damage and momentum-transfer magnitudes remain
unscaled, including their source thresholds and random draws.

The unconditional `lift` in `Mad.colide` is distinct: it accumulates on every
overlapping-pair sample even with no relative horizontal motion. Experimental
execution interprets this sustained load as an acceleration integrated over
contact duration. Conditional momentum transfer and its `revlift` remain discrete
source responses. This classification preserves source-sized strength while
avoiding a stronger continuous load merely because more ticks sample it.

### The complete slope controller

`legacy_physics/slopes.rs` owns the pure velocity-feedback calculation. For a
fixed position-error input `s`, upward normal component `c`, and source divisor
`D`, Java's zero-gravity authored recurrence is:

```
r = 1 - c/D
v_next = r*v - s/D
v_target = -s/c
v(h) = v_target + (v_initial - v_target)*r^h
```

Time and source coefficients here use authored-update units. Damping and its
position-error target are the same affine controller. Both must follow its
clock; adding a full `s/D` kick on every fractional tick is a different operation.
Position projection stays independent and unscaled. Constant gravity is
integrated with the damping, using only the time after actual plane entry.
The correction is unilateral: it cannot pull a separating probe into a ramp.

This fixes a structural inconsistency, not a measured bounce target. With
`c=0.5`, `D=1`, `s=5`, `v=20`, one authored update produces `5`. The former split
clock produced `1.464466` when divided into two steps. The current affine flow
produces `5` for subdivisions 1/2/6/12/24 without changing any coefficient.
For source planes without `0 < c/D < 1`, the real-valued relaxation model does
not apply; their original response remains an explicit fallback.

### Angular response and contact geometry

The experimental angular controller measures **squared shortening over the
actual tick** before applying Java's nonlinear compression curve. For rest
span `L`, initial vertical pair separation `dy`, relative channel `u` and authored
duration `h`:

```text
Q(h) = -(2*dy*u*h + u²*h²)/L²
free_normalized_shortening = Q(h)/h
Phi(q) = asin(sqrt(clamp(q, 0, 1)))
turn = h * Phi(free_normalized_shortening)
```

This scalar conversion preserves the unrounded native response at h=1 and has
a defined small-step limit. Extrapolating the displacement vector to a whole
reference update could cross its minimum length and report stretch, suppressing
a compression that actually occurred. The new clock does not measure a maximum
along an invented trajectory or introduce an angular cap. The clamp is the
original compression curve's geometric domain.

For actual start/free/geometrically-repaired/projected edges, define
`q(E)=1-|E|²/L²`. Contact supplies:

```text
q_contact = q(E_geometric) + (q(E_projected)-q(E_geometric))/h
```

When contact changes an edge, that scalar owns its total compression response;
the free/contact diagnostic contributions compose to the same total. The free
analytic expression avoids world-coordinate roundoff, and must not be combined
with a second independently rounded free-angle subtraction. With no contact
change, the free expression supplies the response. Pre-existing geometric
repair contributes to the controller's target; projection itself is unscaled.

Pair arbitration, the exact equal-outgoing-channel guard, inversion handling and
the original one-degree unequal-channel fallback remain. Experimental scaling
integrates that existing minimum as an authored angular rate; the replacement
size-relative weak response has been removed. The `java_bug_fixes` direction override compares
the same normalized scalars, then turns toward the actual projected edge from
the saved pose. The ordinary/source calculation is unchanged. See the
[playtesting follow-up](grapefruit-playtest.md#retained-squared-shortening-clock-v79)
for native-boundary, local-limit, actual-landing and replay coverage. The earlier
[rotation-clock audit](landing-rotation-clock.md) describes the superseded
vector extrapolation; its source-order and geometric-direction findings remain
relevant.

There is no shared-plane orientation fit. Contacts use the source-shaped temporary
probes and qualified contact-direction repair. The separate floor-clearance
repair preserves orientation while resolving rebuilt overlap. No permanent probe
offsets, inferred angular velocity, fitted bounce gain or angular ceiling exists.

### Randomness and events

Roughness assignments are source velocity targets, not accelerations. The
explicit scheduled-roughness option emits complete ordered groups on their
authored disturbance clock; ordinary movement and contact still run every tick.
Zero-mean visual angular rocking uses random-walk variance proportional to
elapsed time. Source random draws remain part of saved deterministic state;
matching trajectories or RNG positions across different tick rates is not a
contract.

## Confidence and remaining work

[Actual-track playtesting](grapefruit-playtest.md#retained-squared-shortening-clock-v79)
identified an experimental extrapolation error. The squared-shortening clock
now retains actual short-tick compression, improving 120 Hz ramp launch height
and visible landing intrusion without changing contact impulses. Remaining
240 Hz deficits and visual-pose/terrain clipping are still unqualified.


The contract and unit properties justify the extension. Simulation traces can
then identify implementation mistakes, missing interactions and gameplay
problems; a closer endpoint cannot establish the model's correctness.

Seventeen focused operator tests cover rate/flight/retention composition, finite
plane-entry times, the affine slope recurrence, separating rebound, sustained
contact-load duration, and unchanged transfer strength/damage/RNG. In total,
**63 component checks pass**, including source boundary fixtures. Four source
integration checks, seven rollback/replay checks and strict Clippy pass.
The uncorrected canonical replay keeps its original physical trajectory; its new
fingerprint includes the additional false sample-validity marker. Omitting
only that marker reproduces the preceding golden fingerprint.

The simulation unit suite now reports **340 passes, zero failures and 69 ignored
reports** with `legacy-oracle` enabled. The [component review](failure-component-review.md)
records the earlier AI and test-contract findings. Model v75 additionally repairs
a source contact-direction error under `java_bug_fixes`. A pinned Java fixture
reproduces the local wrong-way turn; a frozen actual-simulation state and exact
replay prove that the repair changes its direction without changing projection,
impulses or candidate strength. Model v76 separately fixes the source origin
inverse, removing repeated uncommanded translation. Angular clock adaptations
remain experimental.
Java source fixtures, AI integration, same-rate rollback and strict workspace
Clippy pass.

Whole-game qualification remains unfinished. The landing targets now pass:
`landing_sweep` has 13 passes and `landing_matrix` has eight, each retaining two
ignored reports. Both neutral sweeps complete all 5,208 trajectories without a
gross-motion alarm and with first contact at the tick predicted by their declared
gravity integrator. The ordinary sweep previously reported 226 motion alarms and
304 incomplete drops; the source bug repairs addressed those defects.

Before v81, rigid-anchor overlap was observed in 3,020 ordinary and 4,166
experimental cases. These are historical observations, not current v81 counts. Its first occurrence, peak and sampled duration are reported with the
same 0.1 cm cutoff, rather than asserting an unsupported universal rigid-corner
constraint. Phase tests separately check projection, restitution, centroid and
velocity preservation, with 84 additional mirrored/overturned/steep cases.
No physics or motion threshold changed in this test-contract review.

The stage-26 Nimi touchdown motion alarm now passes: the experimental body
follower no longer gets bypassed by physical near-flat classification. The full
simulation/content check now passes, including the stage-26 AI finisher at
30/120 Hz after reserving waypoint capture tolerance in AI detour planning.
This navigation correction changes no physics or preset parameters. A stale
Rust source-recording checksum was separately audited and refreshed; all 549 old
hashes were recovered after removing only later-added constant encoding fields.
See the [current test contracts](physics-test-contracts.md#full-check-status).

The [floor reconstruction follow-up](contact-reconstruction.md#saved-floor-failures-source-and-high-rate-decomposition)
compares all-four and staggered landings phase by phase with Java and splits
saved finer-rate residuals into rotation, relative travel and projection. Those
source-derived residuals are distinct from the wrong-way contact turn. The
[direction follow-up](contact-reentry.md#source-direction-bug-and-independent-flag-v75)
freezes that actual motion failure and explains the separate repair. Remaining
visual clearance and bounce feel still need focused playtesting.

The current architecture is a source-shaped arcade extension. Complete landing
feel, finite-wall response, physical/visual collision feedback and repeated
momentum-transfer behavior still need work. The archived
[v67 landing report](experimental-landing-handoff.md) and earlier endpoint tables
describe different implementations and must not be presented as current results.

## Wall entry repair (v82)

Bug-fixed wall checks now start from the physical pose before steering or
aerial rotation, and solid cardinal faces remain eligible after slope contacts.
See [wall entry repair](wall-entry-repair.md) for reproductions and scope.
The wire format remains unchanged; the physics agreement fingerprint advances.

## Behavior ownership audit (v83)

Wall geometry/pressure/rebound, speculative-contact eligibility, current-support
checks, support-plane fitting, stale flat-contact rejection, weak-response
regularization, air-control guards/bounds, bounded drive handoff, followed-body
policy and identical-car collision tie-breaking are gated by `java_bug_fixes`.
These policies no longer come from `experimental_scaling` or the unguarded base
port. Source phase fixtures are unchanged. New Java fixtures reproduce air-control
release/overshoot and exact collision ties; matrix tests verify that enabling
scaling alone does not silently repair wall or control rules. The fingerprint
is v83 because non-default flag combinations change; the wire format is unchanged.

## Unsupported policy removal (v84)

The native evidence audit led to removing the full support fit, size-relative
weak minimum, saved drive-grip budget, early whole-car support-latch clearing,
approach-only horizontal skin and preserving the visual follower across physical
snaps. Their helper code and saved budget state are removed. This is deliberately
not compensated with new tuning. Native Java fixtures and same-rate replay remain
the foundation; high-rate small-rebound capture and drivetrain handoff need new,
explicitly justified extension work. See [the current work plan](current-work-plan.md).

## Race timing (v85)

Progress stores elapsed driving ticks, lap-start ticks and the fastest completed
lap. These reset with the seeded grid and exclude held countdown steps. Finish
and elimination frame IDs retain their original global-timeline meaning; they
are not used as elapsed durations after a restart. Timing is restored, hashed
and shared with spectator snapshots. It changes no physics force or decision.

## Horizontal capture under subdivision (v86)

The source's five-centimetre band combines proximity, contact state and snapping
to the plane. That snap can erase every small upward displacement while upward
velocity remains intact. The experimental path excludes an exterior probe whose
predicted height is moving away from the plane. It compares temporary probe
travel before contact, rather than post-grip velocity, because this operator
acts on already predicted geometry. Actual penetration and exact plane contact
still resolve. Resting/approaching probes keep the same geometric reach; impulse
strength and the ordered tracker pass are unchanged. Raised horizontal planes
use the same decision inside their existing finite bounds.

The [contact-skin study](contact-skin-clock.md) records the source boundary,
native behavior differences, equal-time rebound test and retained contracts.
The comparison path remains unchanged. This adaptation uses no tick-rate cutoff,
residual state or persistent probes. Content agreement advances to v86 without
changing snapshot encoding or wire protocol 129.
