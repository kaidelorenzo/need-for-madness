# Floor contact after rigid reconstruction

Model v81 / protocol 128 adds a positional repair under `java_bug_fixes`, at all
configured rates and independently of `experimental_scaling`. This is an
intentional correction to Java's contact model, not an elapsed-time conversion.
It changes physical position rather than lifting a rendered model.

## Reproduced defect

The source movement pass projects temporary wheel probes onto the floor, derives
its arcade angular response, and reconstructs the car from their centroid.
Rebuilding rigid anchors discards probe deformation. Preserving the centroid
does not preserve the floor inequalities: a rebuilt anchor can be below ground
even though all projected points were clear. The next update sees that overlap
again. Java's whole-object painter ordering often hides the visual intrusion.

The independent Java floor-projection fixture already reproduces this source
behavior, including re-entry with separating velocity. The ordinary uncorrected
source test remains unchanged. A new active movement test fails before this
repair: at 20 Hz, a 60-degree bank and descent channel 220 rebuild an anchor at
Y=306.29 against the Y=250 floor. A separate 120 Hz combined-angle case rebuilds
about 7.26 cm of overlap during a staggered landing. Later wheel arrivals can
then feel like another bounce after the car has entered the floor.

A late impulse is not automatically a bug. Java's four channels can reflect on
different ticks. We retain those actual arrivals and their restitution; the
repair does not coalesce impacts or invent an impact deadline.

## Retained correction

After origin reconstruction and wall-position constraints, if the ordered
contact pass encountered the global floor, rebuild the same rigid anchors and
calculate:

```text
overlap = max(0, max(anchor_y) - floor_y)
body_y -= overlap
```

This is the minimum normal translation satisfying the encountered floor for the
rebuilt shape. It has no timestep factor, fitted coefficient, penetration budget
or arbitrary height cap. Physical angles, wheel channels, reflection, damage,
control state and RNG calls are unchanged by this operation. Future contacts can
change because the physical car now starts at a different position.

Temporary probes remain temporary. No additional collision geometry, body pose,
angular momentum, timer, persistent probe patch or save-state field is added.
The original coordinate inverse still preserves the projected centroid before
this separate positional constraint. Test traces expose both boundaries as
`before_floor_repair` and `reconstructed`.

This is scoped to a floor encountered in the current contact pass. It is not a
universal mesh-versus-terrain collision solver. Elevated decks, slope/finite-plane
reconstruction, unsupported angular crossings, and body panels extending beyond
Java's anchor proxy need their own qualification. In particular, deeply oblique
or overturned visible hulls can still intersect the floor even with clear proxy
anchors. Do not claim that every reported green-road or landing artifact is fixed.

## Verification and observations

Sixty movement cases span 20/21/60/120/240 Hz, mirrored 30/60-degree banks and
three descent channels. Reconstructed anchors must satisfy the floor, with only
floating-point roundoff as tolerance. Outgoing channels must exactly match the
contact pass. Eight combined-angle simulation cases verify the same minimum
translation and exact saved-state replay on an actual positive repair.

Older centroid assertions now inspect the inverse before positional repair,
then separately verify the exact minimum translation, unchanged angles/channels
and unchanged horizontal position. They do not simply permit a larger centroid
error. The diagnostic retained-probe intervention records inverse error
separately from its complete carried displacement.

The reproduced 120 Hz combined-angle landing no longer carries its 7.26 cm
reconstruction overlap into the next tick. The remaining descending wheel still
reflects legitimately. This removes the burial component, not every subsequent
wheel contact. No measured bounce height was used to choose the correction.

The full active simulation/content check and independent Java fixture verification
pass. Source fixtures are not regenerated. See the [takeoff follow-up](grapefruit-playtest.md#controlled-takeoff-baselines-v81)
for remaining jump-height differences; those are not solved by this correction.
