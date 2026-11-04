# Physics development and playtesting

For current flag ownership, use the [physics option audit](physics-options.md).
As of v86, experimental scaling includes justified discrete-operator timestep
adaptations as well as numerical/time conversions. Source bug fixes still need
independent Java evidence. The [contact-skin study](contact-skin-clock.md) is an
example of adapting an operator without claiming a native Java defect. Historical
investigations below retain their original flag descriptions.

Use this page for the current workflow. The [physics model and audit](physics-model.md)
defines the shared state/units contract and identifies unqualified boundaries. Investigation notes record historical
experiments; their endpoint tables are not acceptance targets. This process does
not change the physics baseline or require matching trajectories across rates.

For a historical Java / baseline21 / default21 / default120 comparison and an
example playtesting checklist, see
[the comparison notes](physics-playtesting-differences.md). Its measurements
precede the current foundation and need reproduction before grading this model. Short landing/ramp
reports use whole production ticks and print their actual sample timestamps.

## Adaptation criteria

Technical adaptation is the goal; measurements guide the investigation rather
than define an endpoint to fit. Justify a change from the purpose and units of
the source operation, its ordering, and its interactions with surrounding state.
A better height, speed or rotation measurement does not by itself establish that
the model is correct. Likewise, a worse measurement does not by itself invalidate
a coherent adjustment; investigate the coupled effects.

Preserve ordered source operations until there is a justified reason to change
them. In particular, matching an average number of random assignments does not
preserve their grouping, overwrite behavior or interaction with grip.

Future alternative terrain/physics behaviors should be explicitly opt-in under a
separate flag from the baseline adaptation. Add such a flag only when there is a
concrete alternative to compare; do not silently incorporate another sampling
scheme into the baseline or retain an unused placeholder setting.

Start with the [state and operator contract](physics-model.md). Define the
meaning of a source operation and its elapsed-time interpretation, then encode
that interpretation directly and check its local properties. Simulation
measurements help find missing interactions afterward. Neither a better nor a
worse trajectory establishes the correctness of a unit conversion.

For numerical primitives, check composition, invariance, signs and boundaries.
For state-dependent numerical integration, check the declared update law rather
than demand exact subdivision identity. For a deliberate model change, state the
choice separately from what dimensional analysis actually establishes.

```sh
cargo test -p nfm-sim --all-features --lib legacy_physics
```

This includes isolated rate, flight, damping, plane-entry, rebound, affine slope
and contact-load properties, plus source boundary checks. It does not need a
renderer or a race to establish those properties. Whole-race tests and motion
alarms then exercise complete interactions, including rollback.

## Separate source defects from timestep effects

Use distinct controls when an investigation enables Java repairs:

- Unmodified native Java and the exact Rust source step establish port parity.
- An authored-duration (`h=1`) run with the chosen repairs and adaptations
  establishes a same-options model control. It is not native Java evidence.
- Compare configured rates against that control, retaining identical inputs,
  initial state and held-power policy. Runtime 21 Hz is near the authored rate,
  but it is not exactly one source update.

Keep both raw-source and corrected controls. The [native impact-phase study](native-impact-phase.md)
shows why: a proven Java origin defect can accidentally group contacts, and
correcting it changes rebound timing even before any high-rate extension.
A difference from raw Java is not automatically a timestep error. Conversely,
a same-options control does not make remaining motion glitches acceptable.

## What each check establishes

When a larger scenario fails, reduce the first failing interaction before
changing the solver. Freeze its incoming state, check support/contact eligibility,
inspect channel changes at the responsible controller, then verify the downstream
rotation or reconstruction contract. Keep the original scenario as regression
coverage. A local fix should follow from the operation's purpose and units;
passing the large scenario is evidence of its effect, not its definition.
The [partial-support investigation](partial-support-grip.md) demonstrates this
workflow for a hovering axle, without adding a bounce gain or pose snap. The
[subsequent failure review](failure-component-review.md) applies it to AI
commitments, compression geometry, restitution and staggered rebound checks.

