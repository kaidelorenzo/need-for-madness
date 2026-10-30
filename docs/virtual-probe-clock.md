# Source-shaped virtual motion (model v63, protocol 110)

The [v64 contact-rate extension](contact-response-rate.md) retains this predictor
and replaces the remaining partial-contact square-root multiplier. Measurements
and counts below describe the v63 checkpoint.

The [compression-operator analysis](compression-operator.md) established that
Java's temporary probe deformation encodes an angular response. A rigid contact
predictor was a different model, not a consequence of integrating that response
at a higher tick rate. This change removes that predictor and its compensating
rate/rebound conversions. No contact coefficient, angle ceiling or fitted gain
is introduced. The ordinary/source path is unchanged.

## Units and purpose at the rotation boundary

Let `h` be elapsed authored updates. Each update starts with probes constructed
from the current car pose, as in Java. Their temporary positions are not another
persistent soft-body state.

| Quantity or operation | Meaning and extension |
| --- | --- |
| Per-probe vertical channel | Velocity in cm/authored update; contact and grip modify the same channel. |
| Gravity kick | Velocity change `7*h`. |
| Vertical probe travel | `v_end*h - 7*h*h/2`; constant-acceleration displacement. |
| Horizontal probe travel | Source mean horizontal channels multiplied by `h`. |
| Free compression response | Evaluate the source virtual-motion response over an authored unit, then integrate its angular rate with `h`. |
| Contact projection | Geometric correction of temporary points; neither a new velocity nor automatically a per-time force. |
| Floor reflection | Original source restitution applied once to a positive arriving channel, with no timestep multiplier. |
| Weak unequal-rate response | Existing continuous size-relative fallback, bounded by the source one-degree/authored-update rate. |
| Body reconstruction | Build the next car pose from the corrected virtual points; do not write its geometric displacement back into wheel channels. |

Free angular response was already extended as a rate. For pair rest span `L`,
initial vertical separation `dy` and relative vertical channel `u`, its source
virtual chord after one authored unit has squared ratio
`1 + (2*dy*u + u*u)/L²`. The reference response is evaluated from this curve,
independently of the actual tick duration, and integrated with `h`. It is not
recomputed from a substep-sized chord and then mistaken for a rate. Existing
fractional arithmetic and continuous weak fallback remain explicit differences
from Java's integer narrowing and discontinuous minimum.

This reference-unit rate is an interpretation of the source update rule; it is
not a hidden low-frequency simulation. Gravity, collision detection and contact
response still execute at the configured tick rate.

## Removed model substitutions

The previous experiment predicted an angular pose, made the probe patch rigid,
and replaced free-flight wheel channels with rates inferred from that fitted
patch. The new actual-simulation regression fails with that predictor: its
pre-contact rates no longer equal the input channels plus gravity. Now the
temporary points retain their independently integrated travel, and support
classification observes that same trajectory.

The former shared rebound closure was coupled to the rigid predictor. Leaving
it in place while restoring virtual travel made a real two-wheel rebound move
its contacted probes about **37.03 cm**, versus **12.78 cm** requested by their
reflected velocities over the observation interval. It was adding an extra
upward correction. Removing the closure restores the original reflected-channel
travel and passes the existing actual-simulation point-motion check. Its rigid
derivative and closure unit tests were removed with that implementation; real
motion, restitution, replay and settling checks remain.

The visible car is still reconstructed as rigid geometry. We have not introduced
four independent physical wheel masses, springs or an inertia solver.

## Verification and limits

- The free-probe regression reproduces the old rate replacement and checks both
  rates and actual point travel at 20/21/60/120/240 Hz.
- Real ramps and two-wheel landings exercise supported virtual travel and
  preservation of nonuniform channels at the same rates. The previous rigid-span
  assertions were specific to the discarded predictor and are replaced with this
  source-shaped motion contract.
- Isolated checks cover three pair sizes, five tilts and five relative rates,
  comparing the authored free response with source virtual movement before
  narrowing. Partial-floor cases check authored-unit contact composition.
- The banked-rebound check retains an explicit frozen weak-state control and
  verifies the independently calculated source rate during evolving flight.
  Its old blanket one-degree bound assumed every later chord was expanding;
  one new state genuinely compresses and has a 1.45-degree/authored-update rate.
  We changed the expected law, not a tolerance to conceal excess rotation.
- The full simulation unit suite reports **259 passing, 12 failing, 57 ignored**,
  versus 256/14/58 before this change. The Masheen coarse edge snap, approaching
  floor restitution and side-impact restitution/replay checks now pass. One new
  failure remains: the rigid-reach floor-impulse check described below. The
  other eleven failures predate this change. No motion alarm threshold changed.
- All **9,024 experimental cases** in the 20,208-row descriptive matrix remain
  finite with **zero motion alarms**, versus one before. Java and ordinary rows
  are identical before/after.
- Four Java-reference integration checks, seven rollback checks, four protocol
  checks, nine multiplayer manifest checks and strict Clippy pass. All seven
  active landing-matrix checks and five scheduled-roughness checks pass. The
  landing sweep retains six failing checks; the authored-track continuity
  check fails only for unchanged ordinary-path cases.

These results do not qualify bounce height. The combined-angle large fall
(descent 220, forward 282) produces 818 cm clearance at experimental 21 Hz and
256 cm at 120 Hz, versus Java's 846 cm. The corresponding smaller fall produces
112/25 cm, versus Java's 83 cm. Those are observations, not targets to repair
with a restitution multiplier. Restoring the source mechanism leaves substantial
contact-grouping and angular-response differences visible.

The new rigid-reach failure observes a virtual probe hitting the floor while the
reconstructed rigid body remains farther away than its rigid-motion envelope.
That envelope does not account for intentional virtual deformation, but the
visible-body/contact discrepancy still needs assessment. The check remains
active and unchanged; it is not dismissed as correct handling.

Two experimental choices are deliberately **not** claimed as derived by this
change: the partial-contact square-root clock and continuing full-patch plane
fitting. Existing-overlap, wall and partial-contact angular behavior remain
unqualified. The next step is to investigate the contact contribution separately,
using these source-shaped probes rather than compensating for a rigid predictor.

```sh
cargo test -p nfm-sim --lib compression_tests
cargo test -p nfm-sim --lib free_probe_motion_preserves
cargo test -p nfm-sim --lib ramp_entry::prediction
cargo test -p nfm-sim --lib side_impact_rebound_matches_contacted_points_motion
cargo test -p nfm-sim --lib a_banked_rebound_obeys
```
