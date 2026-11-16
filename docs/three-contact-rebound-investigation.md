# Can three real contacts determine a shared chassis rebound?

The intended change is a response of the chassis to real contacts, not an
invented fourth collision, a shared upward-motion gate or stronger stretch
rotation. This investigation adds actual-contact observations, raised-platform
fixtures and a kinematic feasibility calculation. It applies no new impulse or
runtime response. Default physics and agreement remain v107 / wire 146.

## Current contacts and earlier hits are different information

The new ledger records each actual horizontal response at its source call site:
wheel, global-floor/tracker identity, world contact point, incoming channel and
outgoing channel. A reflection requires an incoming positive channel and an
outgoing negative channel. It also records the final horizontal support planes,
after later trackers have had the opportunity to invalidate an earlier patch.
No contact is inferred from a currently negative velocity alone.

On the unchanged compression path:

| Saved control | Rate | Third distinct wheel has reflected | Fourth distinct wheel has reflected | Largest simultaneous final patch strictly before the fourth reflection |
| --- | ---: | ---: | ---: | ---: |
| 75 cm combined fall | 21 Hz | 95 ms | 95 ms | 2 |
| 75 cm combined fall | 120 Hz | 183 ms | 408 ms | 1 |
| 20 m combined fall | 21 Hz | 95 ms | 95 ms | 2 |
| 20 m combined fall | 120 Hz | 108 ms | 550 ms | 1 |

Times are relative to first actual reflection, and third/fourth refer to the
history of distinct wheels, not simultaneous support. There are **no three-wheel
current patches or three-wheel simultaneous arrivals before the fourth hit** in
any of the six saved manifestation trajectories (including the third `phase101`
control). A rule requiring three current contacts cannot activate soon enough to
resolve these waits. This includes the 21 Hz large fall: its last pair arrive
together, but it does not build a simultaneous three-contact patch first.

Remembering three earlier hits is a different candidate. Those contact points
and impulses occurred at different times and body poses; they cannot silently be
passed to a solver as a current three-point contact patch. This finding does not
prove additional state is required: the existing channels already retain effects
of the earlier impulses.

## What three actual current contacts can determine

For a rigid body's vertical motion above a horizontal surface:

```
v_y(x,z) = a + b*x + c*z
```

Three distinct, non-collinear contact locations and their outgoing vertical
speeds determine these three normal-motion coefficients: vertical translation
and the pitch/roll contributions. They do not determine the other three rigid
motion degrees of freedom, or the contact forces.

A test-only calculation tentatively interprets the source channels as rigid
point velocities and fits that affine field to exactly three actual reflected
contacts on one horizontal plane. This is a hypothetical interpretation, not a
claim that the existing deformation channels already are rigid-point speeds. It rejects insufficient, duplicate-wheel,
collinear, mixed-height and non-arriving data. The fourth corner's speed is an
evaluation of the resulting field, not a collision detection or a new impact
event. The calculation is invariant under translation to another platform.

The fourth speed need not point upward. A component example has three upward
contact speeds `[-3, -1, -1]`; its rigid-motion continuation gives the opposite
corner a downward speed of `+1` while the centroid moves upward. Thus a shared
chassis rebound does not mean that every virtual wheel must have negative speed.

This fit is kinematics only. It supplies no justification for assigning the
result directly to the engine's virtual channels, which also carry deformation
and feed the source compression/angular operator.

## Elevated platforms and edges

The integration fixtures use real finite horizontal trackers at heights −750 cm
and −1750 cm, at 21 and 120 Hz. A 45° heading lets a platform edge pass between
projected anchors. The edge is computed from the model geometry rather than a
hard-coded corner identity. Two-, three- and four-wheel footprints produce
exactly that many actual contacts in all 12 fixture configurations. No global
floor hit or unsupported-corner event is fabricated.

For the symmetric three-contact fixture at 120 Hz:

- The actual three contacts leave each arriving channel near −4.242 source units.
- The unsupported fourth channel remains near +21.211.
- The mean of the actual four channels is +2.121 (downward).
- The three-contact rigid continuation predicts −4.242 at every corner.

That continuation would change the sum of channel velocities by about −25.453
source units if naively assigned back. It is not merely another way to average
the same response. In this symmetric fixture the change equals the missing
wheel's full authored rebound response, despite that wheel having no contact.

This does **not** rule out the proposed shared chassis model. The real contacts
can support and rebound the whole body. It means the appropriate impulse and
its distribution must be computed at those real contacts, rather than added by
copying an extrapolated fourth-wheel velocity. The same relative results at
both platform heights confirm this is not a global-ground-plane calculation.

## Consequence for the next implementation

Do not promote a literal three-current-contact trigger as the ghost-bounce fix:
it cannot activate during the measured delay. Do not substitute three historical
contacts into the current-patch fit, or silently treat the fit as an impulse law.

The next coherent investigation is how each actual contact impulse should
contribute to shared chassis translation and rotation through the existing
channels. The ledger now provides the incoming/outgoing change and its actual
location. A proposed coupling must account for contact effective mass, avoid
pulling impulses at unsupported points, and explain its interaction with the
existing compression-based angular response so rotation is not counted twice.
It may act from the first real contact rather than needing a three-hit counter.

This is an intentional contact-model question, not an established Java bug or a
pure timestep extension. No new production setting, contact history, fourth-hit
sound/damage event or snapshot state is introduced here.

## Reproduction and verification

```sh
cargo test -p nfm-sim --all-features --lib phases::patch -- --include-ignored --nocapture
```

The six checks include four active component/integration tests and two explicit
reports. They write:

- `nfm-three-contact-scope.csv`: arrival-history versus simultaneous patch scope.
- `nfm-three-contact-events.csv`: actual horizontal response ledger.
- `nfm-three-contact-platform-fit.csv`: observed and inferred platform motion.

Files are under the system temporary directory. The complete simulation suite
passes 641 active unit tests and 36 integration tests, with 141 ignored tests.
Strict all-target/all-feature simulation Clippy, formatting and whitespace
checks pass. This diagnostic-only work does not change or requalify the three
previously recorded v107 real-content AI regressions.
