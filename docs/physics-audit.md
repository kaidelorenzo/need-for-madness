# Historical physics scaling audit

**Historical record:** start with the current [physics model and audit](physics-model.md).
The classifications and measurements below describe earlier revisions, including
removed experiments; they are not the current runtime contract.

The ordinary engine retains Java's source-shaped movement, impact, contact,
compression/alignment and reconstruction rules. Experimental deviations are
listed below. **The compression-normalization, post-contact support-height and
scaled ground-margin experiments have been removed.** See the current
[Java contact-grouping investigation](landing-contact-grouping.md); later
qualification tables on this page describe their historical revisions.

The former Revised solver was
removed after playtesting showed that its reduced restitution suppressed too
much side-landing bounce. Source control through `9040afa` preserves the earlier
implementation and investigations; those qualification results do not describe
the current engine.

See [physics.md](physics.md#experimental-scaling) for the complete operation table,
configuration and source links, and [physics-testing.md](physics-testing.md) for
commands and interpreting failures.

## Established elapsed-time adaptations

- Movement integrates velocity over elapsed time; gravity and acceleration change
  velocity over elapsed time, in the source update order.
- Braking, grip, steering buildup/centering, air-control buildup and angular
  control are rates. Their changes use authored elapsed time.
- Stunt/landing bookkeeping, power drain/reserve, destruction, skid duration,
  capsize waiting and support-duration latches use accumulated authored time.
- A repeated proportional speed decay uses exponential retention over elapsed
  time. The authored update retains the original arithmetic for fixture parity.
- Fractional live pose and interpolated degree tables avoid losing sub-unit
  motion. Source-boundary tests retain Java narrowing and the original tables.

## Unqualified experimental scalings

`[race] experimental_scaling = true` enables the current timestep trials and is
now the default; set it to false for baseline comparisons.
The flag is included in content agreement, the server's race
defaults and P2P room settings; peers cannot mix configurations in one race.

- The current [squared-shortening response clock](compression-response-clock.md)
  converts free-motion compression, retains the geometric projection contribution
  and uses fractional angular candidates. The weak unequal-velocity slew is a
  rate. Earlier endpoint extrapolation/normalization experiments remain removed.
- Speculative horizontal contact does not recapture probes already outside the
  surface and separating. Actual penetration still projects, and the five-unit
  reach for approaching probes remains unchanged.
- Reconstruct the model origin by subtracting the complete rotated wheel-anchor
  centroid. This is a general coordinate bug fix, not a time scaling.
- Extend body/heading relaxation over elapsed time, and scale repeated bank
  additions. Source full-contact resets still run unchanged.
- Normalize the observed inter-update heading difference for the grip penalty.
- Slope penetration feedback now retains the source geometric response; the
  [playtest investigation](playtest-impulses.md) removed its inverse-time conversion.
- Reduce repeated one-sided rough kick amplitudes linearly with elapsed time;
  scale zero-mean random rocking by its square root.
- Preserve car-to-car impulses and their damage inputs as discrete source
  responses. The [playtest investigation](playtest-impulses.md) removed their
  timestep multiplier after it suppressed impacts below damage thresholds.

These are not presumed correct merely because they are behind a flag.
Compression can already be timestep-dependent, velocity overwrites differ from
forces, and damage thresholds are nonlinear. The flag is an experimental
boundary, not another replacement solver or a promise of closer endpoints.

## Source rules retained unchanged

Ground's five-centimetre contact skin (scaled only experimentally); full/partial support eligibility; airborne
trick/recovery latches; baseline source wall eligibility and ordered projection; speed
reconciliation on contact; angle-dependent ground/wall restitution; geometric
thresholds; discrete state transitions; baseline source reconstruction; and full-contact
orientation resets remain source-shaped. Restitution is not time-scaled.

The added mesh-support collision path, alternative rigid fit, partial-wheel
traction, partial-contact self-righting and velocity-conditioned overlap repair
were removed. Derived track triangles remain available to AI perception and
asset interpretation, not as an added vehicle contact model.

## Verification and remaining defects

- Java fixture data is unchanged. Those fixtures cover extracted routines at
  the source update boundary, not complete-race or cross-rate parity.
- Pure rate conversions retain their source boundary. General source-bug
  corrections are tested with coordinate/control invariants, including at low
  rates. Whole-state identity with the buggy reconstruction is not required.
- Angled impact checks verify the original tilt-dependent rebound coefficient
  with either flag at 21, 60, 120 and 240 Hz.
- GGRS replays compare every snapshot in both configurations at 21, 120 and
  240 Hz. A separate manifest test checks fingerprint isolation.
- Short actual-simulation landing and authored-track motion sweeps retain
  their alarms. Both flag values are measured; neither is declared glitch-free.

Restoring source rules re-exposes landing discontinuities, contact-skin rebound
absorption, difficult rough-ground recovery and wall escape cases previously
handled by Revised. Those gameplay checks remain visible. Tests specific to
removed replacement mechanics were deleted, including the prohibition on
Java's angle-dependent bounce bonus. Do not treat historical Revised test counts
or trajectories as current acceptance targets.


## Initial qualification after removing Revised

The independent Java boundary fixtures pass unchanged. The new experimental
identity, rebound-coefficient and GGRS replay checks pass. The full physics
command remains intentionally non-green: 25 simulation checks fail, and the
content targets report three landing-sweep, four race/AI-loading and two
continuity failures. These include old AI failures and behaviors re-exposed by
restoring source contact rules; they have not been relabeled as acceptable.

The 10,416-case landing sweep includes 5,208 cases per flag. Its first alarm
per case yields 3,205 penetration alarms with scaling off and 4,068 with scaling
on, plus 304 no-contact fixture alarms in each configuration. These are probe
observations, not counts of established visible glitches. They do **not**
qualify the combined experimental scalings as an improvement. In particular,
scaling the complete compression correction can double-count timestep effects
already present in the point movement. Further analysis should isolate these
rules rather than add correction factors to obtain a preferred endpoint.


## Isolated contact-reach update

The next qualification isolates one impact and its following update, rather
than requiring unrelated race/AI behavior to pass. A flat Tornado Shark impact
leaves every stored wheel velocity pointing upward, yet at 120/240 Hz the
baseline's five-unit contact reach projects the actual body back to its prior
height and reacquires support. A passing reproduction test records that defect.

The experiment now interprets this reach as a per-authored-update allowance:
`5 * dt` on both the base floor and raised horizontal trackers. This is a scaling
hypothesis, not a claim about the original author's intent. Restitution, damage,
projection, and contact eligibility remain unchanged. No velocity-direction
exception or alternative contact solver is added.

Two-update impact tests check actual body movement and support release at 20,
21, 59, 60, 120, 144 and 240 Hz on both kinds of support. A two-second grounded
throttle check retains stable support at all those rates. These local checks,
not whole-race outcomes, qualify this change. Broader failures remain independent
investigations; the earlier aggregate sweep records the pre-change experiment.

```sh
cargo test -p nfm-sim contact_scaling_tests
```


## Compression clock: revised interpretation

Two earlier trials were incomplete: multiplying the complete candidate by `dt`,
and then scaling only the one-degree fallback. The latter assumed that identical
compressed geometry should imply identical correction at every rate. But this
axle is rebuilt rigid every update: its shortening measures the current step,
not a persistent deformation. Holding shortening fixed over a shorter step
increases its implied compression rate. The old static-patch assertion tested
that assumption rather than rate-invariant physics and has been replaced.

Java maps the shortened length ratio `r` to `acos(r)`, narrows that angle to an
integer, and chooses the strongest pair. Near a rigid axle,
`acos(1 - epsilon)` grows as `sqrt(2 * epsilon)`. If shortening is proportional
to the timestep, applying that angle every tick increases angular response per
second as roughly `1 / sqrt(dt)`. Simply multiplying the resulting angle by
`dt` instead makes it too weak as the timestep shrinks.

The experimental conversion now uses fractional retention over authored time:

```
r_authored = r^(1/dt)
angle_step = dt * JavaResponse(r_authored)
```

This retains Java's response curve, threshold, integer narrowing, sign and
strongest-pair selection. At `dt=1` the original calculation runs directly.
There is no fitted rate multiplier, angular ceiling or new bounce coefficient.
Constant fractional compression-rate checks cover 20, 21, 59, 60, 120, 144 and
240 Hz; equal-time checks retain the nearly-rigid fallback test. Fractional
retention is still a modeling hypothesis: actual compression also depends on
projection and contact order. Playtesting must qualify the resulting feel.

## General reconstruction defect

Tornado Shark's longitudinal wheel anchors average to -46 cm, not zero. Java's
reconstruction subtracts rest-frame anchor components without fully rotating
that offset. A pitched car with zero horizontal wheel velocity consequently
moves over 6 cm horizontally in a single update, already at 20 Hz. Repeating
that displacement more frequently amplifies the defect on ramps and rough
recovery. This is not an acceleration that should merely receive a multiplier.

The experimental path subtracts the complete rotated anchor centroid from the
moved wheel centroid, the inverse of the existing wheel construction. It changes
coordinates only: no new impulse, damping, floor projection or support rule.
A round-trip check covers translated asymmetric layouts, headings, pitch/roll
and both upright/roof offsets. Actual half-second free-fall simulations check
zero horizontal drift and vertical gravity integration at seven rates. A
baseline reproducer keeps the original unforced translation visible.

The previous 300-update whole-state identity comparison was removed: a general
coordinate correction intentionally changes that trajectory, even at authored
time. The untouched baseline still runs the original Java fixtures. This small
inverse-transform correction was also present among former Revised experiments;
its qualification here does not restore their alternate contact solver.

With reconstruction alone, the saved 240 Hz ramp's largest visible rotation
step falls from 145.39 degrees to about 4.48 degrees, but 11 of 84 approaches
still fail. Adding the compression-clock conversion passes all 84 experimental
standard/table-ramp entries at 20, 21, 30, 60, 120, 144 and 240 Hz, with existing
completion, overturn and motion thresholds unchanged. A focused regression
retains the formerly failing `dramp15`, speed-100, phase-70, 240 Hz approach.

The 90-case slow inverted rough-contact recovery sweep passes with the origin
fix alone and with both fixes. No righting impulse, reduced kick or changed
recovery timer was needed for that failure. This does not qualify all rough
landings or the remaining minimum-degree rotation under tiny residual motion.

## Air-control rate-boundary audit

Additional inspection found a source typo and finite-step boundary errors:

- Down release checks `ucomp > -2` while updating `dcomp`. If Up has already
  settled, Down can stay stuck. If Up is zero, Down can instead decay without
  bound after crossing zero, accelerating pitch with no input.
- Left/Right release and recovery controls subtract a timed increment while
  positive, but do not clamp its final step. A small remaining value can become
  negative and stay there, producing permanent uncommanded rotation.
- Growth tests the upper bound before adding the increment, allowing the final
  value and angular rate to exceed the existing limit by a tick-sized amount.

The experimental path checks Down's own state and clamps already-integrated
changes to the bounds already present in Java: growth from below to 20,
Left/Right/recovery release to zero, and trick pitch release to -2. It adds no
new rate multiplier or tuned bound. Initial car-specific control impulses above
20 are preserved; only growth that starts below the limit is clamped. Java's
small negative pitch-release allowance remains; the claim is bounded release,
not complete elimination of all post-release angular motion.

These changes deliberately fix behavior at low rates and at an authored update,
so they are exceptions to the scaling-only identity property. The baseline
remains source-shaped and Java fixture data is unchanged. A separate authored
step test verifies the intended Down guard difference using actual pitch.

Before the fixes, the short free-flight tests fail already at 20 Hz:
held Up reaches 20.418867; Down remains stuck at 4 after Up has settled;
released Down reaches about -21.17 degrees per authored update after two seconds;
a small released roll input leaves about 1.975 degrees per authored update of
permanent rotation. Tests verify actual car rotation, not only component values.

The corrected scenarios pass at 20–240 Hz, including combined Up+Down and GGRS
rollback of active airborne controls. They are retained independently of broader
ramp, wall, race-completion or recovery results.

## Historical failure ranking after the air-control audit

This ranking predates the reconstruction/compression fixes above. Ramp and slow
inverted recovery entries are now passing. The full run remains non-green;
see the current qualification below. The following historical ranking weighs
visible severity and how often a problem occurs, not merely the number of red
test names. Baseline-only tests are identified separately from experimental
results. This run predates the final additional airborne replay test; runtime
physics is the same.

| Priority | Test / configuration | Observed failure |
| --- | --- | --- |
| 1: most abrupt visible failure | `experimental_standard_and_table_ramp_entries_remain_upright_and_clear_the_obstacle`, experimental on | 12/84 approach cases overturn: 2 at 120 Hz, 4 at 144 Hz, 6 at 240 Hz. Worst observed body rotation is 145.39 degrees in one tick on `dramp15` (object 28), 240 Hz, speed 100, approach phase 70. Baseline has 34/84 failing cases. |
| 2: most widespread consistency alarm | `neutral_landings_have_no_motion_or_penetration_alarms` | Experimental: 3,426/5,208 cases first fail support-point penetration, plus 318 no-contact fixture alarms. Baseline: 3,205 penetration and 304 fixture alarms. These are first-alarm observations, not counts of established visible glitches; the 0.1 cm numerical tolerance is unchanged. |
| 3: recovery still breaks down | `slow_inverted_landings_recover_across_rough_contact_phases`, experimental on | The 240 Hz, 180-degree, zero-speed, seed-1 drop never regains half a second of upright support within six seconds. Its largest recovery clock is only 0.08648 authored updates; it ends about 22.85 m above the ground, rather than settling. |
| 4: wall traversal can block a race | `a_resting_car_can_drive_along_a_wall_instead_of_jittering_in_place` and `separating_wheels_do_not_let_the_chassis_drift_through_a_wall`, baseline | At 120 Hz full throttle/steering produces only 9.05 cm of travel along a wall in three seconds, versus a 130 cm car width. The separating-contact test already observes 45.70 cm penetration at 20 Hz. Nimi also fails its full Stretch wall-exit scenario. |

The authored-track continuity sweep reports seven failing baseline scenarios
and four experimental scenarios. Race-completion and AI failures are useful
end-to-end signals, but should not gate isolated control/geometry corrections.
Low-rate wall failures remain in scope; they are not dismissed as Java behavior.

## Qualification after reconstruction/compression changes (before clearance fix)

The simulation library reports 147 passing, 23 failing and 32 ignored tests.
The content targets still report three landing-sweep failures, four loading/AI
failures and two continuity failures. Java source fixtures, configured-rate GGRS
replay, manifest isolation, protocol checks and workspace Clippy pass. No fixture
data or motion-alarm tolerances were refreshed.

The experimental ramp matrix now passes all 84 cases; slow inverted rough
recovery passes all 90 cases. Authored-track continuity failures drop from four
experimental scenarios to one: Nimi at the stage-1 wall, 60 Hz, moving 271.8 cm
against a 265.9 cm alarm. Seven baseline scenarios still fail.

The broad landing penetration probe regresses: 4,144 of 5,208 experimental cases
first trip its unchanged 0.1 cm support-point tolerance, versus 3,426 before
these changes. Its experimental no-contact fixture alarms disappear; baseline
counts remain 3,205 penetration and 304 fixture alarms. These observations do
not establish the number of visible glitches, and the local ramp/recovery gains
do not qualify the complete landing solver. Keep the justified local fixes and
investigate projection/reconstruction consistency next, rather than tuning them
to make a whole-suite total look better.

Other remaining local defects include the nearly vertical car balancing on its
edge, minimum-degree rotation from tiny residual wheel motion (about 1.98 degrees
at 21 Hz in its reproducer), and source wall projection/escape. The wall failures
also occur at low rates and need general contact fixes, not merely rate scaling.


## Horizontal landing clearance after alignment

The saved side-first Tornado Shark drop reproduces 16.204 cm of penetration at
20 Hz, tick 3, with the previous experimental path. The wheel pass projects the
individual temporary probes to the floor. Alignment then changes their relative
heights, and rebuilding a rigid car about their mean puts its low side below
the floor again. The projected temporary patch is not necessarily a valid rigid
pose. Correcting the anchor centroid alone cannot enforce clearance.

The experimental reconstruction now retains horizontal support constraints.
For each rigid support probe, its height is `origin_y + rotated_offset_y`.
Downward-positive coordinates require:

```
origin_y <= support_surface_y - rotated_offset_y
```

Choose the tightest of these bounds, or leave the origin unchanged if it already
satisfies them. This is the minimum upward translation at the selected
orientation. The global base floor bounds all probes. An elevated horizontal
tracker bounds only the probes that contacted it in the existing ordered pass;
it does not become an infinite raised floor. An impact that squashes the roof
uses its updated support offset for the clearance check.

The correction is positional only. It leaves Java's alignment, bounce
coefficient, wheel velocities, damage/RNG calls, and contact latches intact.
There is no additional impulse, damping, rotation cap, support timer or fitted
separation margin. It runs behind `experimental_scaling` at low and high rates;
it addresses a general source inconsistency rather than a time-based rate.
This narrow geometric constraint appeared among older Revised experiments, but
none of their velocity/restitution changes are restored with it.

### Qualification

- The saved drop is extended to 28 cases: both sides at 30/75 degrees across
  seven rates from 20 through 240 Hz. It fails before the fix and passes after.
- All 5,208 experimental neutral landings now pass their existing independent
  support-height and motion checks, down from 4,144 penetration alarms. The two
  flags now have separate sweep tests so baseline failures cannot obscure this
  result. The baseline's 3,205 penetration and 304 fixture alarms are unchanged.
- Additional actual-simulation tests verify a side impact stays tilted and can
  leave support on its rebound. A small elevated patch allows the uncontacted
  side below the patch height, retains partial support and rebounds only the
  contacting wheels. Existing angle-dependent restitution checks still pass.
- GGRS save/load replay compares every side-landing snapshot at 20, 21, 120 and
  240 Hz. Existing configured-rate replay and Java fixtures pass unchanged.
- All 84 experimental ramp entries and 90 slow overturned rough-recovery cases
  still pass. The authored-track continuity matrix now has no experimental
  alarms; its seven baseline scenarios still fail. Its dedicated experimental
  Nimi stage-1 position-jump regression also passes.

The full run remains non-green: 147 simulation-library tests pass, 23 fail and
32 are ignored. Content still reports three baseline landing failures, four
race/AI failures and one baseline continuity failure. No motion tolerance,
fixture data or restitution value was adjusted. Workspace Clippy and protocol
checks pass. This establishes horizontal physical-probe clearance for these
scenarios, not complete slope/wall contact correctness or identical bounce feel
across rates. Lagging render orientation and mesh bodywork are separate from
these physical support probes. Wall response remains the next investigation.


## Cardinal wall investigation

The [current wall investigation](wall-contact.md) independently executes complete
Java movement updates and confirms missed geometric constraints, radius-287
separating impulses/back-side snaps, and the wheel/mean-translation mismatch.
Its experimental changes separate geometric entry and rigid clearance from
pressure and impact response. Genuine impacts retain the source restitution
factor and collision-yaw velocity differences while completing the shared mean
rebound. Pure drive pressure no longer becomes a new impact at every small tick.

The source test checks all 244 newly added Java updates exactly. Existing source
fixtures remain unchanged. The focused experimental wall scenarios pass,
including 504 rotated/translated cases, perpendicular walls, finite wall ends,
28 fast impacts and GGRS replay with both flag values. Experimental Nimi clears
the complete Stretch wall-and-rails scenario at 21 and 120 Hz. This does not
qualify every broad-phase, sloped or overlapping-wall case; see that report's
limits and playtesting guidance.

The broad run reports 157 passing, 23 failing and 32 ignored simulation-library
tests. Content still reports three baseline landing, four baseline race/AI and
one baseline continuity failure; the additional experimental Nimi scenario
passes separately. The 5,208 experimental landings, 84 ramp approaches and 90
slow rough-recovery scenarios remain passing. Fresh Java fixture regeneration
verification, workspace Clippy and protocol checks pass. The flag stays opt-in.


## Authored-motion compression response (removed experiment)

The opt-in compression conversion now measures constrained endpoint motion over
the authored response interval, rather than exponentiating a short step's axle
length. It uses each pair's closest separation during that interval, retaining
Java's signed inverse-trig response, one-degree fallback and strongest-pair
selection. Contact correction contributes only up to this tick's opposing normal
travel; old overlap remains positional. It adds no impulse, persistent wheel
state, extra collision query or secondary simulation clock. The source path and
independent Java movement/velocity fixtures remain unchanged.

See the [function analysis, equations and qualification](physics-testing.md#authored-motion-prototype).
Actual free-flight and overlap regressions cover motion independent of contact
sampling and prevent large geometric overlap from becoming an angular rate.
The existing experimental landing, ramp, rough recovery, wall and replay checks
remain active. Whole-jump rebound height still varies; the conversion has not
been calibrated to a Java endpoint, and playtesting is still needed.

The same build adds [authored car outlines](car-outlines.md) in presentation.
Model-wide no-outline intent now survives RAD decoding. Effective polygon flags
already participate in content agreement; content fingerprint v36 and wire
protocol 82 reject mixed builds. No compatibility path was added.

## Playtesting after enabling the experiment

[Weak impacts and dirt launches](playtest-impulses.md) isolate two inappropriate
timestep conversions and remove them. The source car impulse response and slope
penetration/divisor feedback now run without those multipliers. The delayed
flat-ground second kick remains under investigation.
