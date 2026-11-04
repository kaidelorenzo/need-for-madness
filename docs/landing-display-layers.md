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

## Touchdown versus the first upward response

The next analysis distinguishes the beginning of an impact from the later last
reflection. The half-second last-channel delay is **not** a measurement of how
long the car waits before any upward response.

The following table uses completed-tick samples of the same full-model neutral
cases. The first column is first solver contact to the first negative mean
vertical channel (upward). The second is first contact to the start of the first
monotonic upward run of the displayed model origin lasting at least one authored
update (48.18 ms). Display origin equals physical origin plus recorded contact
and floor lift. Neither is inferred from a single lowest tire vertex.

| Case / runtime rate | Contact → mean channels upward | Contact → displayed-origin upward run |
| --- | ---: | ---: |
| Steep / 21 Hz | 47.62 ms | 47.62 ms |
| Steep / 120 Hz | 83.33 ms | 108.33 ms |
| Steep / 240 Hz | 87.50 ms | 112.50 ms |
| Combined / 21 Hz | 95.24 ms | 47.62 ms |
| Combined / 120 Hz | 183.33 ms | 191.67 ms |
| Combined / 240 Hz | 187.50 ms | 191.67 ms |
| High combined / 21 Hz | 95.24 ms | 47.62 ms |
| High combined / 120 Hz | 108.33 ms | 133.33 ms |
| High combined / 240 Hz | 120.83 ms | 141.67 ms |

These are Rust runtime comparisons with the same options, **not new Java parity
measurements**. At 21 Hz adjacent samples are 47.62 ms apart, so the table must
not be read as sub-millisecond knowledge of continuous event timing. Origin
movement and channel direction need not coincide: orientation reconstruction and
display lift move the origin separately from free centroid translation.

The high 120 Hz case has first contact at 575 ms and an early display-origin rise
of about 37 cm over 16.67 ms, followed by further settling. Its next upward run
starts at 708.33 ms, lasts 200 ms and gains about 58 cm. The later upward run
starts at 1125 ms. The combined 120 Hz case similarly has a short early pulse,
a smaller 83 ms upward run beginning at 216.67 ms, and another rise at 433.33 ms.
These are separate movements, not one motionless interval.

The run criterion is an exploratory description, not a gameplay acceptance
threshold. Requiring 100 ms would skip that real 83 ms first rise and misleadingly
label 433 ms as the first sustained response. Keep the complete timeline rather
than optimize physics to such a classification. The paired CSVs contain the
origin and lift terms needed to enumerate every run, its duration and its gain.

Using a 2.5 mm floor band on the lowest displayed body/tire point, the interpolated
high 120 Hz trace first reaches the floor at about 564.58 ms, preceding the first
solver contact. Its longer origin rise therefore starts about 144 ms after that
geometric touch. The corresponding 240 Hz interval is about 157 ms, and the
combined 120/240 Hz intervals about 202/206 ms. Those detections are unchanged
with a 2 cm band. They describe sampled world geometry, not camera perception or
wall-clock input lag. The steep fixture already starts with bodywork overlapping
the floor; it cannot qualify a first visible touchdown time and is excluded from
that measurement.

## Retaining point locations: a passive check, not a new solver

Keeping wheel/probe positions across rebuilding would indeed stop discarded
relative travel. A focused passive calculation starts from the independently
verified native post-second-update state, with three channels already upward
and the remaining one downward at 109 authored units. It keeps only that point's
free vertical trajectory, without feeding it back into contacts, rotation or
simulation state.

With constant gravity 7, its floor-band entry solves
`y0 + v0*h + 3.5*h*h = 245`. The point reaches that band at about **26.88 ms**;
a 120 Hz loop first observes it on sample four, at **33.33 ms**. The current
reconstructed path reflects after 441.67 ms. At sample four, however, the current
rigid anchor is still over 60 cm above the floor. This quantifies the lost-travel
effect and the separation a complete alternative would have to address. It does
not predict where a different solver would put the car after coupled impulses.

Simply retaining four points is not a drop-in edit to the current extension:
`free_pair_shortening` derives its starting edge from fixed local anchors and
physical orientation. Its formula assumes the freshly rebuilt source shape.
A retained, deformed point arrangement would require its actual edge geometry
in that calculation, as well as a coherent relationship to commanded rotation,
wall corrections, support-offset changes and repairs. Otherwise an apparent
improvement could come from passing incompatible geometry to the old formula.

The earlier related experiment remains saved at `f14b9c7` on
`experiment/persistent-impact-patch`. It retained centered local deformation
with pending-contact and release policies; those policies were not qualified as
necessary time conversions and were removed. That old result is not evidence
that literal full-time position retention is correct for the current engine.
No persistent points, lifetime rules or new runtime flag are introduced here.

Reproduce the passive comparison with:

```sh
cargo test -p nfm-sim --lib independently_continuing
```

Follow-up validation: all 475 simulation unit tests and strict all-target,
all-feature simulation Clippy pass. The passive calculation does not feed back
into physics; runtime behavior and defaults remain unchanged in this follow-up.
