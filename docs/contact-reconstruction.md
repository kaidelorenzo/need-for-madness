# Temporary contact probes and body reconstruction

This audit follows model v70's landing controller through position reconstruction
and the next update's probe construction. It adds analytical contracts and an
actual movement-schedule test, without changing runtime physics or the protocol.
The preceding [rotation-clock audit](landing-rotation-clock.md) covers the angular
operator. This document checks what happens after that operator returns.

## Source order and current extension

Mad.drive rotates local anchors by physical roll, pitch, then heading. Temporary
probes receive travel and contact projection. The pair controller changes
physical roll/pitch; source yaw response and flat-angle snaps also precede
[origin reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427).
The next update constructs new anchors from the saved origin and physical angles.
Probe deformation is not saved. The followed model angles are updated afterward;
they do not replace the physical angles used to rebuild these probes.

The experimental coordinate inverse subtracts the **complete rotated anchor
centroid** from the corrected world centroid. This is an existing geometric fix,
not a time conversion. Java's formulas approximate that inverse and can introduce
uncommanded origin drift with asymmetric anchors or combined rotations. The
ordinary comparison path retains those source formulas and integer narrowing.

The experimental inverse uses final physical orientation, including final
heading, exactly once. It neither reapplies the angular increment nor rotates
the corrected world points a second time. No velocity channel is changed here.
Commanded aerial translation is added separately once as velocity times duration,
as in the source. The existing final wall constraint is a subsequent geometric
operation; the centroid contract below describes reconstruction before that
constraint or other explicit offsets.

## Coordinate contract

Let `a_i` be local anchors, including their current `grat` support offset; `R0`
and `R1` are initial and final rotation matrices. Initial origin is `O0`, common
travel is `T`, and per-probe correction is `q_i`. Correction can include existing
overlap repair plus movement-generated projection; both are distances here.

```
initial point_i = O0 + R0 a_i
corrected point_i = initial point_i + T + q_i
C = mean(corrected points)
O1 = C - R1 mean(a)
rebuilt point_i = C + R1 (a_i - mean(a))
```

Consequences:

- Rebuilt and corrected centroids agree. Travel and mean projection appear once.
- Changing orientation shifts the model origin around that centroid, which is
  necessary for an off-center model. This is not a second force or translation.
- Reconstructing the fresh rigid layout again is an identity at the same pose.
- Neither existing repair nor movement projection receives another duration
  multiplier here: corrected points already contain the actual displacement.

For each wheel the remaining difference is:

```
rebuilt_i - corrected_i =
    (R1 - R0) (a_i - mean(a)) + mean(q) - q_i
```

These differences sum to zero. They describe discarded temporary deformation
and the chosen orientation change, not lost or duplicated centroid movement.

## Partial projection is not a persistent contact constraint

Hold orientation fixed and let all four flat probes descend eight centimetres
into a horizontal plane. Project only the specified subset back to that plane:

| Projected probes | Upward centroid correction | Overlap after rigid rebuilding |
| --- | --- | --- |
| One | 2 cm | 6 cm |
| Two | 4 cm | 4 cm |
| Four | 8 cm | 0 cm |

An isolated unit test gets these exact results from both the source reconstruction
formula and the experimental inverse with symmetric anchors. It does not claim
these are complete Java landing trajectories: the real angular response also
changes orientation before rebuilding.

A persistent constraint solver would prevent such overlap differently, but that
would introduce a different contact model. Reprojecting the entire rigid body,
retaining the deformed anchors or inventing an extra impulse is not justified
by this finding alone. Repeated overlap is not automatically a high-rate bug.

## What the tests establish

Two operator tests cover one- and two-probe corrections, asymmetric anchors,
both support-offset signs, common travel, simultaneous changes in all three
angles, the per-wheel residual equation and reconstruction identity. Rotation
expectations use independent scalar equations in double precision; tolerance
covers float arithmetic rather than allowed gameplay error.

A movement-schedule test exercises single-corner and two-corner flat-floor
contacts at 20, 21, 59, 60, 120, 144 and 240 Hz. Free descent is held at `20*h`
centimetres by compensating gravity in the fixture. It verifies:

- The intended partial contact actually happens.
- Reconstructed probe centroid matches the projected centroid.
- Reconstruction changes neither physical angles nor reflected velocities.
- The next tick starts from the fresh rigid points observed after reconstruction,
  without retaining deformation or applying travel a second time.

The test prints signed lowest-wheel floor offset (positive is overlap), along
with contact count and physical angles. It does not assert a target bounce or
require trajectory equality between different durations.

```sh
cargo test -p nfm-sim --lib legacy_physics::chassis::reconstruction_tests
cargo test -p nfm-sim --lib landing_reconstruction_preserves -- --nocapture
```

## Finding and next boundary

No new clock-domain mistake or duplicate transform was found at reconstruction.
The source-shaped temporary-probe architecture remains intact. Partial-contact
residuals can be explained directly by geometry; they are not sufficient reason
to alter the inverse or add a solver.

