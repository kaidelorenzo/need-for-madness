# Physics baseline audit

Reviewed against multiplayer Java commit
[`f0874f9`](https://github.com/catb0t/need-for-madness-source/tree/f0874f99c6630085da1d57a51874f68a712a8908),
2026-10-25. This supersedes earlier rate-adaptation conclusions in the ramp,
traction, rough-road and contact investigations. Those documents remain evidence
of experiments, not specifications for the current solver.

This document records the initial baseline and the subsequent Revised fixes.
The latest landing change is [Revised ground restitution](#revised-ground-restitution);
[physics.md](physics.md) summarizes the current modes.

The initial baseline converted explicit rates and durations. It left contact rules,
geometric heuristics, event responses and thresholds in their original form.
That removed speculative compensations without resolving high-rate gameplay
defects. The fixes and remaining failures below qualify the current solver;
this audit is not a claim of glitch-free physics.

## Rules and configuration

`[race] physics = "revised"` is the default for clients, servers and rooms. It
enables signed wheel-geometry alignment, partial-wheel horizontal traction,
rough-road support mesh, separating-wheel horizontal contact skin, mesh penetration
projection, an inverse-consistent chassis reconstruction and partial-contact
self-righting. `physics = "legacy"` retains
source-shaped rules with elapsed-time integration; it is not literal Java
frame-by-frame parity at every Hz. These rules are independent of tick rate, including
at the authored timestep. Neither mode retains the removed numeric workarounds.
Future rule fixes should be added deliberately to this branch, with a short
reproducer, rather than implicitly activated by choosing a higher frequency.

The rule mode is a shared race option: manifests and lobby settings carry it,
content fingerprints distinguish it, and dedicated servers pin it to their race
defaults. Protocol 71 rejects older builds; there is no compatibility adapter.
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
mode. Revised contact alignment and wall constraints clear those inversion and
position-jump cases in this matrix. Wall escape now passes after the pressure
fix below; AI scenarios still expose unresolved behavior. Obsolete phase-compensation endpoint budgets were removed and optional-rule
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

Revised mode uses signed wheel geometry for both movement-induced rotation and
contact projection. The initial ramp fix preserved the source free-flight
compression/minimum-degree rule; the rough-recovery investigation below found
that this could still destabilize nearly stationary uneven support. The current
rule compares the rigid wheel geometry before movement with the final projected
points. Velocity integration already supplies elapsed time, so the resulting
geometric correction gets no additional timestep multiplier. There is no new
persistent orientation state or physics substep.

Contact defines axle lines, not a new front/rear identity. A wall can fold the
projected span through zero. The first prototype interpreted that as a half-turn;
the retained implementation chooses the closest line orientation (modulo 180°)
and leaves a fully collapsed axle undefined. This is axis ambiguity resolution,
not a tuned rotation cap. A real stage-1 Nimi boundary test reproduces the
prototype's unwanted inversion and protects against reintroducing it.

The original stage-1 reproducer is unchanged: both its 21 Hz control and 120 Hz
regression now pass. Twelve nearby offset/oblique approaches at 21, 120 and
240 Hz pass the same upright-entry check. Unit cases cover signed tilt reduction,
heading, inverted poses and collapsed/reversed spans. Uniform-translation and
tiny-wheel-motion tests check that rotation comes from actual geometry; GGRS replay covers both
modes through the stage-26 jump. Independent Java fixtures and the legacy replay
hashes remain unchanged.

The broader track matrix no longer reports rapid inversions in revised mode.
After the wheel-motion follow-up, the standard/table ramp sweep also passes
in revised mode. The revised authored-track motion matrix now passes; the legacy cases retain
four inversion alarms. The combined-landing matrix now passes; the full stage-26
trick-jump scenario now passes after the reconstruction correction. These observations do not justify relaxing limits or
claiming all ramp behavior is fixed. Legacy remains the
original comparison path and retains its known failures.

Revised is now the default. Select `[race] physics = "legacy"` for comparison.
These are shared physics choices, so all network participants must use the new
build (protocol 67, content fingerprint v21). Playtesting is
still needed to judge handling; passing these checks does not require matching
Java pitch, trajectory or jump distance.

## Bug 2: poor recovery after a rough-ground landing

A named car-motion test drops Tornado Shark onto the authored bumpy-road model
at 135° roll and a forward wheel speed of 50, with neutral inputs. It must regain
at least half a second of supported upright motion within six seconds. The
21 Hz control passed before the fix; at 120 Hz it never achieved supported
upright motion. The test's inputs, time limit and upright requirement were kept
unchanged throughout the investigation.

Two interacting rules prevented recovery. First, a tiny difference in wheel
vertical velocities could command a whole degree of rotation on every tick,
even when it described negligible wheel movement. A separate simulation test
with ±0.001 wheel velocities reproduces that visible rotation without contact;
the revised geometric rule makes it stay below one degree over half a second at
21, 120 and 240 Hz. The old exact cross-mode airborne-equivalence check was
replaced: changing this inherited wheel-motion rule is intentional. Java source
fixtures and same-mode replay remain strict.

Second, the recovery timer only counted the driving solver's full-support latch.
The roof could be in real partial contact for hundreds of ticks without enough
of those ticks qualifying. Revised mode now lets any actual support count toward
the original delay. Unsupported time pauses the clock, upright episodes clear
it, and full-support ticks are not counted twice. The original start-speed test,
30 authored-update delay and half-roll recovery operation remain intact. No
recovery freeze, shortened timeout, extra clearance reset or pose override was
retained. A timer-policy test covers pauses in flight and exact supported time.

The unchanged 21/120 Hz landing regressions pass. The final recovery matrix
covers 90 cases: 20/21/60/120/240 Hz, 135°/180° rolls, initial speeds 0/25/50 and
three seeds. Every case regains at least half a second of supported upright motion
within six seconds. The stationary and slow oblique 240 Hz gross-launch checks
also pass after the reconstruction fix below. These are bounded handling checks,
not a qualification of every surface, car, speed or contact phase. See
[rough-road recovery](rough-road-recovery.md).

## Bug 3: a tilted chassis moves against its wheel velocities

The rough-road report also exposed an excessive launch at 240 Hz. An isolated
free-fall test makes the error clearer: a tilted car with zero horizontal wheel
velocity drifted horizontally, and could move upward while every vertical wheel
velocity pointed downward. At 21 Hz, its origin rose about 25.7 solver units in
the very first update despite downward velocities. Higher rates repeated the
position error more frequently. This is not a trajectory difference or a timer.

The wheel layout is off-center relative to the model origin. The source
reconstruction does not subtract its complete rotated offset from the projected
wheel centroid. Revised mode now explicitly inverts wheel construction: rotate
the local anchors and ground offset with the same roll/pitch/heading operations,
then subtract their centroid from the projected world centroid. This replaces
the erroneous geometry instead of scaling its drift or adding a midpoint bias.
There is no additional pose history or integration clock.

The unchanged free-fall regression now has downward-only vertical movement and
no uncommanded horizontal translation at 21, 120 and 240 Hz. The previously
failing slow oblique 240 Hz launch regression passes, as does the revised
standard/table-ramp sweep and complete stage-26 trick-jump test. Independent
Java fixtures and the explicit legacy replay hash still pass. The old source
reconstruction remains in legacy mode for comparison.

## Bug 4: partial-contact grip holds an axle in the air

The rear-first 45° landing at 240 Hz finished with one axle about 82 solver
units (82 cm) above the flat ground and all four vertical velocities zero.
Java's `cntouch` timeout promotes prolonged partial contact to `mtouch`. The
vertical traction branch then approaches the slope-following target for all
four wheels, including the unsupported ones. At rest that target is zero.
Gravity moves them briefly before grip cancels their velocity. That remaining
per-step movement shrinks quadratically with timestep, so the apparent settling
rate falls as the update frequency increases. This is a force/contact eligibility
bug rather than a reason to scale a geometric constant.

Revised mode prepares the original vertical grip correction in the source wheel
loop but consumes it only when that wheel acquires ground, horizontal-tracker,
or slope support in the same movement pass. Overlapping trackers cannot apply
it twice. Unsupported wheels retain gravity. The timed driving-support latch,
horizontal traction, bounce impulses, five-unit skin, self-righting delay and
legacy path are unchanged. Rough-road velocity assignments still override any
earlier grip for their selected wheel, retaining Java's ordered assignment
semantics. There is no persistent contact cache, new timer or fitted damping.

The named one-axle reproducer fails before this change and passes afterward.
A four-rate one-tick tilted-support test also verifies that an unsupported axle
retains downward velocity and descends. A 48-case ordinary oblique-landing sweep checks that every wheel reaches the
flat plane and stays there for half a second at 20–240 Hz. Rear-first landings
also replay through GGRS at 120/240 Hz. A 96-case single-step fully supported
rough-road check retains the legacy vertical kicks and RNG state. The 90-case
rough-ground recovery matrix still passes.

This exposed an exact-90° side case in the revised direction solver: the wheel
geometry remained vertical and could not resolve falling upper wheels into a
roll. Bug 5 below addresses that separate geometric degeneracy.

## Bug 5: a vertical axle cannot turn from direction alone

A neutral Tornado Shark landing at exactly 90° roll remained on its side. The
unsupported wheels kept accumulating gravity while the rigid chassis could not
realize their motion. The named motion regression failed at 20 Hz before the
fix; the same failure also affected higher rates. This is a blind spot in the
revised axle-direction calculation, rather than a fresh claim of a Java bug.
Java's compression/minimum-degree heuristic can incidentally turn out of this
pose; revised mode deliberately removed that arbitrary minimum in Bug 1.

Contact can shorten a vertical axle without changing its direction. Normalizing
the span therefore discards the deformation that should turn the car. The
wheel plane is offset from the chassis origin: the contact displacement has a
moment arm even though the axle direction stays vertical.

Revised mode now retains the unconstrained wheel points and their translated
chassis origin for the current pass. When contact compresses a vertical span
without a transverse component, `singular_contact_alignment` fits the projected
points about that origin. Its planar least-squares angle is `atan2(sum cross,
sum dot)`. The offset determines the direction and the contact displacement
determines the amount. The same rule resolves roll and pitch degeneracies;
ordinary direction fitting still handles nondegenerate spans. No angle threshold,
minimum turn, time multiplier, damping, random choice, or persistent state was
introduced. The fit is restricted to the missing degree of freedom so ordinary
ramp/landing geometry retains direction fitting.

Actual simulation checks in `jump_tests/side_support.rs` cover the original side landing at 20/21/60/120/240 Hz,
216 side/near-side cases across headings and translated world positions, and 18
vertical/near-vertical pitch cases. They require upright full-wheel support for
half a second, bounded wheel velocities and no unexplained single-tick half-flips.
Airborne and zero-offset controls verify that the solver does not invent a turn
without a contact moment. Exact-side replay matches GGRS rollback at 120/240 Hz.
The existing combined-landing matrix, 48-case hovering-axle sweep and 90-case
rough-road recovery matrix pass without relaxing their limits. The source path
and Java fixtures remain unchanged. AI, wall-response and explicit legacy ramp
failures remain separate work.

## Bug 6: separating wheels allow chassis penetration before a late wall snap

The stage-1 Nimi throttle run at 60 Hz jumped backward about 272 solver units
(2.72 m) at tick 556, despite normal wheel velocities corresponding to only a few
units of travel. Front wheels had bounced outward, but rear wheels still drove
the chassis forward: Java moves every wheel point horizontally with the mean
wheel velocity. Its wall branch instead checks the contacted wheel's individual
velocity and skips contact when that wheel separates (except for radius 287).
The front points could therefore enter the wall for several updates. When grip
turned their velocities inward again, the accumulated overlap was projected
out at once. Source per-wheel shifts amplified that delayed correction.

Revised mode separates positional eligibility from impact response. A penetrated
wheel is constrained if it is inward-moving or started on the wall's allowed
side. Separating contact receives projection without restitution, impact damage,
impact RNG draws, or a newly armed skid state. The start-of-step rigid wheel
points supply sidedness; no persistent contact cache or timer is added. This
also replaces Java's radius-287 exception in revised mode with a geometric rule.
One-sidedness matters: unconditionally projecting separating points caused cars
arriving from the open back to jump to the solid face, so those arrivals remain
unconstrained. Genuine inward impacts retain the source force, projection,
damage and RNG formulas. Legacy mode retains the complete original gate.

The actual authored Nimi run has a named regression and unchanged gross-motion
limits. A short custom-wall simulation fails before the fix with about 46 cm of
penetration in one step; after it, all four wall normals at 20/21/60/120/240 Hz
stay outside. Separate runs at tracker radii 100, 287 and 600 verify that positional-only
contact adds no impulse or damage and that open-back separating arrivals retain
their integrated motion.
The same scenarios replay through GGRS at 120/240 Hz. The existing 30 revised
stage/car/rate cases in the 15-second authored-track motion sweep now pass.
Its remaining alarms are the four legacy inversions. The 48 ordinary-landings,
90 rough recoveries, vertical-span cases and extracted Java fixtures still pass.

This fixes delayed positional constraint enforcement, not the whole wall model.
The source per-wheel projection scheme remains. The separate high-rate
wall-escape failure is addressed by Bug 7 below. No collision impulses were scaled, no correction
was clamped to fit a test budget, and no motion threshold was relaxed.

## Bug 7: drive pressure repeatedly resets speed against a wall

A correctly placed stationary Tornado Shark, with its front axle on a wall,
only moved about 9 cm along it at 120 Hz while holding full throttle and full
steering for three seconds (about 3 cm at 240 Hz). The same controls drive away
near the source rate. This is a real control stall, not just a misleading
clearance measurement. A named motion regression requires moving farther than
one car width during that three-second interval; it failed before the change.
The older four-face escape test also failed, despite granting three seconds to
reach its unchanged 100-unit clearance limit.

Horizontal grip pushes stopped front wheels inward. Treating that drive-created
velocity as a fresh collision reflects it and arms `skid = 2`, which reconciles
driving speed to the restricted wheel motion on the next tick. Repeating this
at high rates holds speed low, and the source speed-dependent steering barely
turns the car. This couples a continuous force to a new discrete impact every
update. It is not a reason to increase steering strength or scale restitution.

Revised movement now retains the wheel velocities immediately before horizontal
grip in the same local wall-contact context as the start-of-step positions.
A constrained wheel with no inward pre-grip momentum has its drive-created
normal velocity set to zero, without restitution, impact damage/RNG or arming
another speed reconciliation. Genuine inward momentum retains the source
impact response. No speed threshold is used: an actual 0.5-unit incoming impact
still bounces, even with throttle applied. This restores the force/impact
distinction discussed in the historical contact review, but does not restore its
all-wheel impact response or any rate-dependent impulse adjustment. Legacy mode
keeps the complete Java branch and fixtures.

The original escape test now passes for both steering directions against all
four wall faces at 20/30/59/120/144/240 Hz, with unchanged inputs, duration and
clearance threshold. The clean-contact motion regression passes at 21/120/240
Hz. Stationary-pressure versus slow-impact checks pass at 20–240 Hz, and the
steering escape replays through GGRS at 120/240 Hz. The authored-track motion
sweep still clears all revised cases; its four legacy inversions remain.
No new clocks, rollback fields, fitted constants or timestep multipliers were
added. The normal force constraint is applied at every configured tick.


## Bug 8: a separating rebound reacquires the flat-ground contact margin

A Tornado Shark with upward wheel velocity could not leave ordinary flat ground
at 120/240 Hz. Java's five-unit acquisition margin projected its wheel points
back to the surface even while they were separating. A smaller timestep makes
an otherwise valid upward displacement more likely to remain inside this margin.
The same defect reproduces over two actual ticks: land with downward wheel
velocity, receive the original restitution impulse, then fail to move upward.
Both named motion regressions fail at 120 Hz before the fix and pass at
20/21/60/120/240 Hz afterward.

Revised movement now applies its existing rough-ground separating-contact rule
to ordinary ground and horizontal trackers too. In the acquisition margin, an
upward-moving wheel does not acquire contact. Actual penetration is still
projected regardless of velocity. The five-unit margin, gravity, restitution,
orientation fitting and body following are unchanged; there is no new tolerance,
time multiplier or bounce-strength adjustment. Legacy retains Java's branch.
The shared physics fingerprint is v22 and the network protocol is 68.

This is a contact-release fix, **not a complete fix for excessive landing spin**.
The optional `report_landing_response` uses common pre-impact Tornado states,
neutral input, four orientations, stationary/forward motion, and one-second
windows to separate physical rotation, body rotation and upward velocity.
It compares the source-shaped Rust path at 21/120 Hz with Revised at both rates;
it does not execute Java or assert cross-rate trajectory equality.

For example, the stationary rear-first 20-degree case at 120 Hz originally
travelled about 89 degrees physically in one second, versus 46 at 21 Hz.
Contact release reduces that to about 75 degrees, but the 45-degree and side
cases do not improve consistently. Peak upward mean wheel velocity is not
consistently larger at 120 Hz. Physical angular response and the source's
per-update body-following/snap logic still need separate investigation.
These measurements are observations, not target values for fitting constants.


Validation: 152 simulation unit tests pass; the same four AI failures and one
explicit Legacy ramp-entry failure remain. The source fixtures and GGRS
integration tests pass, as do protocol tests and Clippy. The authored-track
motion sweep still clears all 30 Revised cases and reports only the same four
Legacy inversion alarms. The existing landing/recovery limits were not changed.


### Follow-up: angled landing response

The user's report is Tornado Shark landing off-level at 120 Hz. The short
`trace_angled_landing` follows the physical wheel velocities and pose through
first rear-axle and front-axle impact. In the 20-degree rear-first case, Revised
at 21 Hz exits these impacts with front/rear vertical velocities only about
0.7 authored velocity units apart. At 120 Hz the difference is about 8.6.
The subsequent airborne rotation follows this residual velocity difference;
it is not solely the body-following filter.

The source normal-velocity response is equivalent to restitution
`max(1.1, cd.bounce + min(0.4, (abs(sin(roll)) + abs(sin(pitch))) / 3)) - 1`.
It is applied independently to each incoming wheel. The first axle's impact
changes the attitude seen by the second axle. Finer sampling changes that
second attitude, hence its restitution, and also separates contacts that a
coarse step processes together. This feedback is not an explicit rate that
should simply be multiplied by elapsed time.

A 126-case timing report covers rear-first 20/45-degree and side-first
20-degree poses at 21/120 Hz, moving the initial height through a five-unit
interval in quarter-unit increments. At 120 Hz the three residual axle-velocity
difference ranges are approximately 8.6–9.7, 15.9–16.9 and 8.9–10.7; at 21 Hz
they are 0.7–1.9, 4.1–5.0 and zero. This is a persistent rate difference in
these short cases, not an isolated initial-height coincidence. These are
Revised-to-Revised observations from the actual simulation, not fresh Java
oracle results or blanket glitch assertions.

A temporary experiment removed only the angle-dependent contribution on flat
ground. It reduced the 120 Hz axle-velocity mismatch in all three cases, but
changed source-rate behavior too and did not eliminate sequential-contact
rotation. That experiment was reverted. Lowering bounce globally or scaling
restitution per tick is not justified by these results. A possible next
redesign is a coherent multi-wheel landing response; its momentum transfer,
recovery and motion regressions need qualification before adoption. No further
runtime physics changes are made by this follow-up investigation.


### Why Java's landing looks calmer: source execution, not only a rate comparison

Fresh execution of the pinned Java movement oracle reproduces all existing
fixtures. Three new 24-frame cases record **wheel velocity bits as well as
pose** for 20/45-degree rear-first and 20-degree side-first drops. Rust's source
entry point passes those checks. These are movement-boundary checks; the oracle
stubs rendering and excludes later race/stunt logic as before.

The previous Revised 21-versus-120 comparison is not a complete explanation of
Java's behavior. In Java's 20-degree rear-first drop, the first contact turns the
physical pitch from 20 to 2 degrees; the next step turns it to 1 degree. After
both axle impacts, their vertical velocities differ by about **5.44**, not the
0.70 observed in Revised at 21 Hz. Java then turns only one degree per update
through much of the airborne rebound. Revised at 120 Hz leaves about 8.60 of
axle-velocity difference in the corresponding equal-state case. Thus restitution
feedback contributes, but does not alone explain the visible rotation difference.

[Mad.drive's angle calculation](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274)
uses `acos(current axle length / rest length)`, signed by wheel vertical
velocities, rather than the axle's change in direction. A shortening axle can
produce a strong leveling turn; an approximately full-length or stretched axle
usually produces exactly one degree, regardless of velocity-difference magnitude.
The strongest pair supplies each chassis angle. Subsequent all-wheel leveling
and vertical grip help the car settle. This combination is the source behavior,
not ordinary integration of an angular momentum vector.

Neither part of that angular heuristic extends directly to smaller timesteps.
For an inclined axle, a small differential displacement can shorten its span
by an amount proportional to `dt`. Near full length, `acos(1 - c*dt)` varies
approximately as `sqrt(dt)`, so repeating it more frequently does not preserve
angular speed. The stretched-span fallback is one degree **per call**. In an
isolated airborne actual-simulation case with identical axle velocities, Legacy
therefore rotates at 20, 21, 60, 120 and 240 degrees/s at those respective rates.
Revised's existing direction fit produces approximately 26.87–26.99 degrees/s
across the same rates. A regular regression protects this short uninterrupted
free-flight case; no cross-rate landing endpoint is asserted.

An ablation replacing only Revised's direction fit with the source angle rule
(retaining Revised contact and reconstruction) makes high-rate angular travel
worse. Conversely, extending post-reconstruction nonpenetration projection from
rough mesh to ordinary ground does not remove the residual axle-velocity mismatch
or materially improve the 120 Hz cases. Both experiments were reverted. This
rules out restoring the complete angle heuristic or merely adding that projection
as a solution to the reported landing response.

**Design boundary for the next change:** keep the continuous wheel-direction fit;
address how a landing generates translation and rotational wheel motion. Java's
calmer result depends partly on coarse contact sampling and partly on an angular
heuristic that limits many rebound turns. A revised contact response must make
those effects intentional and consistent in time, while retaining asymmetric
landings, rebounds and recovery. The evidence does not yet establish that a new
multi-wheel impulse solver, a shared landing coefficient or a suspension model
is the smallest sound replacement. Do not implement one solely from the earlier
axle-velocity observation, and do not add a rate-dependent restitution multiplier
or a cap fitted to the measured landing angles. No runtime solver changes are
included in this investigation.


### Contact/pose consistency investigation

The ignored actual-motion reproducer
`an_isolated_corner_rebound_moves_the_contact_point_outward` isolates a single
Tornado Shark corner landing on a raised horizontal patch at 120 Hz. All four
wheels initially descend at the same speed. After the source-shaped impact, the
contact corner's stored vertical velocity is -8.242 authored units (upward).
A one-tick free-flight probe from that snapshot removes the raised patch so a
second positional correction cannot hide the outgoing motion. Gravity leaves
the stored velocity upward (-7.031), yet the actual rigid contact point moves
from y=-249.718 to -248.792: **0.926 cm inward**, with positive y pointing down.
This is a motion inconsistency, not an assertion that a different Java endpoint
is a glitch. The repro intentionally fails and stays ignored pending a qualified
fix. The other landing regressions are unchanged.

The runtime advances all wheel points horizontally by the mean velocity, but
vertically by each wheel's independent velocity. Revised fits a rigid chassis
to the resulting/projected patch. That fit discards stretching and warping,
while the stored velocity changes still describe unconstrained wheel motion.
For a rigid edge r, the unconstrained length rate is `r dot delta_v / length`;
the per-tick angled trace now reports that strain alongside pose and velocities.
It is an observation of the fit's input, not an energy-creation oracle. This
mismatch offers a mechanism for repeated correction after a nominal rebound;
it does not establish that it explains every high-rate landing difference.

Experiments were disposable and **none are adopted**:

- Fitting all wheel velocities to rigid motion and integrating individual
  horizontal velocities reduces several angled rebounds, but changes the
  source's separate yaw/grip model and breaks wall/support/recovery checks.
- Fitting only normal velocity changes preserves the source horizontal model
  and can reduce the 120 Hz rear-first 45-degree case's accumulated rotation
  from roughly 150 to 63 degrees. That improvement is insufficient evidence:
  projection changes the effective response at contact. On the isolated corner,
  its stored post-impact velocity becomes +4.121 (still inward), and actual
  inward motion is unchanged. For a level rectangular patch, the corner response
  factor is 3/4; projecting a nominal 100 -> -20 point bounce alone instead
  yields +10 at that contact. This is not preserving the original restitution.
- A further prototype linearizes the existing chassis fit, accounts for its
  effective normal response and solves the four contact inequalities using
  finite active-set enumeration. It makes the corner probe move outward
  (y=-249.718 -> -250.926), with upward stored velocity still about -8.242.
  However, it worsens several complete angled landings and traps near-vertical
  recovery cases. Matching local outgoing contact velocity alone does not make
  the complete source/revised hybrid coherent.

The rough-road experiments also demonstrate why continuous ground contact is
not an adequate diagnosis by itself: some rejected cases stay upright for over
four seconds with hundreds of supported ticks, yet hop too frequently to achieve
half a second of uninterrupted contact. Existing recovery assertions were not
relaxed to accept a prototype.

The next implementation must align **position constraints, the velocity state,
and contact response**, including the source recovery lever arm. Simply adding
an angular ceiling, projecting velocities after the fact, or rescaling bounce
strength does not address that contract. The original movement/traction/air
control rules need not be replaced wholesale, but a replacement chassis-contact
boundary must be qualified as a unit. No new tuning constants, physics mode,
network version or runtime rule is introduced by this investigation.


### Revised ground restitution

Following the contact/pose investigation above, replacement chassis-contact
prototypes were tested against the complete landing, ramp and recovery checks.
A persistent rigid-chassis linear/angular velocity model passed the isolated
corner-rebound probe, but changed the handling substantially: one version took
roughly 258 degrees of rotation in the 120 Hz rear-first 45-degree observation,
versus 150 in the existing solver, and failed vertical/rough recovery cases.
Simultaneous contact constraints removed wheel-order bias without resolving
those handling regressions. Variants using a geometric center of mass, wheel
masses or roof contacts also introduced ramp/recovery failures. These prototypes
were discarded; their passing corner probe was insufficient qualification.

The retained change is smaller: **Revised uses the car's base restitution for
horizontal support**, `max(1.1, cd.bounce) - 1`. Both the base ground/rough support
loop and elevated horizontal trackers use this rule. Legacy preserves
[Mad.drive L904–L912](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L904)
and its tilt bonus, including the corresponding elevated-tracker response.
Slope penetration feedback and wall response are unchanged.

The source bonus changes restitution as the chassis rotates. With staggered
axle contacts, the first impact changes the attitude used for the next impact;
wheel rebounds therefore differ even before accounting for elapsed gravity.
Coarse updates often process those contacts at one attitude. This makes the
bonus sensitive to contact sampling, rather than an acceleration or another
quantity that should be multiplied by elapsed time. Revised now treats the
coefficient as a property of the car. This deliberately changes 21 Hz handling
as well as 120 Hz handling; preserving the bonus at the source rate and fading
it by tick frequency would introduce another artificial rate-dependent rule.
The source minimum and each car's base handling value remain intact.

One-second neutral Tornado Shark drops, starting from the same source-derived
pre-impact state (zero horizontal speed), show the following accumulated
physical pitch/roll travel. These measurements assess the change, not desired
endpoints or assertions that every different trajectory is a glitch:

| Landing pose | Before, 21 Hz | Revised, 21 Hz | Before, 120 Hz | Revised, 120 Hz |
| --- | ---: | ---: | ---: | ---: |
| Rear-first 20° | 46.60° | 45.61° | 74.53° | 40.01° |
| Rear-first 45° | 84.27° | 70.23° | 149.70° | 78.34° |
| Side-first 20° | 20.00° | 20.00° | 105.89° | 43.60° |
| Roll 40° / pitch 20° | 179.40° | 82.53° | 217.32° | 84.01° |

`staggered_landings_do_not_gain_a_tilt_dependent_rebound_bonus` drives actual
landings at 20, 21, 60, 120 and 240 Hz over all four poses, on both the ground
and a raised horizontal platform. It observes impact speeds, then measures the
actual rigid wheel-centroid motion in a free-flight probe. Upward rebound must
not exceed the car's base restitution times the largest incoming wheel speed;
gravity between impacts can reduce it. The regression fails before the change
(first failure: 20 Hz, 45-degree rear landing, measured upward centroid speed
36.67 versus the material bound 27.31) and passes all 40 revised scenarios.
This checks excessive outgoing motion, rather than a chosen landing distance.

The isolated corner's stored-velocity/pose inconsistency remains unresolved,
and its known-failing reproducer remains ignored. This change reduces excess
bounce and accumulated rotation; it does not establish that all fast angular
motion is fixed. Complete angled-landings, rough recovery and ramp checks still
qualify the retained solver, and playtesting should assess its revised feel.
The content fingerprint is v24 and wire protocol is 70 so builds using different
rebound rules cannot silently share a race.

Validation: the complete `nfm-sim` library suite with `legacy-oracle` has 154
passes and the same five pre-existing failures (four AI checks and the explicit
Legacy ramp-entry check). Running the suite with those five baseline failures
excluded also passes all 33 integration tests, including Java fixtures and
rollback. The content continuity run retains the same four Legacy inversion
alarms; every Revised stage/car/rate case passes. Protocol tests and Clippy pass.


## Bug 9: overlap repair absorbs an outgoing rebound

A separating point can still overlap its support after the preceding chassis
fit. The horizontal-support loop correctly projects the overlap out, but it also
consumed the prepared tyre-grip correction and reacquired driving support.
Vertical grip approaches the driving target, usually zero on flat ground, so
this can reduce or completely cancel a weak rebound. Smaller tick displacements
make residual overlaps more likely to persist into another update. This is
separate from the tilt-dependent restitution issue: increasing restitution to
overpower that damping would hide the unwanted contact force.

Revised now performs position repair alone when pre-grip vertical momentum and
the current wheel velocity both indicate separation. It does not consume grip,
produce another impact event or count that repair as support. Newly generated
rough impulses retain their original source ordering. Both the ground/rough
support path and elevated horizontal trackers use the same distinction.

`correcting_a_small_overlap_does_not_absorb_an_outgoing_rebound` starts the real
simulation with a two-centimeter overlap, prior driving support and upward
velocities of 2, 6 or 12 authored units. It covers 20/21/60/120/240 Hz on the
ground and a raised platform, excluding cases where gravity has already ended
the rebound. Outgoing speed must change only by gravity, support must release,
and sufficiently strong rebounds must move the actual car away on the following
step. Before the fix, the 120 Hz / -12 case returned -8.195 instead of -10.789;
weaker cases can be clamped to zero. The revised cases pass without altering
restitution, gravity or penetration-repair distance.

The earlier corner velocity/pose mismatch remains open; this force/repair
separation does not claim to solve that geometry problem.

## Bug 10: full contact bypasses body following

The source full-contact block snaps the physical angle near 0/180 degrees and
writes that same value directly into the visible body angle. Revised geometric
alignment can already settle the physical wheel pose while the visible body is
still following it. The subsequent full-contact assignment then bypasses that
follower regardless of the visible error. In a reproducer with a flat physical
chassis and 30 degrees of visible pitch, acquiring four-wheel support at 60 Hz
changed visible pitch directly to zero in one update.

Revised keeps physical support alignment but allows the body follower to finish.
It runs even when a stationary car acquires full support. The source large-error
update is `remaining = error / 2 - 2`; its elapsed-time extension is
`remaining = max(0, (abs(error) + 4) * exp2(-elapsed) - 4)`, with signed shortest-turn
angles. This preserves the source easing instead of applying a whole authored
update's chase correction at every high-frequency tick. The two/four-degree
terms come from the source follower, not an angular-velocity ceiling. Legacy
keeps its integer chase and direct full-contact assignments.

Steering bank is included in the followed target pose. Repeatedly adding that
pose offset after an elapsed-time follower would otherwise accumulate roll.
`full_wheel_contact_does_not_teleport_a_lagging_visible_body_flat` verifies real
contact keeps the physical chassis settled while the body approaches it at
60/120/240 Hz. A separate subdivision check verifies the follower gives the
same constant-target result over the same elapsed interval. Existing maximum
steering/body-rock, landing recovery, rough-kick ordering and rollback checks
remain part of qualification. Because source collision/damage uses the shared
body angles, the content fingerprint is v24 and protocol is 70.

The proposed landing-coefficient latch was also tested and discarded: it
restored stronger bounce but increased the 120 Hz rear-first 45-degree case's
rotation to about 160 degrees, versus about 150 before the restitution change
and 78 with the retained base coefficient. The retained fixes address support
and body-following behavior without adding landing episode state or timers.


Validation for bugs 9/10: all new motion/follower regressions pass. With
`legacy-oracle`, the library has 157 passes and the same five baseline failures
(four AI checks and the explicit Legacy ramp entry). Excluding those five also
passes all 33 integration tests, including Java fixtures and rollback. Content
continuity retains only the four known Legacy inversion alarms; all Revised
stage/car/rate cases pass. The game suite passed 237 tests, with one regional
lobby timeout that passed separately on an isolated retry; one diagnostic is
ignored. Clippy and protocol tests pass. Road-flicker validation is numerical
and headless here; the slope-bias change still needs a visual check on the
player's GPU.


## Bug 11: the rigid fit reintroduces ground penetration

The landing sweep's original 3,000-case upright matrix reported support-point
penetration in 2,780 cases. These are violations of the geometric constraint,
not 2,780 independently established visible glitches. The first saved case is
Tornado Shark, 20 Hz, pitch 0°, roll -30°, initial descent 10, no forward speed,
seed 0. Two ticks after starting just above contact, the physical rigid support
point is 1.896 cm below the floor even though the temporary wheel points were
already projected out.

Fitting/reconstructing the rigid shape can discard part of a temporary wheel
patch's correction. Revised now reapplies the ground constraint to the actual
rigid support points after reconstruction, translating the body upward by the
largest positive penetration. The same correction previously applied only to
rough meshes under partial support. Its scope now includes the base floor and
full support. There is no tick-rate multiplier, angular correction, velocity
change or new persisted state in this repair. Elevated tracker response is not
replaced, and Legacy remains source-shaped.

The expanded [landing suite](physics-testing.md#landing-sweep) passes all 5,208
landings and 180 rebound cases. The new focused Tornado test preserves the
original failing inputs without a Java endpoint target.

Qualification also exposed a misleading old test proxy: near-vertical Tornado
cases briefly reach virtual upper-wheel velocities around 209–211.5 while
actual motion remains continuous and the car satisfies the existing six-second
recovery and half-second stable-support requirements. A fixed 200-unit internal
velocity limit was replaced with an actual displacement budget and finite-state
check. Rotation and recovery requirements remain unchanged. A broader
contact-orientation fit was tested instead, but introduced a 26 cm wall
penetration and was discarded; it is not part of the retained solver.

The shared motion observer now checks physical orientation as well as the
lagging visible body. Its intentional self-right exception uses the source's
counter reset, support and post-stunt capsized flag. An exact 180-degree visible
angle delta was an invalid event marker because ordinary following happens in
that same tick: the Nimi 240 Hz reproducer moves about 179.7 degrees during its
scripted half-roll. Tests still reject ordinary contact snaps and natural clock
resets that do not identify that explicit operation.

### Corner motion remains inconsistent

The expanded isolated-corner report shows a stored-upward/actual-inward
contradiction in 44 of 48 probes: all twelve Tornado, Crab and Nimi cases, plus
eight Masheen cases. In the other four Masheen probes (21 Hz), gravity reverses
the weak stored rebound during the probe, so they do not meet the contradiction
condition. The floor repair cannot hide the result: these probes remove the
raised patch and take place far above the base floor.

For a level rectangular wheel layout, linearizing the direction fit explains
why simply reversing one stored wheel velocity is insufficient. Actual corner
normal velocity is approximately 3/4 of that corner's stored velocity, plus
1/4 of each adjacent corner and minus 1/4 of the opposite corner. With uniform
incoming velocity V and restitution e=0.2 at one corner, this is
`V * (1 - 0.75 * (1 + e)) = 0.1 * V` inward before adding probe gravity,
although the stored corner velocity is `-0.2 * V`. The geometric fit discards
patch deformation; the source-shaped velocity response still describes it.

Increasing bounce above a threshold can conceal this mismatch without fixing
its representation. A replacement must make contact response and actual rigid
motion agree while preserving complete landing, wall, ramp and recovery
behavior. The known failing corner regression stays ignored rather than being
weakened or declared fixed by the new nonpenetration check.

The semantic content fingerprint is v25 and protocol is 71. The full source
fixtures and same-rate rollback remain independent checks of Legacy fidelity
and deterministic execution, respectively.


Validation (2026-10-27): the expanded landing target passes eight tests with the
corner report deliberately ignored. It covers 5,208 drops and 180 outgoing
rebound/overlap cases. The full `physics-check` equivalent was run without
filtering failures: simulation has 157 passes and the same four AI failures plus
the Legacy ramp-entry failure; all source-fixture and rollback integration tests
pass. Content loading's 19 tests pass. Content continuity passes every Revised
case; checking physical orientation additionally exposes three Legacy-only
inversions, for seven Legacy alarms in that aggregate test. The Legacy runtime
was not changed. Clippy and protocol tests pass.

### Side-landing bounce follow-up

Playtesting still reports weak side-first rebounds. The ignored
`report_side_landing_clearance` observation runs neutral Tornado Shark drops
at 20, 45, 60 and 90 degrees of roll. It measures actual rigid support clearance
above flat ground after the first contact, using the active underside/roof
support offset, rather than stored upward wheel velocities. It also records
time without contact. These observations are not Java endpoint requirements.

| Initial roll | Legacy 21 Hz clearance | Revised 21 Hz | Revised 120 Hz |
| --- | ---: | ---: | ---: |
| 20 degrees | 100.30 cm | 44.62 cm | 53.94 cm |
| 45 degrees | 145.65 cm | 45.45 cm | 49.05 cm |
| 60 degrees | 192.41 cm | 47.68 cm | 41.00 cm |
| 90 degrees | 302.18 cm | 24.46 cm | 1.03 cm |

Restoring Java's angle-dependent restitution bonus improves bounce, but the
5,208-case landing sweep then reports four physical rotation alarms; its first
reproducer is Nimi, 20 Hz, pitch 65 degrees, roll 75 degrees, descent 100,
forward speed zero, seed zero (95.5 degrees in one update). The experiment was
reverted. Neither the reduced coefficient nor blindly restoring the original
bonus constitutes a qualified side-contact solution. Actual contact-point
response and the rigid reconstruction/velocity mismatch remain open work;
stronger raw wheel rebounds alone cannot establish a correct fix.

Run the observation with:

```sh
cargo test -p nfm-sim report_side_landing_clearance -- --ignored --nocapture
```

`side_first_impact_rebounds_beyond_the_contact_skin` is an explicitly ignored,
known-failing reproducer: at 120 Hz this side-first drop never moves the lowest
active support point beyond the existing five-centimetre contact skin. Its
criterion asks for a visible rebound rather than an exact Java trajectory.
