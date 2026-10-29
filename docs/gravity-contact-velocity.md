# Contact rates after authored gravity interpolation

**Retired experiment:** the gravity-dependent velocity frame was removed during the
[physical-state audit](physics-model.md). Current motion has no velocity offset.
The formulas, API names and results below describe the older revision, not
requirements for the current runtime. Reproduce them from the corresponding
source-control revision.

This follows the [authored gravity-flow experiment](authored-gravity-flow.md).
The position interpolation had changed the relationship between a stored source
rate and actual motion, but contact still interpreted them as the same quantity.
This was an incomplete experimental adaptation, not a discrepancy in the direct
Java port. The ordinary path remains unchanged.

## The mismatch and correction

For elapsed authored time `t`, the interpolated gravity flow is:

```
s(t) = s0 + g*t
y(t) = y0 + s0*t + g*t*(t+1)/2
```

Therefore its instantaneous vertical motion rate is:

```
u(t) = dy/dt = s(t) + g/2
```

With `g=7`, a negative stored rate can still describe a downward arrival. The
old floor branch checked `s > 0`, skipping restitution in such a case.

The regression starts exactly on the floor, without a previous support latch,
and with stored rate -3.6 at 120 Hz. The trajectory arrives downward. After
gravity the stored rate is about -2.3893, but actual motion is +1.1107. Before
the fix it retains that downward motion after projection. With the unchanged
Tornado restitution coefficient, outgoing motion should be -0.2221.

Both the world floor and raised horizontal trackers now evaluate restitution and
impact damage with `u`. The impulse delta is applied directly to `s`: adding a
constant frame offset does not change a velocity difference. If the source
coefficient is `b`, the response is still `u_out = u_in - b*abs(u_in)` for an
arriving point. No fitted strength, frequency multiplier, velocity cap or
special case for a car or rate is introduced.

Slope penetration feedback and car-to-car impulses already change velocity by
a delta; this affine conversion does not change those deltas. The uniform
conversion also cancels in the existing shared-rebound translation calculation.
Those operations are not rewritten for this correction.

This intentionally changes experimental contact numbers even for a source-sized
step: the same coefficient now acts on the derivative of the selected flow.
`experimental_scaling=false` retains the original source response and bitwise
Java fixtures. It would be incorrect to require both conventions to produce
identical stored outgoing rates.

## Stationary support and consumers

A zero physical vertical target is `s=-g/2` in this convention. Vertical tyre grip
uses that target, and fresh-grid construction selects its initial rates from
the requested physics mode before spawning the cars. The ordinary mode starts
at zero as before. Snapshots already contain stored rates; loading a snapshot
does not convert or initialize them again.

`VehicleDynamics::motion_velocity` and `wheel_motion_velocity` expose derivatives
in legacy axes/units per authored update. AI sensing, landing dust and wheel
animation use those values. Raw rate sums remain available for the ported source
operations. A stationary tilted car must not spin its wheels merely because its
stored vertical rate is nonzero.

## What the 59 Hz trace established

The first partial side impact allocates much of its response to rotation. The
old position-only experiment leaves the mean stored rate near -3.432, which is
slightly downward in the interpolated motion convention. Its next body-origin
sample moves downward, despite a negative stored number.

Using motion rates for restitution fixes that boundary inconsistency. The
original `experimental_side_landing_keeps_rebound_and_can_leave_support` now
passes at every tested rate, including 59 Hz, without changing its assertions.
The phase report includes the exact source-update control and writes
`nfm-gravity-contact.csv` in the system temporary directory.

## Verification and limits

- The new negative-stored-rate regression was run against the previous movement
  code and failed with downward motion +1.1107 instead of outgoing -0.2221.
  It now passes across 20/21/59/120/240 Hz, two floor heights and four starting
  rates, and checks actual next-step displacement when the rebound should leave.
- Central differences of actual free-flight positions agree with the motion-rate
  conversion. The existing fractional-gravity and orientation checks remain.
- Fresh-grid rest, continuous support, stationary AI observations and snapshot
  restoration are checked in both physics modes. Stationary tilted wheel
  presentation has its own regression.
- All four Java reference tests, seven replay/rollback tests, five wheel-visual
  tests, manifest/protocol tests and strict Clippy pass.
- The full unit suite has 220 passes and the same 14 pre-existing failures.
  The landing sweep returns to its six older failures; the new 59 Hz failure is
  resolved. No previous assertion budget was increased.
- In the 20,208-row landing/ramp matrix, all Java/ordinary rows remain identical.
  The 9,024 experimental rows still have zero motion alarms and zero nonfinite
  states. Penetration above 0.1 cm occurs in 7,643 rows, previously 7,558; those
  contacts remain unqualified rather than being tuned to a count.

The rough-road speed gain from position interpolation alone was not robust to
making contact consistent. Five-second, eight-seed scheduled grade-3 physical
speed changes from 198.64 to 188.82 at 21 Hz, 177.34 to 156.81 at 120 Hz and
178.98 to 153.25 at 240 Hz. The correction is retained for its derivation and
reproduced contact bug, not judged by improving those endpoints. The remaining
rough-road traction/contact differences still need investigation and playtesting.

All participants need matching builds: content fingerprint v53 / protocol 100.
No new configuration flag or protocol compatibility path is added.

```sh
cargo test -p nfm-sim --lib gravity_tests
cargo test -p nfm-sim --lib report_side_impact_velocity_convention -- --ignored --nocapture
cargo test -p nfm-content --test landing_sweep experimental_side_landing_keeps_rebound_and_can_leave_support
cargo test -p nfm-sim --features legacy-oracle --test physics --test rollback
cargo test -p nfm-game presentation::wheels::tests
```
