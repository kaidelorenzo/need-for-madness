# Landing rotation: source operator and clock audit

Historical model v70 / protocol 117 checkpoint. The
[v79 squared-shortening follow-up](grapefruit-playtest.md#retained-squared-shortening-clock-v79)
replaces the vector-extrapolation clock below. The source and ordinary comparison paths are unchanged.
The [v71 re-entry follow-up](contact-reentry.md) corrects which actual edge is
the starting orientation for geometric direction; the clock corrections below remain.
This review follows the existing temporary-probe architecture and corrects two
Rust clock-domain mistakes in the experimental angular controller.

## Trace the actual source operation

[Mad.drive L1274–1368](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274)
examines two longitudinal and two transverse wheel pairs **after projection and
velocity response**. For each pair:

1. Equal outgoing vertical channels produce zero.
2. Otherwise their ordering chooses the sign.
3. The projected 3D pair length divided by its authored rest span supplies
   `acos(length/rest)`, narrowed to an integer degree. The source's near-rest/
   stretched branch supplies one degree instead.
4. The strongest pair supplies pitch or roll, with the existing inverted-pose
   signs. The source then applies its full-ground flat-angle snaps.
5. [L1427 onward](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427)
   reconstructs the model origin from the temporary probe positions.

The probes are transient. Java does not carry their deformation into a new
contact episode or derive a rigid-body inertia state from them. Equal outgoing
channels, strongest-pair selection and discrete reflection remain source rules.

## Classify the quantities before changing them

| Stage | Quantity | Clock handling |
| --- | --- | --- |
| Free prediction | Velocity channels, cm/authored update | Integrate travel over actual duration `h`. Common translation cancels in pair edges. |
| Contact projection | Temporary points and geometric repair, cm | Project the actual points without a duration multiplier. |
| Reflection | Arriving/outgoing velocity channels | Preserve the discrete source response and its strength. |
| Angular calibration | Java's finite authored increment | The declared extension interprets this reference-update response as an angular rate. |
| Movement-generated projection input | A displacement produced during `h` | Convert to reference travel **before** applying the nonlinear angle map. |
| Existing geometric repair | A distance | Keep it unscaled in reference geometry; the resulting angular controller response advances over time. |
| Shortening gate | Classification of the reference angular response | Compare the same reference endpoints used to calculate that response. |
| Geometric correction direction | Tangent toward the actual projected edge | Keep actual contact geometry; this is not a time-normalized velocity. |
| Final pair selection | Strongest signed candidate | Preserve pair order and source inverted-pose mapping. |
| Model-origin reconstruction | Coordinate inverse using corrected points | No further time multiplier: those points already contain travel and projection. |

The reference-rate interpretation is a model choice for extending Java's finite
update, not proof that its angle is the exact instantaneous derivative of a
physical wheel edge. It keeps the source response curve rather than introducing
inertia, a new angular state, contact batching or fitted bounce strength.

## Why the displacement conversion is not double scaling

All time below is in authored-update units. Let `E0` be the initial pair edge,
`U` its relative vertical travel over one reference update, `G` the initial
geometric edge repair, and `C(h)` the total edge correction applied to this tick's
free prediction. Then:

```
M(h) = C(h) - G
E_reference_free = E0 + U
E_reference_corrected = E_reference_free + G + M(h)/h
Phi(E) = acos(clamp(length(E)/rest_span, 0, 1))
```

The free angular calibration and the difference
`Phi(E_reference_corrected) - Phi(E_reference_free)` are composed in reference
units, then integrated once over `h`. The free part uses the existing analytic
rigid-edge expression to avoid world-position/heading roundoff.

`M/h` converts an already integrated motion correction back to reference travel.
The final `*h` integrates an angular rate. They occur on opposite sides of a
nonlinear function and serve different purposes. Multiplying the angle obtained
from the shorter-step chord by `h` instead would apply another duration factor
without first recovering the authored response.

Neither reference edge replaces a collision probe or a saved body coordinate.
Actual projection, reflection, support detection and origin reconstruction still
use the actual simulation tick's geometry.

## Two implementation mistakes

### Equal substep lengths do not imply equal reference lengths

The old shortcut dropped the contact contribution when free and corrected edges
had equal length during the actual tick. That equivalence does not survive the
reference conversion.

An isolated pair fixture uses `E0=(80,60)`, relative vertical travel `U=(0,-60)`,
and already-overlapping contact constraints fixing the corrected edge at
`(30,80)`. At `h=0.5`:

```
actual free edge      = (80,30), squared length 7300
actual corrected edge = (30,80), squared length 7300
reference free edge   = (80, 0), squared length 6400
reference corrected  = (30,80), squared length 7300
```

The reference contact contribution has magnitude **2.7817257 degrees** over
that half-update. The old shortcut incorrectly made it zero. The valid shortcut
now requires actual **edge identity and no initial relative repair**, which
really does leave the response unchanged. Equality of lengths alone is removed.

### The shortening gate was classifying a different response

The old direction gate used actual-step shortening while the magnitude used
reference-unit shortening. In the same fixture at `h=0.25`, the actual free edge
is `(80,45)` and is longer than `(30,80)`. The gate therefore invoked the geometric
sign override, even though the reference contact contribution reduces compression.
The resulting authored roll rate was **+31.30571 degrees**, versus
**-31.30571** at `h=1`, with the same reference inputs and outgoing channel order.

The gate now uses reference squared lengths. Its output no longer changes
because an unrelated shorter-step length happens to cross the corrected length.

The geometric direction uses actual contact geometry, not the future reference
chord. This checkpoint retained the existing **free-probe** tangent, and its
wall-entry test protected that behavior. The [re-entry follow-up](contact-reentry.md)
shows why the correct starting edge is the **saved rigid pose** instead. For the
wall example, free edge `(80,30)` to projected edge `(67.5,30)` turns positively,
but the body is still at edge `(80,60)` and must turn negatively. The old test
asserted the wrong policy; it now checks direction from the saved pose. This does
not invalidate the reference-unit shortening gate or equality-shortcut fix.

## Existing behavior choices kept explicit

These are separate from this clock correction:

- **Continuous weak fallback:** Java's one-degree response for arbitrarily small
  unequal channels is replaced experimentally by a size-relative slew tending
  to zero. This is an existing near-rest stability change, not just multiplication
  by elapsed time.
- **Geometric sign override:** Java chooses the sign from outgoing vertical
  channel order. The existing experimental override uses the local correction
  direction when contact contributes shortening. Its separating-contact feedback
  reproduction is documented in [the direction investigation](contact-rotation-direction.md).
  This patch retains that policy and its actual geometric direction, while fixing
  the clock used by its shortening gate.
- **Full support plane fitting:** A continuing fully projected patch can fit its
  plane normal. Java's original near-flat snap is narrower. This is a deliberate
  geometric behavior extension, not a required angular-rate conversion.
- **Exact origin inversion:** Subtracting the complete rotated anchor centroid
  repairs a coordinate mismatch for asymmetric models. It is independent of tick
  duration and does not add rebound momentum.

The audit does not silently promote these policies into claims of exact Java
parity. They stay under the existing experimental option. No new policy, setting,
coefficient, collision lifetime, persistent probe or angular ceiling was added.

## Unit evidence and verification

Four isolated operator checks cover the erased reference response, the consistent
shortening gate, source-sized mixed-projection behavior and preservation of the
actual geometric correction direction:

```sh
cargo test -p nfm-sim --all-features --lib reference_contact
cargo test -p nfm-sim --all-features --lib reference_shortening_gate
cargo test -p nfm-sim --all-features --lib projection_direction_uses_the_saved_pose
```

The older identity-projection control now also supplies identity initial repair;
it had incorrectly retained a nonzero repair from its preceding fixture. Its
exact expected weak response is unchanged. No gameplay motion tolerance changed.

All **60 component checks** pass. The broader simulation suite reports **281
passes, the same 18 failing names, and 61 ignored reports**. Four source-reference
integration checks and seven rollback/replay checks pass, including the unchanged
ordinary canonical replay fingerprint. Strict Clippy passes. These establish the
operator correction and preserve the comparison boundary; complete landing feel
and recovery remain subjects for subsequent investigation and playtesting.
