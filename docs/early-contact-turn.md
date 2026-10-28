# Early landing turn: contradictory point motion and impact velocity

This follows the [contact-phase investigation](contact-phase-and-support.md).
The production solver is unchanged by this investigation. No trial below is
qualified as a replacement or enabled in the game.

## Narrow reproduction

Tornado, neutral input, roll 40°, pitch 25°, 75 cm initial gap, downward wheel
rates 220 and forward velocity 282, experimental physics at 120 Hz. This is the
same large-fall case as the high-fall ghost-contact regression.

On update 3, only wheel 3 is projected onto the flat floor:

| Observation | Value |
|---|---:|
| Floor Y | 250 cm |
| Rigid point Y at entry | 240.214 cm |
| Predicted free point Y | 263.536 cm |
| Stored vertical rate used by collision response | −122.263 source units (upward) |
| Mean vertical impulse from this contact | 0 |
| Physical roll before / after alignment | 33.906° / 16.231° |
| Physical pitch before / after alignment | 20.838° / 9.361° |

The point starts above the floor and crosses downward through it. Nevertheless,
collision response treats it as already moving upward and applies no new
rebound impulse. Projection repairs the overlap, and the compression map
turns the car about 17.7° in 8.33 ms. Subsequent contacts see a flatter car.

## The mismatch was introduced by the adaptation

The ordinary source advances each point by its stored vertical velocity. Its
free trajectory and impact velocity therefore agree in direction. Experimental
movement can replace those independently integrated points with a rigid shape
predicted from the slower angular clock and the patch centroid. It retains the
old independent vertical rates for floor response. The replacement can reverse
the direction of a point's free motion without changing the velocity used to
classify its contact.

This is a concrete inconsistency in our port adaptations, not evidence that
Java has the same bug. It also explains why merely scaling the resulting
angle is insufficient: the next update still receives the incompatible
per-point rates.

## Regression

`a_fresh_floor_crossing_cannot_be_resolved_as_a_separating_repair` drives the
actual simulation and identifies isolated fresh downward floor crossings. A
crossing must receive a floor reaction; a corrected predictor may instead
remove the false crossing entirely. The test prescribes neither a bounce
height nor a fitted rotation ceiling. It also restores/replays the snapshot
before checking the reaction. The current production solver fails at update 3
with the values above.

This newly exposed failing test does not represent a new runtime regression.
It is intentionally active so the inconsistency remains visible alongside the
existing tests for unreachable contacts and complete-rebound motion.

## Attempts and why none was retained

Removing the extra contact turn from repairs of already-reflected points
improves the next pair's impact angle, but leaves another corner with its old
falling rate until a delayed impact. Projecting the four stored rates into an
affine field preserves their average but does not make the authored angular
response consistent with that field; bounce and recovery deteriorate.

A direct fit of orientation to the point patch avoids the square-root
compression map, but produces too much total rotation and a much weaker large
rebound. Evaluating a contact response over an authored interval and scaling
it as a rate also failed: smaller-fall cases developed repeated rotations.
Those alternatives do not justify changing the default solver.

A more coupled trial used actual predicted point motion for impact speed,
reduced the nonlinear contact turn, and propagated the requested rebound into
the shared vertical translation. With consistent rigid prediction it moved
the 120 Hz large-fall clearance from roughly 489 to 736 cm and roll/pitch
travel to roughly 68°/53° (source 68°/57°). However, the smaller fall rose to
222 cm instead of source 83 cm, and recovery/support cases regressed. A variant
retaining compliant support behavior also produced a nearly 10 m small-fall
launch at 240 Hz. The improved large example is therefore insufficient.

No bounce multiplier, launch cap, car/stage exception, new setting or persistent
state is added. The remaining task is a coherent update of predicted contact
motion **and the state changed by its reaction**, preserving free-flight
response and supported recovery together. Merely substituting a different
incoming velocity while continuing to update the incompatible old state can
amplify repeated responses or erase rebound.

## Reproduce

```sh
cargo test -p nfm-sim --lib a_fresh_floor_crossing -- --nocapture
cargo test -p nfm-sim --lib report_high_fall_rebound -- --ignored --nocapture
```

The first command currently fails intentionally. The second measures the
existing runtime solver; it does not select any of the discarded prototypes.

Validation after restoring the production solver: strict Clippy and formatting
pass. The simulation library reports 201 passed, 12 failed and 44 ignored.
Eleven failures are unchanged; the twelfth is this newly added reproduction of
an existing defect. There is no physics fingerprint or protocol change.

## Retained continuation

The [coupled contact experiment](coupled-contact-rotation.md) is now retained
under experimental physics. The observations above describe the preceding
runtime and why the prototype was originally set aside. The new implementation
passes the fresh-crossing reproduction; its recovery and smaller-fall failures
remain explicit work items rather than being discarded with the improvement.
