# Coupled contact rotation: retained working experiment

Historical checkpoint: the [virtual-probe revision](virtual-probe-clock.md)
removes the rigid predictor, rate reconciliation and shared rebound closure
described here. The partial-contact square-root clock remains experimental.
The results below describe that earlier coupled model, not current qualification.

This is the current `[race] experimental_scaling = true` implementation, which
is enabled by default. It restores the coupled prototype explored after the
[early-turn reproduction](early-contact-turn.md). It is a working experimental
baseline, not a claim of complete physics qualification. The preceding runtime
is preserved at `e029e31`; `experimental_scaling = false` still runs the ordinary
source-derived path.

The [continuing-support investigation](continuing-contact-support.md) now limits
rigid-rate reconciliation and shared rebound to new impacts. This retains the
large-fall improvement while restoring supported settling and recovery. The
measurements below remain valid; the original failure inventory is historical.

## Changes kept together

1. Construct the predicted rigid contact patch for experimental free motion,
   including near-ground frames. Derive its vertical impact rates from the same
   start/end positions. A point can no longer cross downward while floor
   response uses its old upward rate.
2. Multiply the contact compression angle by `sqrt(h)`, while retaining the
   authored free angular-rate clock. For motion-generated shortening `s = O(h)`,
   `asin(sqrt(s)) = O(sqrt(h))`; the extra factor gives an `O(h)` turn near the
   rigid limit. This is an asymptotic clock adaptation, not a universally
   established contact law. Existing overlap and resting contacts need work.
3. Couple the contacted corners' requested rebound to shared translation. For
   each actual floor impact, subtract the chosen angular point motion from
   that corner's post-impact vertical rate. Average these requested shared
   rates, and apply a uniform upward correction if the body is still moving
   inward faster than that target. Keep relative corner rates intact at this
   stage. The floor does not acquire a downward adhesion force.

The rebound closure and angular clock live in `legacy_physics::chassis`;
`Mad.drive` retains the source wheel order, contact tests and restitution
formulas. The ordinary path is unchanged. No extra setting, rollback state,
car/track exception, restitution multiplier or launch cap is introduced.

The incoming-rate reconciliation does replace differences between virtual
wheel rates during prediction. It therefore changes the state supplied to later
angular responses. Its interaction with free rotation and supported motion is
part of the remaining investigation, not assumed harmless.

## Saved examples

Tornado, roll 40°, pitch 25°, initial normal gap 75 cm, forward velocity 282,
neutral input, power held at 98 in the diagnostic. Heights are clearance under
the lowest support point; angular travel covers the first rebound through
returning contact.

| Case | Preceding experiment, 120 Hz | Retained experiment, 120 Hz | Java source |
|---|---:|---:|---:|
| Large fall, downward rate 220: clearance | 489.4 cm | 736.5 cm | 846.5 cm |
| Large fall: initial upward rate | 84.0 | 98.4 | 103.0 |
| Large fall: roll / pitch travel | 59.7° / 45.3° | 68.0° / 53.0° | 68° / 57° |
| Smaller fall, downward rate 80: clearance | 33.9 cm | 222.2 cm | 82.9 cm |

The smaller fall now bounces too high relative to source. This is not concealed
by lowering restitution to recover one endpoint. At 240 Hz the corresponding
retained clearances are about 628 cm and 225 cm. The nearly 10 m small-fall
launch reported for a different trial is **not** this retained implementation.

The fresh downward-crossing regression and the saved unreachable-floor-kick
regression pass. The broader reachability/rebound test still fails because
one 60 Hz smaller fall loses its initial rebound. This is an active failure,
not a reason to weaken that assertion.

## Remaining work at the retained checkpoint

The test suite retains all assertions and currently reports 188 passed,
25 failed and 44 ignored. Some checks assert the previous angular/contact law;
others reproduce meaningful behavior failures. They must be assessed separately.
Changing an intended law may require revisiting an old expectation, but that is
not evidence that a real motion failure should be ignored.

Prioritized behavior work:

- Resolve low-rate slope snaps without undoing the airborne improvement. The
  20,208-row report finds 28 new motion alarms, all controlled 15°-slope cases
  at 21 Hz, and no nonfinite states. A new focused actual-simulation regression
  retains the Tornado bank15/80/75 cm/forward120 case, which turns 90.8° in one
  update. Its alarm threshold is the existing motion observer, unchanged.
- Restore reliable overturned recovery and supported settling without undoing
  the improvement to airborne contact response. Current failures include rough
  ground recovery and an axle hovering after a neutral landing.
- Trace the smaller fall at 60/120/240 Hz. Keep contact phase, actual incoming
  rates, angular response and whole-rebound height visible together. Explain
  both excess bounce and the 60 Hz loss rather than fitting a single height.
- Check the free-motion clock after velocity reconciliation. Existing
  subdivision tests expose changes in the angular inputs; determine which are
  intended consequences and which reflect another per-tick state change.
- Continue separating new defects from the preceding wall, AI and source-port
  failures. Keep the Java reference path and deterministic replay checks intact.

## Reproduction

```sh
cargo test -p nfm-sim --lib a_fresh_floor_crossing
cargo test -p nfm-sim --lib a_high_fall_cannot_rebound
cargo test -p nfm-sim --lib report_high_fall_rebound -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib
```

The report writes `nfm-high-fall-{summary,phases,impacts,budget}.csv` under the
system temporary directory. Source fixtures and the prior experiment remain
comparison points; broader observations are used to identify the next issues,
not silently converted into endpoint-matching requirements.

Java fixtures, seeded GGRS replay, protocol checks and strict Clippy pass.
The new slope regression fails intentionally while that issue remains open;
the existing tests have not been weakened to accommodate this experiment.

The retained checkpoint used content fingerprint v45 and protocol 92. The
continuing-support update uses v46 / 93 to prevent mixing this experiment with
older simulations. All multiplayer peers must use the same build.
