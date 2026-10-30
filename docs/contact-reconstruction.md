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
