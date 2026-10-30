# Current physics model and qualification boundaries

This is the current contract. The [earlier scaling audit](physics-audit.md),
[authored-gravity interpolation](authored-gravity-flow.md) and
[velocity-frame correction](gravity-contact-velocity.md) record historical
experiments. Endpoint agreement from those experiments does not qualify the
current engine.

The [isolated compression analysis](compression-operator.md) is the starting
point for the contact-rotation revision. Java's virtual deformation encodes its
angular response. The [virtual probe clock](virtual-probe-clock.md) restores that
prediction and removes rigid rate/rebound conversion. Full-patch fitting remains
an experimental choice, not a requirement derived from increasing tick frequency.
The [contact-rate extension](contact-response-rate.md) now separates geometric
repair from movement-generated contact correction before evaluating compression.
The [shared post-impact study](post-impact-reconstruction.md) identifies the
remaining reconstruction/repair feedback. Its alternative overlap-rate clock
is preserved on a separate experimental branch; this branch retains v64 handling.
The [motion-transfer decomposition](corner-motion-transfer.md) now distinguishes
incompatible twist from rigidly representable motion discarded by the nonlinear
angular law. The preserved experiment tests within-interval compression rather
than the source's endpoint-only sample. A subsequent
[test-only probe-memory intervention](probe-displacement-investigation.md)
improves that experiment's initial contact sequence, but leaves its return to
rigid geometry unresolved; no persistent probe state is added to the runtime.

## State and units

The deterministic world advances only through configured ticks. Let
`h = (1100 / 53) / tick_hz`: time is measured in authored updates. Spatial units
are authored centimetres; the solver uses Y down. The world adapter changes axes
for gameplay/rendering, not physical state. Converting to seconds or metres is
an interface operation, not a second simulation clock.

| State | Meaning | Must not be confused with |
| --- | --- | --- |
| `scx/scy/scz` | Per-wheel velocity response channels, in centimetres per authored update. Zero is stationary. | A displacement, an acceleration, or a velocity with a gravity-dependent offset. |
| Mean wheel velocity | Passive translational motion of the virtual-probe centroid before geometric corrections. | Total motion including commanded trick translation, or model-origin displacement while the car rotates or is projected out of overlap. |
| `speed` | Scalar drive demand used by the authored drivetrain and speed handoff. | Physical forward wheel speed. |
| `pxy/pzy`, `body.xz` | Physical roll, pitch and heading in degrees. | Smoothed visual roll/pitch. |
| Air-control components | Authored angular control rates, integrated over `h`. | Conserved rigid-body angular momentum. |
| `body.xy/body.zy` | Visual following/bank/rock state. | The physical chassis orientation. A remaining collision dependency is listed below. |
| `Integration` timers | Elapsed authored time or explicitly documented remaining controller capacity. | Render time, wall-clock deadlines, or unsaved transient prediction state. |

Wheel channels are the original arcade representation, not four independent
point masses or a conventional rigid body with an inertia tensor. Relative
vertical channels feed the authored angular law. Temporary probes can deform;
their travel follows these channels, rather than a predicted rigid orientation.
Reconstruction does not replace the channels with rigid point rates.

## Linear flight and contact

The experimental path uses instantaneous velocity throughout. Under gravity `g`:

```
v_end = v_start + g*h
y_end = y_start + v_start*h + g*h*h/2
```

The implementation retains the source-shaped gravity kick, then predicts travel
as `v_end*h - g*h*h/2`. This displacement conversion is centralized in
`MotionStep`. The former geometry-to-rate conversion is removed: fitting
geometry does not create another velocity state.

There is no `g/2` velocity-frame offset. Spawns, rest targets, rough velocity
assignments, impulses, impact damage, AI observations and visual consumers all
use the same velocity units and zero. The preceding gravity-flow/frame helpers,
mode-dependent observation arguments and nonzero stationary initialization were
removed rather than retained as another compatibility option.

The ordinary comparison path keeps Java's kick-then-drift displacement and source
arithmetic. Experimental flight intentionally differs from that coarse
trajectory, including at one authored update. Preserving a coarse sample is not
worth giving the rest of the engine a second meaning for velocity.

The experimental slope feedback now extends the authored normal-velocity
retention as `r^h`, with gravity integrated over contacting time. Existing overlap
keeps its single source geometric correction; plane projection and support order
are unchanged. See [ramp damping](ramp-damping-candidate.md) for the derivation,
component qualification and the still-unresolved full-ramp differences.

The [virtual probe clock](virtual-probe-clock.md) preserves source-shaped probe
movement in support and in flight. Support classification observes that same
virtual trajectory. Contact/grip operate on the authored channels directly;
there is no rigid prediction, point-rate remapping or shared rebound closure.

## Ordered phases