| Check | Purpose | What a failure means |
| --- | --- | --- |
| Java source fixtures | Compare extracted Java routines with the Rust source-update path. | Investigate a port discrepancy, fixture provenance, or an explicitly documented adaptation. |
| Operator unit properties | Check a declared mathematical law or state transition without grading a game trajectory. | A local implementation/contract inconsistency; fix or explicitly reconsider the law. |
| Configured-rate regressions | Exercise concrete rules: contact, collisions, timers, recovery, support and finite motion. | A specified rule or previously identified gameplay problem regressed. |
| Per-tick motion alarms | Detect non-finite motion, gross position jumps, orientation snaps and rapid uncommanded flips during actual game simulation. | Inspect the first failing tick and its preceding input/contact trace; do not fit a cross-rate endpoint. |
| Replay and rollback | Repeat the same simulation and inputs at the same configured rate. | A determinism or state-restoration problem. Keep these assertions strict. |
| Optional rate reports | Observe driving, wall damage and airborne motion at different rates. | A failed setup or invalid simulation result needs investigation; different measurements alone are not failures. |
| Playtesting | Judge handling, bounce style, responsiveness and undesirable edge cases. | A reproducible problem supplies the reason for the next physics investigation. |

The Java fixtures advance one original update. Java's authored timing is
`1100 / 53` updates per second (about 20.75 Hz); a configured 21 Hz game uses the
adapted production path. **21 Hz is our practical Java gameplay comparison**, not
an assertion that this path already matches every Java update or complete race.
Do not relabel Rust replay hashes as Java parity.

## Routine commands

```sh
just physics-check
```

