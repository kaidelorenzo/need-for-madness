# Landing probes, rigid anchors and the displayed car

The neutral large-fall trace separates an inherited late virtual-probe impulse
from a concrete display-clearance omission. The omission is fixed by including
separately rendered tires in the existing display-only floor bound. No collision
response, reconstruction, channel velocity, model follower or simulation
fingerprint changes.

## Paired measurement

Three full-model Tornado falls run with neutral input at 21/120/240 Hz on a flat
floor with no trackers. Initial mean downward channel is 125 and forward channel
240, in authored units. Cases are:

| Case | Roll / pitch | Lowest initial probe gap | Front/rear spread |
| --- | --- | ---: | ---: |
| Steep | 0° / 55° | 6 cm | 0 |
| Combined | 20° / 65° | 75 cm | 30 |
| High combined | 20° / 65° | 2000 cm | 30 |

These use actual model polygons, including subsequent damage deformation. They
are not the earlier meshless native oracle cases. The simulator records start,
free, projected and reconstructed probe positions and incoming/outgoing channel
rates. The game independently runs the same cases through GGRS restore/advance
and samples its actual `interpolated_transform` at five interpolation fractions.

All **3,429 completed snapshots have matching digests** between the solver and
game reports. Render measurements include the physical body, followed body,
final display body, physical tires, final display tires and separate lift terms.
Tire radius and width come from the actual cached mesh. A cylinder support bound
is independent of spin; a focused test compares it against real mesh vertices
across sampled spin, steering and tilt. For this Tornado it stays within 2.5 mm.
The report also records actual tire vertices at zero spin as an independent check.
No GPU frames or camera impressions are inferred from these geometry measurements.

## What the larger fall shows at 120 Hz

Times are simulation times from the initial fall state; endpoint display poses
use alpha=1, so this discrepancy already exists without render interpolation.

| Time | Observation |
| --- | --- |
| 575 ms | First contact; partial contact and settling follow. |
| 683.33 ms | Third channel reflects; mean vertical channels turn upward. |
| 700 ms | Physical tire envelope is 40.54 cm above the floor. The former display tire envelope is 5.73 cm below it; actual zero-spin tire vertices are about 5.65 cm below it. |
| 1125 ms | Last channel reflects, while physical/display tire clearance is about 39.09 cm. The pending rebuilt anchor is 39.56 cm clear; its free virtual probe reaches within 0.49 cm of the floor. |

At 1125 ms the incoming channel 0 is +258.44 and its reflected value -62.54.
This produces a real additional upward change in the mean channels. The visible
car has already risen and fallen before that contact. The late event therefore
can appear as an airborne kick: the temporary collision prediction reaches the
floor while the retained shape and visible tires are still clear of it.

The trace does **not** show the car sitting stationary on the floor for the whole
550 ms between first and final contact. The early visible settling interval is
around a tenth of a second in this case. Source following, model shape and
contact-dependent display lift all affect that early appearance. Keeping these
intervals distinct avoids tuning the physics to an uncertain visual recollection.
This is a credible controlled reproduction of an extra kick, not proof that every
reported playtest occurrence has the same cause.

## Display-only fix

The floor-clearance code previously considered body polygons. Tires are separate
child cylinder meshes, so an above-floor body could leave its tires below ground
when followed angles lagged the physical pose. Losing a contact-dependent lift
could expose that omission during the early rebound.

The fix uses the same tire dimensions as mesh construction, the actual steering
angle and the interpolated parent pose to bound the tires. It takes the maximum
of the body and tire clearance requirements, not their sum. As with the existing
body bound, a physical tire already below ground permits that physical burial;
this does not modify collision geometry or force physically buried cars above
the floor. An ideal-cylinder bound covers spin without adding animation state.

At 700 ms the corrected display tire envelope is zero and actual zero-spin
vertices are about 0.08 cm clear. The physical clearance remains 40.54 cm. Thus
clipping is removed, but followed-body lag is not erased or claimed solved.
At the late 1125 ms reflection, the display correction is zero and clearance
remains 39.09 cm. The later physical impulse remains an open adaptation issue.

A regression drives the real large fall at 120/240 Hz, checks five interpolation
fractions and verifies that clear physical tires do not acquire display-only
floor penetration. It explicitly reproduces the former omission (physical
clearance above 20 cm, old visible penetration beyond 5 cm), then checks the new
bound and unchanged simulation snapshots. These thresholds locate the known
failure; the corrected bound allows only floating-point roundoff at the floor.

## Reproduction

```sh
cargo test -p nfm-sim --lib report_landing_solver_layers -- --ignored
cargo test -p nfm-game --bin nfm-game landing_layers -- --include-ignored
```

Reports write `nfm-solver-layers-{case}-{hz}.csv` and
`nfm-display-layers-{case}-{hz}.csv` in the system temporary directory. Join
completed solver rows to display rows with `alpha=1` by tick, requiring equal
snapshot digests. Other display rows represent `(tick - 1 + alpha)/hz` simulation
time using the current damaged mesh, as the real presentation does. This is a
represented-pose timeline, not a wall-clock latency measurement.

Validation: 126 presentation tests and 474 simulation unit tests pass. Both
ignored reports execute successfully, and all paired digests match after the
render fix. Strict all-target/all-feature game/simulation Clippy passes. The
simulation response and content fingerprint are unchanged.
