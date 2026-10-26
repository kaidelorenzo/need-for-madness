# Physics baseline audit

Reviewed against multiplayer Java commit
[`f0874f9`](https://github.com/catb0t/need-for-madness-source/tree/f0874f99c6630085da1d57a51874f68a712a8908),
2026-10-25. This supersedes earlier rate-adaptation conclusions in the ramp,
traction, rough-road and contact investigations. Those documents remain evidence
of experiments, not specifications for the current solver.

The baseline now converts explicit rates and durations. It leaves contact rules,
geometric heuristics, event responses and thresholds in their original form.
This removes speculative compensations; **it does not resolve the resulting
high-rate gameplay defects**. Several existing regressions and the new motion
alarms fail. Do not use this revision as a claim of glitch-free physics.

## Rules and configuration

`[race] physics = "legacy"` is the default. It means source-shaped rules with
elapsed-time integration, not literal frame-by-frame Java parity at every Hz.
`physics = "revised"` enables signed contact-geometry alignment, partial-wheel
horizontal traction, rough-road support mesh, separating-wheel rough contact skin,
and mesh penetration projection. These rules are independent of tick rate, including
at the authored timestep. Neither mode retains the removed numeric workarounds.
Future rule fixes should be added deliberately to this branch, with a short
reproducer, rather than implicitly activated by choosing a higher frequency.

The rule mode is a shared race option: manifests and lobby settings carry it,
content fingerprints distinguish it, and dedicated servers pin it to their race
defaults. Protocol 62 rejects older builds; there is no compatibility adapter.
No additional menu settings or secondary physics scheduler are introduced.

## Retained time conversions

One authored update is `53/1100` seconds. `dt = (1100/53) / tick_hz`.

| Operation | Conversion and reason |
| --- | --- |
| Acceleration, reverse, braking, coasting | Multiply velocity increments by `dt`, with the original gear/target clamps. |
| Gravity and wheel movement | `scy += 7 * dt`, then `position += velocity * dt`: straightforward source-ordered semi-implicit Euler. |
| Bounded tyre grip correction | Scale the maximum velocity change by `dt`; do not rescale heading history to compensate for sampling. |
| Steering actuation and return | Scale angular increments by `dt`. |
| Air-control growth/decay, control rotation and translation | Scale explicit control-rate increments, integrate current angular/translation rates by `dt`. Initial engagement and input latches remain discrete. |
| Air heading and differential-wheel yaw | Integrate the source angular command by `dt`. |
| Tilt growth/decay | Scale changes to the tilt parameter; applying tilt to the pose remains a pose offset. |
| Contact, skid, stunt landing/surface, capsized recovery, destruction and power reserve clocks | Accumulate authored elapsed units; integer source fields mirror the clocks and retain their branch thresholds. |
| Stunt travel and power decay | Integrate control angular travel; `power -= power³ / powerloss * dt`. Rewards and maximum power remain discrete. |

These are numerical integrations, not partition-invariant formulas. A smaller
timestep can cross a clamp, gear boundary or contact transition differently.
Stunt headings accumulate actual changes without another time multiplier.

## Removed adaptations

| Previous adaptation | Current baseline and rationale |
| --- | --- |
| Gravity position half-step bias and air-control growth phase correction | Removed. They encoded a source-frame endpoint into continuous equations. Ordinary Euler integration is enough for the baseline. |
| Exponential skid-speed attenuation | Source-shaped linear decrement times elapsed time. No need for a second integration convention. |
| Chassis compression correction and one-degree fallback multiplied by time | Restore full source correction. These are wheel-geometry/contact heuristics, not known angular rates. Their repeated application at high Hz is a concrete defect to redesign, not evidence for an arbitrary multiplier. |
| Start/end reconstruction drift compensation | Removed shadow orientation and midpoint bias. Reconstruct the chassis directly from wheel points with the source formula. Off-center-anchor drift remains a known design problem. |
| Heading delta divided by time for grip | Restore Java's adjacent-heading difference and latch. Its sampling sensitivity is explicit rather than compensated. |
| Quarter-error/capped motion-heading relaxation time-scaled | Restore the source relaxation rule; it is not an explicitly authored angular velocity. |
| Visual chase corrections, bank application and random rocking scaled by time | Restore pose corrections/offsets. Only the tilt parameter's growth/decay is a rate. |
| Rough-road pulse cooldown | Removed its clock and digest state. Original four-choice random velocity assignments run in the original supported-wheel loop. |
| Random-event probability/hazard conversion | Original promoted binary32 random comparisons at each evaluated event. No exponentiation, probability-bin remapping or auxiliary event clock. |
| All-wheel wall restitution and drive-versus-momentum classification | Restore contacted-wheel Java response, damage and skid transition. No synthetic drive cancellation or eased speed-reconciliation state. |
| Fractional derived steering radius, target velocities and inverse-trig heading | Restore source integer narrowing; retain fractions in integrated pose and rates to avoid discarding sub-tick movement. |

The removal simplifies `adaptation.rs` to rates, clocks and numeric boundary
operations. No hidden position, orientation, rough-pulse or heading-history
shadow state remains. Java variable names, branch order and wheel ordering remain
inside `movement.rs`; chassis calculations are extracted without an alternate
solver pipeline.

## Remaining deliberate differences from Java

- Seeded Java-compatible RNG replaces global `Math.random`; all clients simulate
  every vehicle's damage. Local/remote ownership cannot affect shared physics.
- Fractional configured-step pose and interpolated degree tables permit small
  movements/rotations. Source-reference calls retain original narrowing and table
  values. Deterministic maths, saturating casts and explicit wrapping preserve
  defined cross-platform numeric boundaries.
- Stable player ordering resolves exact collision dominance ties. Race tie
  winners use seeded selection. These are multiplayer game policies, not forces.
- ECS separates collision, driving, progress/repair and stunt phases while
  retaining their source dependencies. Rendering, audio, Java network ownership,
  replay recording and AI controller choices are outside the solver port.
- Original car geometry, statistics, tracker transforms and pile geometry have
  independent Java fixtures. Modern format validation rejects malformed content;
  generated visual wheels, effects and repair presentation differ from Java.
- Revised mode's contact/traction rules are intentional model differences,
  not necessary timestep conversions. They remain unqualified as a complete
  handling solution.

## Comparison map

All Java links below use the same pinned revision.

| Rust boundary | Java reference | Review scope |
| --- | --- | --- |
| `legacy_physics/movement.rs` | [Mad.drive, L255–1512](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L255) | Inversion flags, contact/control latches, acceleration, steering, wheel construction, grip, roughness, ground/trackers, torque, reconstruction and destruction delay. |
| `legacy_physics/chassis.rs` | [Mad.drive, L1274–1445](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274) | Candidate compression angles, signs/selection and direct wheel reconstruction. |
| `legacy_physics/stunts.rs` | [Mad.drive, L1703–1849](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1703) | Stunt travel/rewards, ground waiting, capsized recovery, reserve and power decay. |
| `legacy_physics/collision.rs` | [Mad.colide](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2217) | Directed dominance/caught state, envelopes, wheel pair order, push/lift, damage and effect draws. |
| `legacy_physics/damage.rs` | [Mad.regy/regx/regz](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1887) | Force thresholds/multipliers, affected vertices, orientation classification, alternating squash and hit totals. |
| `legacy_physics/random.rs`, `trig.rs` | [Medium.random and tables](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L219) | Digit cycling, seeded Java LCG replacement, original event comparisons, integer tables and fractional interpolation. |
| `car_stats.rs`, `custom_car.rs` | [CarDefine](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/CarDefine.java) | All 16 built-in records and custom conversion, including source integer divisions and roof selection. |
| `model.rs`, `stage.rs`, `pile.rs` | [ContO](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java), [Wheels](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Wheels.java), [Trackers](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Trackers.java) | Handling geometry, transforms, collision volumes, ground offsets, pile generation, stage boundaries and added rough-road triangles. |
| `race.rs`, `rules.rs`, `legacy_physics/mod.rs` | [GameSparker race loop](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L935), Mad checkpoint/repair blocks | Pair traversal, car order, progress/repair/stunt boundaries and deterministic resets. |

## Verification and open defects

The extracted Java tests pass after the simplification. These cover drive traces,
wall response/RNG, car collisions, damage, stunt/recovery boundaries, statistics,
formats and trig tables; they are not complete-race equivalence evidence.
Same-rate replay and rollback remain strict checks of state restoration.

Actual simulation tests additionally inspect each tick for gross translation
jumps, >90° orientation changes and throttle-only upright-to-inverted flips
within 125 ms. Quaternion distance handles Euler wraps and equivalent poses.
Only explicit round resets, repairs and observed self-right operations reset the
history. Contact and landing do not suppress alarms. A rolling trace records
inputs, position, angles, wheel-speed magnitude, support and trick state.
The translation alarm permits velocity-integrated travel plus one car diameter
of geometric correction. It detects gross teleports; it is not a precise
contact-error budget. These thresholds never compare trajectories across rates.

The authored-track matrix detects rapid flips on stages 1, 2 and 26 in legacy
mode. Revised contact alignment clears those rapid-flip cases in this matrix; a
wall-position discontinuity remains flagged. Existing landing, wall escape, rough support,
air-motion and AI scenarios also expose unresolved behavior. Obsolete phase-compensation endpoint budgets were removed and optional-rule
tests now select their mode explicitly. Concrete gameplay failures remain
failing; no Java fixture or trajectory constant has been tuned to clear them.

Next rule investigations should start with these traces: repeated compression
corrections, reconstruction around off-center anchors, full/partial support speed
reconciliation, repeated wall response, and rough impulses. Each fix needs an
explanation of the intended contact/control behavior and tests for nearby
orientations and contact phases. Matching a landing endpoint is not its oracle.

### Reproduced ramp discontinuity

Stage 1, Tornado Shark, seed 0, throttle only, 120 Hz: ticks 357–361 change
visual pitch from 10° through 25°, 48°, 87° to 141° on the first ramp. Both modes
reproduce it. The alarm first fires at tick 361 (about 3.01 seconds). This is a
short contact/rotation failure, not a landing-distance disagreement. The same
matrix also finds rapid inversions on stage 2 at 240 Hz and stage 26 at 60 and
240 Hz. Self-righting half-turns are excluded only when the recovery timer and
roll change identify the original reset; the capsized flag alone lags that reset.

Rust digest fixtures were refreshed for the intentional solver/state-encoding
change. The source-update stage recording changes its hash because removed
adapter fields no longer participate; the configured 120 Hz replay also exercises
the simplified physics. They remain Rust regression hashes,
not Java measurements. No independent Java fixture was rewritten. A fresh oracle
run in this cloud workspace currently needs a JDK (`javac` is unavailable); the
checked-in extracted-Java fixtures run successfully in the Rust suite.

## Bug 1: ramp compression adds rotation in the wrong direction

The dedicated tests `stage_one_first_ramp_does_not_invert_tornado_shark_*` drive
Tornado Shark with throttle only to the first stage-1 ramp, then inspect 250 ms
of motion in revised mode. The 21 Hz control passes. The 120 Hz test fails at
tick 360: physical pitch progresses 0°, 17°, 36°, 67°, 123°. This fails on actual
chassis inversion, independently of the delayed capsized flag or visual smoothing.
The broad motion matrix is retained as exploration; this named regression covers
one reported gameplay failure. Passing does not require matching Java pitch,
trajectory or jump distance. The source-rate control is diagnostic evidence, not
an acceptance trajectory. Its inputs and upright criterion must stay fixed
when evaluating the fix.

Temporary internal tracing (removed after the investigation) localized the
feedback to `chassis::source_alignment`, matching Java's compression heuristic.
At entry, projected front/rear wheel coordinates imply about 5.2° pitch, but the
source `acos(distance/rest_length)` rule adds 17°. On the following tick, current
pitch is 17° and projected wheel geometry implies about 11.8°. The source instead
adds another 19°, producing 36°. Subsequent ground projection shortens the wheel
pair further, producing still larger additions. The sign comes from relative
vertical velocities, not the signed discrepancy in wheel geometry. The relevant
corrections here are the compression branch, not its separate one-degree fallback.

At low Hz the car advances much farther between these operations. At high Hz it
receives multiple large, self-amplifying corrections while crossing the same
ramp entry. `acos` of wheel-pair shortening is not a signed angular error and
need not shrink proportionally with a smaller movement step. This is a flaw in
the inherited rule, not a transcription error or a reason to multiply its output
by a fitted timestep factor.

### Revised implementation and results

Revised mode now keeps the source alignment calculation on the unconstrained
integrated wheel points, then adds only the signed orientation change caused by
contact projection. Front/rear and left/right axle centers define pitch and roll
in the current heading frame. Angles come from `atan2` of those directions,
without inferring a turn from lost axle length or multiplying a correction by
tick duration. There is no new persistent state or physics substep.

Contact defines axle lines, not a new front/rear identity. A wall can fold the
projected span through zero. The first prototype interpreted that as a half-turn;
the retained implementation chooses the closest line orientation (modulo 180°)
and leaves a fully collapsed axle undefined. This is axis ambiguity resolution,
not a tuned rotation cap. A real stage-1 Nimi boundary test reproduces the
prototype's unwanted inversion and protects against reintroducing it.

The original stage-1 reproducer is unchanged: both its 21 Hz control and 120 Hz
regression now pass. Twelve nearby offset/oblique approaches at 21, 120 and
240 Hz pass the same upright-entry check. Unit cases cover signed tilt reduction,
heading, inverted poses and collapsed/reversed spans. Exact snapshot/digest tests
verify that no-contact airborne behavior is preserved; GGRS replay covers both
modes through the stage-26 jump. Independent Java fixtures and the legacy replay
hashes remain unchanged.

The broader track matrix no longer reports rapid inversions in revised mode.
It still flags a stage-1 Nimi wall-position jump at 60 Hz. Longer standard/table
ramp tests also remain failing in revised mode: some cars gradually overturn
later in the approach/flight rather than producing the original rapid entry
flip. These are open observations and regressions, not justification for
relaxing limits or claiming all ramp behavior is fixed. Legacy remains the
original comparison path and retains its known failures.

Enable the change with `[race] physics = "revised"`. This changes shared physics,
so all network participants must use the new build (protocol 62, content
fingerprint v16). The default stays `legacy` during qualification. Playtesting is
still needed to judge handling; passing these checks does not require matching
Java pitch, trajectory or jump distance.
