# Current physics model and qualification boundaries

This is the current contract. The [earlier scaling audit](physics-audit.md),
[authored-gravity interpolation](authored-gravity-flow.md) and
[velocity-frame correction](gravity-contact-velocity.md) record historical
experiments. Endpoint agreement from those experiments does not qualify the
current engine.

## State and units

The deterministic world advances only through configured ticks. Let
`h = (1100 / 53) / tick_hz`: time is measured in authored updates. Spatial units
are authored centimetres; the solver uses Y down. The world adapter changes axes
for gameplay/rendering, not physical state. Converting to seconds or metres is
an interface operation, not a second simulation clock.

| State | Meaning | Must not be confused with |
| --- | --- | --- |
| `scx/scy/scz` | Per-wheel velocity response channels, in centimetres per authored update. Zero is stationary. | A displacement, an acceleration, or a velocity with a gravity-dependent offset. |
| Mean wheel velocity | Passive translational motion of the wheel-anchor centroid before geometric corrections. | Total motion including commanded trick translation, or model-origin displacement while the car rotates or is projected out of overlap. |
| `speed` | Scalar drive demand used by the authored drivetrain and speed handoff. | Physical forward wheel speed. |
| `pxy/pzy`, `body.xz` | Physical roll, pitch and heading in degrees. | Smoothed visual roll/pitch. |
| Air-control components | Authored angular control rates, integrated over `h`. | Conserved rigid-body angular momentum. |
| `body.xy/body.zy` | Visual following/bank/rock state. | The physical chassis orientation. A remaining collision dependency is listed below. |
| `Integration` timers | Elapsed authored time or explicitly documented remaining controller capacity. | Render time, wall-clock deadlines, or unsaved transient prediction state. |

Wheel channels are the original arcade representation, not four independent
point masses or a conventional rigid body with an inertia tensor. Relative
vertical channels feed the authored angular law. Temporary rigid contact rates
are predictions derived from that state; they must not become new momentum
merely because geometry was reconstructed.

## Linear flight and contact

The experimental path uses instantaneous velocity throughout. Under gravity `g`:

```
v_end = v_start + g*h
y_end = y_start + v_start*h + g*h*h/2
```

The implementation retains the source-shaped gravity kick, then predicts travel
as `v_end*h - g*h*h/2`. When rigid fitting needs a velocity from travel, it recovers
the endpoint rate as `travel/h + g*h/2`, rather than treating average travel as
instantaneous velocity. Both operations are centralized in `MotionStep`.

There is no `g/2` velocity-frame offset. Spawns, rest targets, rough velocity
assignments, impulses, impact damage, AI observations and visual consumers all
use the same velocity units and zero. The preceding gravity-flow/frame helpers,
mode-dependent observation arguments and nonzero stationary initialization were
removed rather than retained as another compatibility option.

The ordinary comparison path keeps Java's kick-then-drift displacement and source
arithmetic. Experimental flight intentionally differs from that coarse
trajectory, including at one authored update. Preserving a coarse sample is not
worth giving the rest of the engine a second meaning for velocity.

## Ordered phases

1. Read agreed inputs; generate deterministic AI inputs from authoritative state.
2. Apply source car-to-car interactions in stable roster/pair order.
3. Update authored driving demand and air/steering controls.
4. Apply gravity and predict free probe motion and passive angular motion.
5. Apply supported grip/controller velocity corrections in the source wheel order;
   emit whole scheduled roughness groups when eligible.
6. Resolve source floor, raised surface, ramp and wall constraints; apply velocity
   response, alignment and reconstruction.
7. Apply repair, stunt/recovery, power and race bookkeeping; save the tick state.

This is an ordered arcade solver, not a simultaneous force/inertia solver. Grip
runs after free prediction as a bounded controller correction at the boundary.
Contact reads the resulting velocity. The source `n4/n5/n6` air-control terms
are kinematic translation commands applied once over `h`; they do not represent
accumulated wheel momentum. AI flight prediction composes these commands with
passive velocity. Combined control/contact qualification is still needed.
Keeping this ordering is a deliberate
source behavior, not a claim of exact continuous integration through every force.
Future phase changes need a complete interaction test, not just one endpoint.

## Operation inventory

| Operation | Classification and current handling | Qualification |
| --- | --- | --- |
| Acceleration, braking, gravity, grip | Velocity changes over elapsed time. | Units explicit; linear flight/contact properties covered below. |
| Flight translation | Constant-acceleration prediction in the experimental path. | Subdivision, derivative and endpoint reconstruction tests. |
| Steering and trick control | Bounded command rates/angle integration. Air translation is a separate commanded kinematic velocity, not stored acceleration. | Existing release/growth and replay tests; original hysteresis retained. |
| Power, destruction, skid, capsize/support clocks | Elapsed authored time; saved with rollback state. | Timer/recovery tests; rough contact interruptions remain relevant. |
| Rough wheel targets | Unscaled velocity assignment; complete ordered groups scheduled independently of physics frequency. | RNG/order/replay tests; strength/frequency alone do not qualify traction feel. |
| Car impulses and damage | Discrete source velocity/deformation changes, without a timestep multiplier. | Java reference checks; repeated-contact lifecycle remains unqualified. |
| Floor restitution | Source angle-dependent coefficient applied to the actual arriving velocity. | Level impacts/departure/whole drop cycles; arbitrary tilted contacts not fully qualified. |
| Contact reaches and envelopes | Geometric lengths and predicates, not rates. | Preserve source reach; moving-away and raised-plane checks exist; wall/edge failures remain. |
| Ramp penetration feedback | Source depth/divisor velocity correction, not an inferred incoming velocity. | Empirical contact law; its repeated application needs qualification, not a reflexive `1/h` or `h` multiplier. |
| Free passive rotation | Authored nonlinear rate law, integrated over elapsed time. | Dedicated rate tests; not a rigid-body momentum model. |
| Contact rotation | Geometric projection contribution with the existing experimental square-root clock correction. | Unqualified for existing overlap; do not call this a proven continuous angular law. |
| Body reconstruction | Coordinate inverse of rotated wheel anchors. | Coordinate checks exist; projection/clearance failures remain. |
| Visual bank, rocking and following | Presentation offsets/noise/easing. | Current storage/feedback boundaries are not completely separated. |

