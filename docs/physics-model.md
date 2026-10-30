# Current physics model and qualification boundaries

This is the current contract. The [earlier scaling audit](physics-audit.md),
[authored-gravity interpolation](authored-gravity-flow.md) and
[velocity-frame correction](gravity-contact-velocity.md) record historical
experiments. Endpoint agreement from those experiments does not qualify the
current engine.

The [isolated compression analysis](compression-operator.md) established why
Java's deforming virtual probes matter. The
[current experimental handoff](experimental-landing-handoff.md) now combines
peak/reference-rate rotation with saved, centroid-free probe displacement during
a staggered initial contact wave. This goes beyond dimensional time conversion.
Its event-based release, coarse response and rigid reach remain unqualified.
The ordinary comparison path retains the source algorithm. Earlier v64/v66
reports linked from the current investigation are historical checkpoints.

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
| Saved probe travel | Centroid-free body-local collision deformation and a pending-contact mask, experimental only. | Extra wheel velocity, independent body translation or qualified suspension. |
| `Integration` timers | Elapsed authored time or explicitly documented remaining controller capacity. | Render time, wall-clock deadlines, or unsaved transient prediction state. |

Wheel channels are the original arcade representation, not four independent
point masses or a conventional rigid body with an inertia tensor. Relative
vertical channels feed the authored angular law. Virtual probes can deform; the experimental path retains their unresolved
travel through the initial contact wave. Their travel follows these channels,
rather than a predicted rigid orientation.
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
4. Transport any saved experimental probe deformation; apply gravity and predict
   free virtual-probe motion.
5. Apply supported grip/controller velocity corrections in the source wheel order;
   emit whole scheduled roughness groups when eligible.
6. Resolve source floor, raised surface, ramp and wall constraints; apply velocity
   response, alignment and reconstruction.
7. Save experimental unresolved probe travel; apply repair, stunt/recovery, power
   and race bookkeeping; save the tick state.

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
| Contact rotation | A continuing full projected patch fits its plane normal; partial/impact contacts use the peak reference-chord response as an authored angular rate. | Changes native endpoint behavior. High-rate combined landings improve; coarse and separating-contact failures remain. |
| Probe/body handoff | Retain centroid-free virtual displacement until pending arrivals rebound or settle. | Saved, hashed and replayed; release discontinuity and rigid reach remain unresolved. |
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
   on the experimental peak/rate model. This does not qualify partial-contact reconstruction.
   The [takeoff trace](ramp-takeoff-trace.md) isolates a stretched-pair angular
   blind spot and a contact-feedback velocity gap; speed resets do not explain
   the main vertical difference in the equal-time climbing window.
   This is not yet a general rigid contact model. See the
   [contact-response investigation](contact-response-boundaries.md).
   The shared post-impact trace now isolates a specific partial-contact conflict:
   virtual upward travel can become rigid overlap, then another repair changes
   orientation before the remaining corners arrive. Scaling the whole repair
   turn alone instead delays those remaining contacts. That motion transfer is
   now addressed by retained probe travel. Its release still discards geometry;
   coarse rotation and rigid reach remain the next boundaries to resolve.
   Restitution strength is not the missing factor.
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
servers are required: content fingerprint v67 / protocol 114.

### Verification snapshot

See the [current report](experimental-landing-handoff.md#reproduction-and-verification)
for the complete evidence and limitations. Simulation units: **274 pass, 12 fail,
60 ignored**. The previous 11 failures remain, with the separating-corner
penetration failure added; no assertion was relaxed to hide it. A new content
regression reproduces the coarse slope flip. Four Java-reference integration
checks and seven rollback/replay checks pass. Ordinary matrix rows are unchanged;
all 9,024 experimental cases remain finite, with one motion alarm. Strict Clippy
passes. The experimental combined-angle bounce improves substantially, while
pure banked bounces, coarse rotation, probe release and rigid reach need work.