1. Read agreed inputs; generate deterministic AI inputs from authoritative state.
2. Apply source car-to-car interactions in stable roster/pair order.
3. Update authored driving demand and air/steering controls.
4. Apply gravity and predict free virtual-probe motion.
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
| Ramp penetration feedback | Source `depth/divisor` ordinarily; experimental `r^h` motion damping with contacting-time gravity and the source geometric overlap correction. | Fixed-pose retention, entry, both axes, source controls and full-ramp traces pass; contact direction/reconstruction remain unqualified. |
| Free passive rotation | Authored nonlinear rate law, integrated over elapsed time. | Dedicated rate tests; not a rigid-body momentum model. |
| Contact rotation | A continuing full projected patch fits its plane normal; partial/impact contacts separate geometric repair from movement-generated displacement and evaluate the authored contact rate before time integration. | Authored-unit, affine-motion and geometric-response properties pass; complete contact episodes remain unqualified. |
| Body reconstruction | Coordinate inverse of rotated wheel anchors. | Coordinate checks exist; projection/clearance failures remain. |
| Flat-ground angle snap | Original thresholds, with final shared horizontal-plane provenance required in the experimental path. | Authored ramp entry and rotated entry/replay checks; ordinary source fixture unchanged. |
| Visual bank, rocking and following | Presentation offsets/noise/easing. | Current storage/feedback boundaries are not completely separated. |

Source comparison arithmetic is explicit: baseline source-sized execution keeps
Java narrowing; the modern model stays fractional even when `h=1`. Stunt travel
receives the same `Step` policy. Ordinary target-rate changes must not silently
switch arithmetic conventions.

## Remaining architectural risks, in priority order

1. **Contact rotation and supported motion.** Geometric-only contacts preserve
   integrated authored velocity. Contact reflection no longer adds a shared
   rebound correction derived from a separate rigid predictor.
   A size-relative weak fallback now tends to zero at rest, removing the passive
   one-degree discontinuity and restoring settling and rough recovery. The
   reference-displacement contact law and equal-velocity guard still need
   qualification through complete episodes, particularly existing overlap and
   partial ramp contact. The former square-root angle multiplier is removed.
   [Mixed ramp/floor snapping](ramp-contact-ownership.md) now rejects a stale
   floor count after a ramp projection, preserving the generated entry turn.
   [Full-patch support fitting](support-plane-fit.md) now aligns the rigid anchor
   plane with its fully projected support patch; partial/impact rotation stays
   on the existing model. This avoids recreating overlap during reconstruction.
   The [takeoff trace](ramp-takeoff-trace.md) isolates a stretched-pair angular
   blind spot and a contact-feedback velocity gap; speed resets do not explain
   the main vertical difference in the equal-time climbing window.
   This is not yet a general rigid contact model. See the
   [contact-response investigation](contact-response-boundaries.md).
   The shared post-impact trace now isolates a specific partial-contact conflict:
   virtual upward travel can become rigid overlap, then another repair changes
   orientation before the remaining corners arrive. Scaling the whole repair
   turn alone instead delays those remaining contacts. That motion transfer is
   the next boundary to resolve; restitution strength is not the missing factor.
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
servers are required: content fingerprint v64 / protocol 111.

### Verification snapshot

- New gravity/contact properties and all 15 level-drop episodes pass, including
  replay from each phase. The original side-rebound regression and the newly
  active point-motion check pass.
- All four Rust Java-reference integration tests and seven replay/rollback
  tests pass. The ordinary phase fixtures are unchanged.
- Protocol and multiplayer manifest checks pass, as does strict Clippy across
  simulation, content and networking. All seven active landing-matrix checks and
  five scheduled-roughness checks pass. Landing-sweep failures remain at six;
  authored-track continuity fails only on unchanged ordinary-path scenarios.
- Full simulation units: 269 pass, 11 existing failures, 60 ignored. Near-rest drift,
  front-first settling, nearby-side recovery and inverted rough-recovery checks
  still pass. The Masheen/edge alarm and approaching/side-impact restitution
  checks still pass. The fixed-geometric contact response now passes too. No
  new failing names are introduced. The active rigid-reach floor-impulse failure
  remains discussed in the virtual-probe investigation.
  The added shared-state 50 ms continuation replays exactly at both rates;
  its bounded phase/angle report is ignored during the normal suite.
- The 20,208-row descriptive matrix has identical Java and ordinary-path rows
  before/after. All 9,024 experimental cases remain finite with zero motion
  alarms. Endpoint differences remain observations, not a reason to fit response
  strength. The contact-rate extension improves the saved 120 Hz small/large
  rebound clearances to 66/830 cm, versus Java's 83/846 cm. A substantial 240 Hz
  large-fall deficit remains; complete high-rate landing behavior is unqualified.

Earlier rough-road reports still identify substantial rate-dependent speed
variation. The near-rest change does not qualify traction, ramp response or
complete Java-like bounce trajectories; those remain separate investigations.