Source comparison arithmetic is explicit: baseline source-sized execution keeps
Java narrowing; the modern model stays fractional even when `h=1`. Stunt travel
receives the same `Step` policy. Ordinary target-rate changes must not silently
switch arithmetic conventions.

## Remaining architectural risks, in priority order

1. **Geometric correction versus dynamic rotation.** Contact projection changes
   angle, and shared-rebound closure divides that total angle change by elapsed
   time. Existing-overlap correction can therefore influence inferred angular
   motion and rebound. Identify which rotation is intended impact response and
   which is positional overlap repair before choosing another compression scaling.
   Java intentionally uses compression to generate rotation; do not simply discard
   all contact rotation as cosmetic. The existing overlap/side-contact failures
   must remain visible. The [contact-response boundary correction](contact-response-boundaries.md)
   now preserves authored velocity when a geometric contact applies no velocity
   response. Shared rebound remains unresolved: replacing its total-pose estimate
   with dynamic angular rate alone prevented supported settling in a traced trial.
2. **Physical versus visual pose in car collisions.** `collision::points` still
   reads smoothed `body.xy/body.zy`; bank also adjusts `body.y`. The reference path
   preserves Java, but modern collision geometry needs a clearly defined physical
   pose. A body-versus-wheel lag may be intentional, so blindly replacing these
   values with `pxy/pzy` is not a justified fix. Qualify the chosen body/wheel/visual
   relationship with multi-car impacts and replay, not just a rendering check.
3. **Contact lifecycle and scalar drive handoff.** Full support, partial support,
   genuine departure and resting overlap have different jobs. The current latches
   still participate in traction, controls and reconciliation. Per-wheel traction
   is not automatically a fix, and adding a new event counter alone adds no model.
4. **Repeated empirical responses.** Source ramp/wall/car responses and damage can
   run while overlap persists. Their dimensional type does not establish that the
   repeated-contact frequency is correct at arbitrary rates.

These are audit findings, not fixes hidden inside the linear integration change.
A complete rigid-body rewrite, new suspension model, new partial-wheel traction,
and collision-pose migration are not implemented in this revision.

## Qualification workflow

Keep three checks separate:

- **Source fidelity:** independent Java fixtures for the ordinary path.
- **Model correctness:** units, signs, force bounds and complete physical episodes
  at each rate. Exact cross-rate trajectories are not required.
- **Gameplay:** source-like handling, bounce style, recovery and responsiveness,
  evaluated through reproducible playtests and short traces.

The actual-simulation level-drop test covers flight, first impact, departure,
apex, recontact and settling at 20/21/59/120/240 Hz with three descent speeds.
It checks restitution, free-flight position/velocity consistency, absence of
extra airborne kicks, supported final rest, and exact replay from each phase.
Separate tests exercise two support heights, upward departure, the measured
velocity derivative, native-sized subdivision and stationary observations.
Tilted/rough/wall cases retain the broader motion alarms and outstanding tests.

Rough-road forward velocity is not required to increase monotonically: grip can
reduce its world-forward component while following a tilted car. The accounting
regression now checks signed transfer against the grip bound and verifies that
no other phase removes unexplained forward velocity. This replaces an accidental
property of a few earlier trajectories, without increasing an acceptance budget.

See [physics-testing.md](physics-testing.md) for commands. Matching clients and
servers are required: content fingerprint v55 / protocol 102.

### Verification snapshot

- New gravity/contact properties and all 15 level-drop episodes pass, including
  replay from each phase. The original side-rebound regression still passes.
- Independent Java regeneration verifies the checked-in fixtures. All four Rust
  Java-reference integration tests and seven replay/rollback tests pass.
- Manifest, protocol, rough-motion and five wheel-presentation tests pass; strict
  Clippy passes across the affected crates.
- Full simulation units: 226 pass, 14 pre-existing failures remain, 54 ignored.
  The landing sweep retains its six pre-existing failures. The seven active
  landing-matrix checks pass, including the earlier neutral-slanted classifier.
- The 20,208-row descriptive matrix has identical Java and ordinary-path rows
  before/after. Its 9,024 experimental cases have no motion alarms or nonfinite
  states; penetration counts remain a qualification issue (7,619 cases above
  0.1 cm, previously 7,617), not a reason to fit response strength.

The scheduled grade-3 five-second report still shows a large rough-road speed
gap: about 181 at 21 Hz, 149 at 120 Hz and 137 at 240 Hz. This change establishes
a simpler state contract, not improved racing speed or completed physics parity.
Keep these observations visible while qualifying the remaining contact model.
