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

## Shared rebound is still unresolved

The shared-floor rebound calculation currently subtracts contact-point motion
derived from the tick's total pose change. That includes geometric correction,
so it is not a clean estimate of dynamic angular velocity.

A second reproduction uses a 59 Hz two-wheel side impact, roll -30°, downward
rate 100 and 20 cm initial clearance. After impact, lift the saved state clear
of further contact and observe the next free step. The contacted points move
upward only 1.56 cm, versus 12.78 cm implied by their reflected rate. This is a
local response/trajectory inconsistency, not an endpoint comparison with Java.
The reproducer remains explicitly ignored as a known failing check.

An investigated replacement used the authored dynamic angular rate and the
standard contact-point velocity derivative instead of pose change divided by
time. It passed that local reproduction, but tracing the existing front-first
settling case showed upward corrections every other tick, keeping one axle
airborne. Nearby-side and inverted rough-recovery cases also failed. This is
observable unwanted motion, not merely worse agreement with a reference metric.

That candidate is not included. Its failure shows that replacing one angular
estimate does not resolve the boundary between compliant support, actual new
impacts and the nonlinear authored wheel channels. A subsequent change needs
one consistent response model for those states. It must satisfy both the free
rebound reproduction and supported settling, rather than adding a fitted
velocity cutoff or restoring total-pose feedback under another name.

## Verification

- Three new active tests cover the extra free rotation, no-impulse identity at
  20/21/59/120/240 Hz and both bank directions, and GGRS replay of actual overlap
  episodes at 21/120/240 Hz.
- Full simulation units: 226 passed, the same 14 existing failures, 54 ignored.
  The two additional ignored tests are the known rebound inconsistency and a
  CSV diagnostic for front-first settling. No existing assertion was relaxed.
- Four Java-reference integration checks, seven replay/rollback checks, nine
  multiplayer manifest tests and four protocol tests pass. Strict Clippy passes
  for simulation, networking and content, including their tests. The seven active
  landing-matrix checks pass; the landing sweep retains its six existing failures.
- The 20,208-row landing/ramp matrix retains identical Java and ordinary rows.
  Its 9,024 experimental rows contain no motion alarms or nonfinite states.
  Cases with penetration above 0.1 cm change from 7,617 to 7,619; final up-vector
  Y above 0.9 changes from 7,810 to 7,813. These are observations, not new budgets.

Reproduce with:

```sh
cargo test -p nfm-sim --lib contact_response_tests
cargo test -p nfm-sim --lib side_impact_rebound_matches -- --ignored --nocapture
cargo test -p nfm-sim --lib report_front_landing_response -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib
```

The CSV diagnostic writes `nfm-front-landing-response.csv` under the system
temporary directory. Its phase samples distinguish predicted rates, constraint
response, retained response state, alignment and reconstructed motion.
Content fingerprint v55 / protocol 102 require matching multiplayer builds.
