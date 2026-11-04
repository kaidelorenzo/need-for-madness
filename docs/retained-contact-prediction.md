# Retained-body contact prediction experiment

`[race] experimental_contacts = true` selects an **off-by-default contact-model
experiment**. It is independent of `experimental_scaling` and `java_bug_fixes`.
It is not a new demonstrated Java defect or an established timestep conversion.
The ordinary source-shaped solver remains the default.

## Question

Java advances temporary, deforming contact probes and later reconstructs a rigid
car. Relative wheel channels can move a temporary probe much faster than the
rigid anchor it represents. The [rotation-transfer audit](pair-rotation-transfer.md)
shows that this is not explained by a missing finite-angle cross term. A floor
impulse can therefore fire while the retained rigid anchor is still airborne.

The experiment asks whether terrain contact can follow retained body movement
without replacing Java's turning calculation or introducing persistent probes.

## Implementation

The solver keeps two **temporary** geometries within each update:

1. `T`: the existing deforming probes. Their compression still drives the
   existing pair-selection/angular calculation.
2. `R`: the rigid anchors obtained by predicting the existing free turn and
   reconstruction, including commanded air translation exactly once.

Terrain projects `R` to `Rc`. The final source angular response receives
`T + (Rc - R)`: the original free compression plus the actual contact correction.
It does not turn from rigid geometry alone, which would discard Java's free
compression response.

The final origin retains the predicted free origin, adds the mean contact
correction, and compensates for the change in the rotated layout's local mean.
Reapplying Java's approximate inverse to the predicted rigid geometry would apply
its source translation error twice; this formulation preserves the selected
origin policy exactly once.

Horizontal floor and elevated-plane impulses also require the predicted anchor
to move toward the plane. An overlapping but departing anchor may be projected
out; it must not reflect a stale downward channel again. The existing spatial
contact skin excludes departing exterior anchors in this mode too. Slopes and
walls retain their existing response laws, applied to the new contact geometry.

No probe positions, new velocities, release timers, angular inertia, bounce
coefficients or hand-tuned thresholds are added to saved state. The original
restitution and damage calculations remain in use. Prediction shares the angular
function with the final response; diagnostic preview calls are excluded from the
applied-rotation trace.

## Findings

These are observations from the three-second flat-floor, full-model Tornado
Shark reports, not parity tolerances or acceptance targets. Both existing physics
flags are enabled in these comparisons.

| 120 Hz scenario | Model | First contact | First upward centroid step | First corner-0 reflection |
| --- | --- | ---: | ---: | ---: |
| Steep, low drop | Existing | 8 ms | 100 ms | 92 ms |
| Steep, low drop | Retained contacts | 8 ms | 108 ms | 100 ms |
| Combined angles, 75 cm clearance | Existing | 25 ms | 217 ms | 433 ms |
| Combined angles, 75 cm clearance | Retained contacts | 33 ms | 100 ms | 258 ms |
| Combined angles, 20 m clearance | Existing | 575 ms | 692 ms | 1125 ms |
| Combined angles, 20 m clearance | Retained contacts | 583 ms | 783 ms | 1133 ms |

The retained model removes the demonstrated airborne impulse. In the saved
large-fall state immediately before 1125 ms, the old virtual probe reaches the
floor skin even though the rebuilt corner ends about 40 cm above ground. From
that **identical saved state**, retained contact prediction keeps the corner
clear and does not reflect its channel.

It **does not solve delayed rebound**. In an entire retained-model run, the
large-fall corner still reflects late, now at actual predicted contact. The
retained corner ends roughly 8 cm above the plane after the ensuing rotation,
versus roughly 40 cm in the old run. These post-response positions must not be
confused with the geometry tested for the impulse. Lower-rate results also
change: the combined 21 Hz case first moves upward at 333 ms rather than 190 ms.
This is a model change, not a transparent source correction.

Contact geometry and the source wheel channels still describe different kinds
of motion. Contact prediction alone does not establish that reflecting those
channels produces the right rebound. Understanding that response is the next
investigation; increasing restitution or adding a delayed-release rule would not
explain it. Ramps, rough terrain, walls, traffic and live handling remain
unqualified with this model, so it stays disabled by default.

## Verification and reproduction

- Exact free-flight identity across source/adapted clocks, both origin policies,
  six upright/inverted poses, yaw and neutral/combined trick inputs. Body,
  channels, integration state and RNG must match; predicted rigid anchors must
  equal the actual final anchors when no contact occurs.
- A saved-state regression rejects the old airborne late-wheel impulse.
- Multi-rate, multi-angle floor tests require reflected channels to have actual
  approaching rigid contact; endpoint bounce heights are not assertions.
- GGRS save/load replay checks at 21, 120 and 240 Hz.
- Configuration round trips, distinct content fingerprints and room-policy tests.
  Room settings distribute the flag; a dedicated server owns its value.

Run `cargo test -p nfm-sim retained_`, then the normal simulation/content/network
suites. For paired solver/display CSV reports:

```sh
cargo test -p nfm-sim --lib report_landing_solver_layers -- --ignored
cargo test -p nfm-game report_landing_display_layers -- --ignored
```

The reports include both models; enabled runs have a `-retained` filename suffix
in the system temporary directory. Join solver/display rows only by matching
completed snapshot digest, as in [display layers](landing-display-layers.md).
Content identity is v88 and the network protocol is 138; no backward wire
compatibility is retained.

The paired reports matched all 6,858 completed solver/display snapshot digests
across both models. Simulation and content suites passed with one test thread;
the parallel content run hit an empty tracing-counter assertion that passed in
isolation and in the serial suite. Existing canonical replay digests for all
four scaling/source-repair combinations remain unchanged with this mode off.
Strict workspace Clippy also passed.
