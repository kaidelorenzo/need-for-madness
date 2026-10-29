# Contact geometry and persistent velocity

This extends the [current physics model](physics-model.md). It fixes a feedback
bug introduced by the experimental rigid contact predictor, not a Java source
discrepancy. The ordinary comparison path is unchanged.

## A geometric contact was enough to overwrite motion

The experimental predictor derives temporary rigid-point velocities from the
authored wheel channels. Those velocities let the collision pass evaluate the
same trajectory it tests geometrically. They are not an interchangeable state
representation: the authored angular response is nonlinear.

Previously, restoring the integrated channels required finding no geometric
contact at all. A departing corner still inside the ground could therefore
commit the predictor's rates even though the constraint only repaired position
and applied no velocity response. The next airborne update interpreted that
conversion as fresh angular motion.

The actual-simulation reproduction starts Tornado Shark at 120 Hz, roll 40°,
with a 10 cm departing overlap and upward channels `[-40, -45, -40, -45]`.
After resolving the overlap, run both the actual state and a control with the
same repaired pose but gravity-only velocities through six contact-free ticks.
Previously their rolls reached 14.88° and 24.24° respectively: about 9.36° of
extra rotation in 50 ms, without another force or contact.

The commit boundary now checks whether the response pass actually changed its
incoming vertical rates. If not, retain the integrated authored channels,
regardless of whether geometry was touched. Otherwise retain the existing
source-shaped velocity response. Exact equality here identifies an untouched
value; there is no impulse suppression threshold.

Adding `outgoing - incoming` to each original channel is not a valid inverse of
this nonlinear conversion. A trial using that assumption broke supported
settling. This revision does not introduce that mapping, alter restitution or
compression, lift the whole chassis, or change the support bands.

## Rebound uses dynamic angular motion

The previous shared-floor calculation subtracted point motion derived from the
whole tick's pose change, including geometric correction. It now uses the
current pose and the authored **dynamic angular rate**. The helper accepts no
old pose or timestep, so overlap repair cannot become an inferred rate through
an angle divided by `h`. It runs after the final contact pose is selected.

For a rotated anchor relative to the anchor centroid, its vertical angular
motion is the derivative of `R_pitch * R_roll * anchor`. The required centroid
velocity is the mean reflected point velocity minus the mean angular point
velocity over the impacted points. A uniform velocity shift supplies any upward
shortfall, preserving the relative channels used by the authored angular law.
The existing no-downward-adhesion policy and continuing-support gate remain.
This is an arcade response closure, not a general momentum/inertia solver.

A 59 Hz two-wheel side-impact reproduction uses roll -30°, downward rate 100
and 20 cm initial clearance. After impact, lift the saved state clear of further
contact and observe the next free step. Previously the contacted points moved
upward only 1.56 cm, versus 12.78 cm implied by their reflected rate. That check
now passes and is active. No restitution gain or fitted rotation limit changed.

### Why retaining this change is justified despite settling failures

The first investigation set the candidate aside after three additional settling
and recovery failures. That was insufficient grounds to decide the calculation
was wrong. A local model can be sound while exposing another model's assumptions.

Two independent checks now establish the narrower claims:

- Point velocities agree with a central derivative of full-precision rotated
  anchors, independently calculated using asymmetric geometry and source inversion
  signs, including the exact 90°/270° boundaries. The small numeric tolerance
  accounts for the engine's interpolated trigonometric table.
- An active upward correction satisfies mean reflected contact-point motion
  without changing relative wheel channels. If it is already satisfied, no
  downward force is added. These are local kinematic properties, not Java endpoint
  targets or a claim that the complete contact episode is correct.

### The next integration issue: weak rotation and support transitions

The front-first 120 Hz settling trace alternates tiny floor impacts and
unsupported motion. At ticks 396–398, the contacted axle starts only
0.17–0.54 cm above the floor, inside the source's 5 cm contact band. Each tick
chooses rigid prediction, including the intervening tick whose previous contact
latch is set. The non-separating support predicate rejects that upward motion;
the following tick has no contact latch and receives a fresh impact response.
Upward centroid corrections of about 1.21 cm per authored update recur on the
impact ticks. The car does not settle correctly.

The authored weak angular branch has a relevant discontinuity. For pitch -25°,
front/rear anchors ±150 cm and channels `[-e, -e, -2e, -2e]`:

| `e` | Pitch rate, degrees/authored update | Front angular vertical rate, cm/authored update |
| ---: | ---: | ---: |
| 0 | 0 | 0 |
| 0.1 | -1 | 2.37271 |
| 0.001 | -1 | 2.37271 |
| 0.00001 | -1 | 2.37271 |

Reducing residual wheel motion does not reduce that minimum angular rate.
The dynamic rebound closure sees this motion; the previous pose-derived estimate
mixed it with a different geometric correction instead. The rate discontinuity
and impact/support transition are specific follow-up boundaries to investigate.
The trace does not yet prove which combination should change, or qualify an
arbitrary replacement for Java's weak recovery turn.

The dynamic calculation is retained under `experimental_scaling`, with the
failing settling/recovery checks still enabled. No support grace clock, velocity
cutoff or fitted damping was added to make those failures disappear. Confidence
in the local kinematics is stronger; confidence in complete settling remains
limited until those interactions are resolved.

## Verification

- Four actual-simulation contact-response checks pass, including GGRS replay and
  the previously ignored side-impact check. Two new kinematic properties pass.
- Full simulation units: 226 passed, 17 failed, 54 ignored. The three additional
  failures are front-first settling, nearby-angle side recovery, and inverted
  rough recovery. Existing assertions remain unchanged and enabled.
- Four Java-reference integration checks, seven replay/rollback checks, nine
  multiplayer manifest checks and four protocol checks pass; strict Clippy passes for simulation, networking and
  content, including their tests.
- Landing matrix: six active checks pass; the neutral slanted first-rebound
  completion check additionally fails at 120 Hz. The landing sweep retains its
  six existing failures. These are unresolved interaction results, not silently
  relaxed acceptance criteria.
- The 20,208-row landing/ramp matrix retains identical Java and ordinary rows.
  Its 9,024 experimental rows contain no motion alarms or nonfinite states.
  Cases with penetration above 0.1 cm change from 7,619 to 7,589. This does not
  establish that every contact is correct or that the changes feel right.

Reproduce with:

```sh
cargo test -p nfm-sim --lib contact_response_tests
cargo test -p nfm-sim --lib dynamic_point_rates
cargo test -p nfm-sim --lib rebound_satisfies
cargo test -p nfm-sim --lib report_weak_rotation_limit -- --ignored --nocapture
cargo test -p nfm-sim --lib report_front_landing_response -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib
```

The CSV diagnostic writes `nfm-front-landing-response.csv` under the system
temporary directory. Phase samples expose supported-versus-rigid prediction,
constraint response, retained response state, final pose before rebound,
rebound velocity and reconstructed motion.
Content fingerprint v56 / protocol 103 require matching multiplayer builds.