The next useful investigation is **contact re-entry after rebuilding**: track the
signed surface gap, next tick's incoming motion, contact eligibility and impulse
decision together. Distinguish genuine return toward a surface from projection
of existing overlap during separation. That can expose an actual repeated
response without treating every geometric residual as a physics bug or tuning a
bounce endpoint.

Verification: all three new checks pass. With `legacy-oracle`, 62 legacy
component checks pass, and the full unit suite reports 284 passes, the same 18
failing test names as before this audit, and 61 ignored reports. Four Java
reference integration tests, seven rollback/replay tests, and strict Clippy for
all simulation targets/features also pass.

## Saved floor failures: source and high-rate decomposition

A follow-up to model v74 freezes the first floor-clearance failures. This is a
**test and diagnosis change only**: no physics behavior, flags, protocol, contact
model or acceptance thresholds change.

Two additional fixtures execute the pinned Java `Mad.drive` through its existing
seven observation phases. The traced runner cross-checks its final state against
an uninstrumented copy on every tick. Both start Tornado Shark at roll -30 degrees,
zero horizontal speed and a twenty-centimetre wheel clearance (integer origin
for Java). One uses descent 100 over six source updates; the other descent 10
over eight. Rust matches every saved phase, including the contact re-entry.

### All four probes can be flat while the retained car is tilted

In the fast source drop, all four probes arrive below the floor on update one.
Each is projected to y=250 and reflected to the identical vertical channel
-39.233337. The source pair controller's equal-channel guard applies no rotation;
the angle normalization changes -30 to 330 degrees without changing orientation.

Reconstruction sets the *probe centroid* to the projected centroid and rebuilds
the retained tilted rigid shape. Tornado's centered transverse span is +/-65 cm,
so a 30-degree bank contributes +/-32.5 cm vertically. Java's integer origin
narrowing shifts this centroid upward by 0.89489 cm. Its lower reconstructed
corner is therefore at **281.60511 cm**, or **31.60511 cm below the floor**.
The continuous-coordinate paths produce the unrounded 32.5 cm residual.

This is not a missing time multiplier: the same geometry follows at native
duration, 20 Hz and 21 Hz, independently of the experimental and Java-bug-fix
switches. On the second source update the lower probe reaches y=249.37177 while
moving upward. Java's five-cm speculative skin projects it down to 250 again;
its negative incoming velocity is unchanged. The new regression distinguishes
that positional adjustment from an extra bounce impulse. Neither reconstruction
nor the next overlap/skin projection adds a second velocity kick in these cases.

The slower Java drop has staggered pair impacts. Its projected probes are also
clear of the floor, yet the rebuilt lower corner reaches **263.32397 cm** on
update three. The native solver therefore exhibits partial-contact residuals as
well as the all-four case. These measurements concern virtual contact probes,
not an assertion that the visible car mesh penetrates by the same amount.

### Where the saved finer-rate residual comes from

The movement test reproduces the original fractional-origin content fixtures,
with Java bug fixes both off and on. At their first reconstructed overlap all
projected points remain on or above the floor. For a pure roll, the residual of
wheel `k` decomposes exactly as:

```
rebuilt_y[k] - projected_y[k] =
    keyx[k] * (sin(final_roll) - sin(initial_roll))
    + mean(travel_y) - travel_y[k]
    + mean(projection_y) - projection_y[k]
```

`travel_y` is the actual free-probe displacement and `projection_y` the actual
contact correction. These terms are distances, not rates to scale again.
The independent double-precision sum agrees within 0.002 cm of arithmetic
precision. The physical velocity channels are unchanged across reconstruction.

| Saved case | First overlap tick | Rotation term | Relative travel term | Relative projection term | Rebuilt depth |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ordinary 20 Hz, descent 10 | 3 | +6.700 cm | +12.902 cm | -4.981 cm | 14.622 cm |
| Experimental 60 Hz, descent 10 | 10 | -0.391 cm | +4.653 cm | -1.305 cm | 2.957 cm |
| Experimental 120 Hz, descent 100 | 2 | -0.171 cm | +11.962 cm | 0 cm | 4.007 cm |
| Experimental 240 Hz, descent 100 | 3 | -0.085 cm | +5.981 cm | 0 cm | 1.327 cm |

In the last two rows the projected lower-side probe was still clear (242.216
and 245.432 cm). The zero-mean shape discarded while rebuilding puts it below
the plane. The listed terms sum to the *difference from that projected point*,
not directly to its depth below 250. In the first two rows it was projected to
250, so the sum is also the depth.

No duplicate transform or extra impulse was found at this boundary. Enforcing
clearance after rebuilding would intentionally change Java's contact model,
centroid motion or retained orientation; the evidence does not justify doing
that merely to clear a sweep assertion. Conversely, reproducing these residuals
does not qualify all landing behavior. The four broader failing tests remain
active, including ordinary-path inversion alarms. The next useful component
case is one of those actual motion alarms, rather than eliminating this
source-derived geometric residual indiscriminately.

```sh
cargo test -p nfm-sim --lib floor_reconstruction_tests -- --nocapture
cargo run -p nfm-tools -- oracle reference/multiplayer-java
```