This runs all simulation features, including the checked-in Java fixtures, plus
real-content tests (including per-tick motion checks) without stopping after
the first failing target. All active checks pass, including the landing
contracts, the stage-26 AI finisher and the Nimi touchdown motion check with
the unchanged discontinuity detector.
See the [current test contracts](physics-test-contracts.md#full-check-status). The ordinary `just test-sim` also
includes configured-rate rule tests; those tests no longer depend on enabling
the source-oracle feature. Neither command needs graphics or Java installed.

When reviewing a source-port change, also independently regenerate and compare
the Java results:

```sh
just oracle
```

The clean pinned checkout and Java requirements are described in
[the reference documentation](physics.md#source). Fixture writing remains an
explicit separate operation; never regenerate fixtures just to clear a failure.

For observations during an investigation:

```sh
just physics-report
just physics-report jump_tests::contacts::report_short_landing_rates
just physics-report rough_diagnostics::cycle::report_asymmetric_rough_cycle
```

The default report prints driving/handbrake, wall, shared-launch trick flight and
pitched-flight measurements. It includes 21 Hz and representative supported
rates through 240 Hz. It does not grade percentage agreement or pitch/distance
closeness. Shared-launch flight isolates airborne behavior; it does not establish
that ramps produce the same takeoff at every rate.

Three previous pitch/translation endpoint-closeness assertions were removed
with the source-frame phase compensation they tested. Java fixture comparisons,
same-rate replay checks and concrete glitch regressions remain strict.

Other ignored reports include temporary causal exclusions and diagnostic-only
rates above 240 Hz. Run them by exact name only when their question is relevant;
list names with `cargo test -p nfm-sim --all-features --lib -- --list --ignored`.
A successful report establishes execution, not equivalent feel. Existing finite
state checks and scenario completion checks still apply.

## Landing sweep

```sh
cargo test -p nfm-content --test landing_sweep
```

This fast, headless suite runs the real race schedule through its public GGRS
snapshot/advance adapter. It loads original car geometry and handling through
`Catalog`, with no graphics, sockets or mocked physics. The normal
`just physics-check` command includes it automatically.

The 10,416-case matrix, split into ordinary and experimental tests with Java
bug fixes explicitly enabled in both, covers:

- Tornado Shark (`2000tornados`), La Vita Crab (`lescrab`), Nimi and Masheen.
- 20, 21, 59, 60, 120, 144 and 240 Hz, with experimental scaling off and on.
- A 5×5 pitch/roll grid plus six side-on, inverted and steep combined poses.
- Initial downward velocities 10/40/100 and forward velocities 0/180, in authored
  units; seed 0 and neutral input throughout.

Each car starts 20 cm above its first support point and runs for two seconds on
a flat floor. The hard checks cover finite state, actual body displacement,
physical and visible orientation jumps, and rapid uncommanded inversions. All
original motion limits and observation windows remain unchanged.

First contact is also checked against the declared gravity integrator. Before
contact, neutral inputs and equal vertical wheel channels leave the pose fixed.
For `n` ticks of duration `h` in authored units, downward travel is:

- Ordinary kick-then-drift: `v0*n*h + 7*h*h*n*(n+1)/2`.
- Experimental constant acceleration: `v0*n*h + 3.5*(n*h)^2`.

First eligibility occurs when this travel exceeds the measured starting wheel
clearance minus the original five-cm geometric margin. A missing, early or late
contact fails with its input case and trace; an endpoint is not fitted to Java.

Rigid-anchor overlap after reconstruction is a separate observation, using an
independent f64 transform. The former 0.1 cm limit remains a reporting cutoff,
not a universal clearance requirement that the temporary-probe solver lacks.
Reports retain first overlap tick/depth, peak depth and sampled duration, plus
the first and worst reproducing cases. The same 3,020 ordinary and 4,166
experimental overlap cases remain visible. They are not waived by suppressing
motion checks; those still run throughout every trajectory. These are virtual
anchors, so their overlap is not a measurement of visible mesh clipping.
Existing longer recovery tests retain their upright/stable-support requirements.

Another 180 cases start with a small floor overlap and an outgoing rebound.
They check release of support, gravity-only changes in outgoing velocity and
actual rigid-centroid motion. Saved, short reproducers cover the mild side-first
Tornado overlap and the legitimate timed Nimi self-righting event that an
older exact-angle event detector misclassified. The phase-level floor-response
matrix separately checks actual projection, restitution, zero impulse for
separating channels, centroid preservation, unchanged reconstruction velocities,
and exact replay. An additional 84 cases cover mirrored, roof-first and steep
landings at seven rates with both clocks. The strict Java all-four and staggered
landing fixtures continue to establish source behavior.

Investigate the separate corner velocity/pose mismatch with:

```sh
cargo test -p nfm-content --test landing_sweep report_corner_rebound_motion -- --ignored --nocapture
```

That report isolates each of four corners on a small raised patch for all four
cars at 21/120/240 Hz, then removes the patch for one actual free-flight probe.
It reports stored corner velocity and actual point displacement. This is a
known-issue observation, not an assertion that the contact model is qualified.
The earlier Revised-specific corner regression was removed with that solver;
this report remains available for observing the active source-shaped rules.

## Playtesting loop

1. Play the current baseline. Compare 21 Hz with Java when useful, then play the
   higher rate you actually want to use. Keep car, stage and launch conditions
   comparable, without requiring the complete trajectory to line up.
2. Record a concrete problem: stage and location, car, tick rate, power/speed,
   input sequence, and what looked wrong. Include a seed/config and recording
   when available. For landings, record orientation and whether trick mode was
   held. State whether the problem also occurs in Java or at 21 Hz.
3. Reproduce the shortest interaction that shows the problem. Use a report if
   measurements help explain it. Avoid making a whole-race endpoint its oracle.
4. Identify the responsible rule and its purpose: rate, event impulse, geometric
   constraint, threshold or discrete transition. Explain why running it more
   frequently causes the observed problem before changing its scaling.
5. Add a focused regression for the concrete failure, change that rule, run the
   relevant checks, and play the scenario again. Include nearby orientations or
   contact phases when they challenge the explanation.

A change needs a reason grounded in the rule and a meaningful gameplay problem.
"Closer jump distance" is supporting information, not sufficient justification.
Do not adjust unrelated constants, add contact exceptions, widen bounds, or
refresh snapshots to make a comparison look better. If several rules interact,
record the uncertainty and investigate them together rather than fitting each
measurement independently.

Keep valid analytical checks (for example elapsed timer duration and gravity)
and concrete regressions. Broad endpoint budgets for turning, flight range and
wall damage have moved out of the default pass/fail suite. Default tests still
check flat-ground support/damage, all-car finite driving/braking, wall damage,
landing recovery, ramp completion and exact replay/rollback. This is not a
blanket removal of tests that compare rates.

## Reading the existing investigations

- [Physics implementation and reference](physics.md): current boundaries, units,
  fixtures and known limitations.
- [Systematic audit](physics-audit.md): source comparison and intentional deviations.
- [Grip and support](grip-and-support.md) and [traction](physics-traction.md): recent
  historical contact investigations; use the current audit for active rules.
- [Rough-road feedback](rough-road-feedback.md), [margin](rough-road-margin.md),
  and [contact cycle](rough-road-cycle.md): historical experiments, including
  rejected adjustments.
- [Ramp/local response](ramp-local-response.md): historical ramp and airborne
  investigations; measurements depend on the revision recorded in each section.

Do not treat an old "next qualification" section as a task to tune current
physics. Start with a reported problem and the current code.

The [rough-road recovery investigation](rough-road-recovery.md) contains a short
authored-road tilt/self-righting report and rejected adaptation trials.

## Motion discontinuity checks

```sh
cargo test -p nfm-content --test physics_continuity -- --nocapture
cargo test -p nfm-content --test landing_sweep -- --nocapture
```

The continuity sweep runs original stages/cars at 20, 21, 60, 120 and 240 Hz
with `experimental_scaling` off and on. The short landing sweep also tests both
clocks with Java bug fixes enabled. Motion thresholds are unchanged. The short
sweep reports rebuilt-anchor overlap separately from actual motion failures;
it no longer asserts a universal 0.1 cm rigid-corner clearance. A hard failure
still reports its clock choice and reproducing inputs.

The former Revised implementation and its success claims are historical.
Tests that specifically required its alternate restitution, partial-contact
traction, support-mesh collision, full-contact presentation policy or overlap
repair were removed with that implementation. Gameplay checks for abrupt
motion, separation, wall escape and recovery remain. Current status is
recorded in the [test contract](physics-test-contracts.md#full-check-status).
Do not infer that every difference from Java or every failed check is an
unwanted gameplay glitch: investigate the short trace and playtest its effect.

For the experimental boundary and deterministic replay:

```sh
cargo test -p nfm-sim experimental
cargo test -p nfm-content --test manifest experimental_scaling
```

Both configurations must retain Java's angle-dependent impact coefficient.
Pure scaling coefficients must be identities at the authored update; separately
documented source bug fixes can deliberately differ there. Both paths must reproduce exactly
under rollback at a fixed configured rate, and change the content fingerprint.
No test may silently replace Java fixture data to bless a new result.


For isolated air-control behavior:

```sh
cargo test -p nfm-sim air_control_tests
```

These actual free-flight scenarios cover 20, 21, 59, 60, 120, 144 and 240 Hz.
They reproduce stuck/runaway Down release, residual roll/recovery rotation from
crossing zero, and held-control overshoot, then check the Java-bug-fix policy using
actual pitch/roll changes. Simultaneous Up+Down remains balanced through release.
A dedicated GGRS scenario exercises those changing control fields and compares
every replayed snapshot. Broader race regressions do not gate these local fixes.


For coordinate reconstruction and the restored ground-response boundary:

```sh
cargo test -p nfm-sim reconstruction
cargo test -p nfm-content --test landing_sweep
```

The coordinate round trip and unforced free-fall checks remain active. The
experimental flag now uses the [authored angular-rate split](authored-angular-rate.md)
and retains the five-unit reach for approaching probes. A 180-case first-impact
regression checks approaching-contact eligibility and restitution. Independent
analytic-rate bounds, actual post-impact free motion, equal-velocity guards and
outgoing-contact release have focused regressions. Removing the earlier model
exposed angular-overresponse and overlap-sensitivity failures; subsequent
component reviews separate repaired source bugs from unsupported rigid-corner
clearance assumptions. The old helper-only normalization tests were removed
with that model. Current source, contact-response, rebound and motion contracts
remain active; rebuilt-anchor overlap is reported for playtesting rather than
silently corrected by a new force. See the [current contract](physics-test-contracts.md)
and the [historical investigation](landing-contact-grouping.md).


For the current [cardinal-wall investigation](wall-contact.md):

```sh
cargo test -p nfm-sim --all-features wall_motion_and_source_defects
cargo test -p nfm-sim --all-features wall_contact_tests::experimental_
cargo test -p nfm-sim --all-features wall_contacts_replay
cargo test -p nfm-sim --all-features steering_off_a_resting_wall_replays
cargo test -p nfm-content --test loading experimental_nimi_clears
```

The Java movement trace proves original defects at its authored update boundary.
Configured-rate regressions exercise the opt-in fixes independently of known
baseline failures. The ignored `trace_resting_wall_driver` report prints both
flag values at 21, 120 and 240 Hz over the same three-second input sequence.


The current [rotation-scaling investigation](landing-rotation-scaling.md)
contains the isolated free-flight diagnostic, nonlinear branch analysis and
temporary scaling-trial results. Its first follow-up implemented the fixed fallback slew. The current
[authored angular-rate split](authored-angular-rate.md) supersedes the first
[squared-shortening clock](compression-response-clock.md).

## Historical side-impact rebound investigations

The compression-normalization and post-contact clearance implementations below
have been removed. Their numeric tables describe earlier commits, not current
qualification. See [the current landing-contact investigation](landing-contact-grouping.md)
for the reproducible Java angle/speed/impact-phase sweep.


The Java `Runner` now records all twelve wheel velocities for every `drop:`
scenario, including the 90-degree side drop. The original fourteen columns are
unchanged. This adds 23,040 independently generated velocity values across eight
240-update traces. Reproduce and compare with:

```sh
cargo run -p nfm-tools -- oracle
cargo test -p nfm-sim --all-features --test physics four_wheel_movement_matches_java_reference
cargo test -p nfm-sim --all-features angled_impacts_rebound_beyond_the_contact_skin
cargo test -p nfm-sim --all-features side_impact_restitution_is_an_event_response
cargo test -p nfm-sim --all-features trace_side_rebound -- --ignored --nocapture
cargo test -p nfm-sim --all-features report_side_landing_clearance -- --ignored --nocapture
```

The previous ignored claim that the experimental side drop could not clear five
centimetres is obsolete after the earlier reconstruction/clearance fixes. Its
replacement is active: 48 actual simulations cover both sides, four angles and
six rates from 20 through 240 Hz, requiring rebound beyond the configured contact
skin and time genuinely out of contact. Twelve additional side drops check each
impact's source restitution and exact GGRS replay. They also reject unexplained
wheel-velocity changes between impacts. Neither test requires matching Java's
bounce height.

Before the authored-motion prototype, the shared pre-impact 90-degree drop produced these observations:

| Experimental rate | Maximum support clearance | Roll before opposite-side impact | Opposite-side outgoing vertical velocity |
| --- | --- | --- | --- |
| 21 Hz | 303.00 cm | 39.60 degrees | -61.80 source units/update |
| 60 Hz | 204.90 cm | 12.52 degrees | -40.98 source units/update |
| 120 Hz | 182.21 cm | 8.02 degrees | -37.40 source units/update |
| 240 Hz | 166.07 cm | 3.95 degrees | -33.97 source units/update |

Source vertical coordinates point down. These are diagnostic measurements,
not desired endpoints or assertions. The independent Java drop has successive
impacts at 90 and 38 degrees, with opposite-side outgoing velocity -60.78.
At 120 Hz the first side's outgoing velocity is already close to the source;
the second side contacts later in the evolving rotation, at a much smaller
angle. Java's unchanged angle-dependent coefficient then yields a smaller
rebound. The per-impact test verifies that no extra timestep multiplier or
repeated restitution is responsible in this short scenario.

The next question is the coupled compression-to-angle update between those
contacts: why its fractional-length normalization and repeated reconstruction
produce the smaller second-impact angle, and whether that causes undesirable
motion in play. Contact timing and gravity integration also differ. This trace
does not establish that the angular conversion is wrong, or that identical
bounce heights are necessary. No restitution change or additional physics
scaling was made for this investigation. General sloped/corner contact and
other car geometries remain separate qualification work.


### Compression between contacts: investigation of the previous normalization

The removed `chassis::report_between_contact_rotation_response` isolated a wheel pair
from floor projection, contact timing, restitution, origin reconstruction and
render following:

The corresponding source and runnable report are preserved in commit `8ea1d55`.

It uses the actual Tornado anchor layout, fixed physical roll, and wheel vertical
velocities `[143, -75, 143, -75]`, representative of the first side rebound.
Each sample begins at the same geometry and velocities. This is a controlled
local query, not an assertion that a car must stay at that pose or velocity.

| Roll | Java map of one authored displacement | Previous 120 Hz map, divided by `dt` | Previous 240 Hz map, divided by `dt` |
| --- | --- | --- | --- |
| 85 degrees | -46 degrees/update | -81 degrees/update | -80 degrees/update |
| 60 degrees | -17 degrees/update | -77 degrees/update | -77 degrees/update |
| 40 degrees | -1 degree/update | -68 degrees/update | -69 degrees/update |
| 20 degrees | -1 degree/update | -45 degrees/update | -51 degrees/update |

The actual integrated change is the last two columns multiplied by `dt`.
These rows explain why the smaller second-impact angle cannot be attributed
solely to resolving the floor contact at a different instant.

Java rebuilds an initially rigid pair, moves its endpoints, measures its final
length, and converts shortening to an angle using `acos(length / rest_length)`.
It chooses direction from post-response wheel velocities and selects the
strongest candidate on each axis. A pair whose endpoint length is at least
`0.9998` of rest length gets the signed one-degree fallback. This is a nonlinear
per-update response rule, not the measured change of the pair's orientation.

The previous experiment replaced a short step's ratio `r` by `r^(1/dt)` before
evaluating the original map and multiplying the result by `dt`. That assumes
multiplicative/exponential length retention. The former
`constant_fractional_compression_rate_has_constant_angular_response` test
verified that assumption's arithmetic; it does not prove it describes wheel
motion. For constant relative endpoint velocity `v`, the actual pair is
`e(t) = e(0) + v*t`, and its squared length is
`dot(e,e) + 2*t*dot(e,v) + t*t*dot(v,v)`. Its endpoint length is not exponential.

With large opposite vertical velocities, a coarse authored update can shorten
the pair and then lengthen it again within the same update. Java sees only the
final length and may take the one-degree fallback. Fine updates see continued
shortening over several smaller intervals. Exponentiating those short-step
lengths does not reconstruct the source's finite-displacement response and
can produce a much stronger angular response per elapsed time, as above.

This identifies a limitation of that normalization; it does not prove
that every additional high-rate rotation is a gameplay defect. Java also has
an endpoint-sampling limitation. Restitution, contact timing and contact-only
geometric correction must remain separate from any rotational rate conversion.

### Authored-motion prototype

The experimental path now keeps three transient wheel patches: the rigid start,
free integrated motion, and contact-corrected result. For each wheel, separate
movement during this tick from pre-existing overlap and speculative reach:

```text
d = free - start
c = corrected - free
portion = clamp(-dot(d,c) / dot(c,c), 0, 1)    # zero when c is zero
constrained_motion = d + portion*c
authored_endpoint = start + constrained_motion / dt
```

The portion uses the actual correction direction as the contact normal. It
accepts only correction opposing this tick's travel and never more than the
actual correction. Extra overlap removal stays a position correction; it does
not become a velocity divided by a small `dt`. The source solver still performs
its complete geometric projection and event restitution. These derived values
supply only the angular response; they never overwrite wheel velocities.

Excluding all contact correction from the rate would lose ramp following.
Directly adding a geometric orientation fit would flatten some angled landings
and introduce large rotation jumps. Projecting the movement against the actual
contact correction keeps its motion contribution while separating positional
cleanup. No shadow wheel state, additional physics update, collision query or
random draw is introduced. This local authored-interval response is not a
prediction of future collisions or a hidden lower-rate simulation clock.

For each of Java's four pairs, consider the segment from its starting separation
vector to its authored endpoint separation. Use the minimum length reached
on that segment. For edge `e` and relative displacement `v`, the closest time is
`clamp(-dot(e,v) / dot(v,v), 0, 1)`; zero relative displacement uses the start.
Feed that length ratio into Java's signed `acos`/one-degree response, retain the
strongest-pair choice, then multiply the resulting authored angle by `dt`.
The ordinary path still evaluates Java's actual final wheel patch unchanged.

The closest-length step addresses a source limitation too: a strongly moving
pair can shorten and then re-expand within one authored interval. Using only
the endpoint would miss compression and stall rotation. This also happens in
an endpoint-only motion-normalization prototype; its 120 Hz side-drop rebound
was lost. The closest-length version with constrained motion retains rebound and real
ramp tilt without adding an impulse or fitting a restitution multiplier. It is an intentional opt-in change at
all rates, not a claim of exact Java trajectories.

The local pair report now prints the motion-normalized response. For the same
input velocity, its per-authored-time response is independent of tick rate;
40-degree bank requests 40 degrees per authored interval rather than the old
120 Hz request of 68 degrees. That follows the pair geometry and closest
approach, not a fixed angular speed ceiling. An actual free-flight regression
covers four bank angles at seven rates, measuring physical rotation under the
same unequal wheel velocities. It fails with the previous normalization.

The experimental 5,208-case neutral-landing sweep, side rebound/clearance,
source restitution, 84 standard/table ramp approaches, stage-one oblique ramp
entries, 90 rough-recovery scenarios and rollback checks pass. A new actual
simulation test covers 42 angle/rate combinations with two different existing
ground overlaps: the extra overlap may change positional correction, but must
not create a different angular response or wheel velocity.

Current side-drop support clearances at 21/60/120/240 Hz are approximately
301/240/186/158 cm, versus the previous normalization's 303/205/182/166 cm.
These remain observations, not cross-rate acceptance limits. Side-drop clearance still varies with rate; the new
model is not calibrated to restore a particular Java bounce height. Static
boundaries and exact same-rate replay are correctness checks; driving feel,
contact sequences and nonlinear cross-rate differences still need playtesting.


## Complete rebound observations

See [whole-bounce rotation](whole-bounce-rotation.md) for the observation window,
Java validation and selected-branch investigation. Run:

```sh
cargo test -p nfm-sim --all-features report_whole_bounce_rotation -- --ignored --nocapture
cargo test -p nfm-sim --all-features trace_whole_side_bounce -- --ignored --nocapture
cargo test -p nfm-sim --all-features source_whole_bounce_rotation_matches_the_java_trace
```

Reports distinguish angular travel from signed net orientation change, and
separate the return impact from the preceding flight. Their clearance, duration
and rotation observations are not cross-rate pass/fail budgets.


## Contact phase and step refinement

The [source contact-phase investigation](bounce-contact-phase.md) isolates why
coarse Java contacts produce different rebound strengths. It includes a
Java-backed full-bounce regression and test-only finer-rate probes:

```sh
cargo test -p nfm-sim --all-features source_bounce_phase_sensitivity_matches_java
cargo test -p nfm-sim --all-features report_bounce_refinement_limit -- --ignored --nocapture
cargo test -p nfm-sim --all-features report_impact_phase_refinement -- --ignored --nocapture
```

These add no production settings or cross-rate endpoint budgets. Higher rates
in the reports bypass configuration validation only inside the diagnostic tests.

The [cross-car landing comparison matrix](landing-comparison-matrix.md) adds
2,160 controlled Java cases plus actual ramp approaches, grouped reports,
and small saved coupled-axis motion regressions. Use it to check whether an
explanation extends beyond one bounce. Its cross-rate measurements are
descriptive; acceptance failures concern actual motion, not endpoint parity.

The [contact-rotation direction investigation](contact-rotation-direction.md) adds
a staged free/projected/reconstructed trace and a saved separating-corner motion
regression, alongside the broad landing matrix.

The [slanted-landing phase trace](slanted-landing-step-trace.md) checks each solver
phase against Java, writes an initial-impact velocity budget, and isolates the
post-impact free-rotation response over equal elapsed time without new contact.

For the test-only [contact-projection rotation ledger](contact-projection-rotation.md):

```sh
cargo test -p nfm-sim --lib report_contact_projection_rotation -- --ignored --nocapture
```

This separates selected free/contact/minimum angular response, full-support
snapping and reconstruction depth. It does not gate on cross-rate endpoints.

The [playtest impulse regressions](playtest-impulses.md) cover weak car impacts
and inverse-timestep launches from static slope overlap. Its reports drive
authored dirt ramps and log flat-ground landing impulses separately from grip.

The [high-fall ghost-contact regression](high-fall-ghost-contact.md) checks a
conservative rigid swept-reach bound. It currently fails on a second upward
impulse while the rigid car remains above the floor. This is a reproduced
physics defect, distinct from descriptive cross-rate endpoint differences.
