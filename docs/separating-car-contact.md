# Separating car-contact transfers

**Archived repair proposal, withdrawn.** Java's separating-contact exchange is
preserved, including with `java_bug_fixes` enabled. The native reproduction
remains, but physical implausibility and lower casualty counts do not establish
that the mechanic should change. The guard described below is historical;
commit `41a98e7` retains it for comparison.

## Independent reproduction

Original `Mad.colide` chooses momentum transfers by absolute wheel momentum.
It does not check whether that motion is approaching the other car. In the
saved Masheen/Tornado setup, the cars overlap but initially move apart:

| Observation | Masheen | Tornado |
| --- | ---: | ---: |
| Initial forward channels | −120 | +45 |
| Mean channels after one original Java call | −7.5 | −195 |
| Damage added by that call | 5,073 | 6,157 |

Relative motion changes from +165 (opening) to −187.5 (closing). This is not
merely unequal launch height at different rates: the original response pulls
the separating cars back together and damages them.
After the following original drive update, their signed forward gap changes
from +100 cm to −187 cm. The regression checks actual movement, not just stored
velocity changes, at 21/120/240 Hz.

`CarContactEpisodeRunner`'s separating mode runs the extracted, unmodified
Java collision and drive methods with original wheel geometry and body vertices.
`car_contact_separating.csv` records five car models, eight updates and both
phases: 80 new observations. The source Rust path compares motion and damage
exactly across all 370 normal/separating phase observations. Existing fixtures
were not changed to accommodate the repair.

## Repair boundary

Under `java_bug_fixes`, snapshot the incoming horizontal wheel channels at the
start of each directed collision call. For candidate pair `(j, k)`, calculate:

```
delta = other_car_origin − car_origin
opening = delta.x * (other_incoming_x[k] − incoming_x[j])
        + delta.z * (other_incoming_z[k] − incoming_z[j])
```

When `opening > 0`, that pair cannot apply a new horizontal momentum transfer,
its reverse-lift impulse or its associated impact damage. Other pairs retain
the original conditions,
coefficients, clamps and iteration order. Zero retains source behavior,
including tangential motion and coincident origins. The center line provides a
consistent whole-car outward direction even after overlapping probes cross.
This remains an arcade wheel-contact repair, not a new convex-body solver.

The check is per incoming wheel pair, not just the average vehicle velocity:
a rotating corner may approach while the centers separate. A component test
reproduces that failure in the initial mean-only candidate. Incoming channels
are frozen for one call so earlier source transfers do not change later pairs'
approach classification within the same impact.

Overlap detection, collision credit and sustained lift are retained even for
separating pairs. There is no cooldown, minimum speed, fitted force multiplier,
new timer, persistent contact geometry or new snapshot state. The source path
without bug fixes still reproduces the native defect. Agreement is v97; the wire
schema remains 144.

## Qualification

- The native separating case reproduces at 21/120/240 Hz; the repaired case
  preserves the original separating channels and adds no horizontal damage.
- The complete first closing-impact snapshots for all five original car pairs
  are identical with/without the repair, including deformation and RNG state.
- A closing corner remains active while the average centers separate.
- Separating contact retains the original lift and both cars' collision credit.
- Full one-second 21/120/240 Hz episodes agree through snapshot rollback.

The [updated exposure inventory](measurements/car-contact-exposure-v97-2026-11-14.csv)
retains the same 80 controlled episodes as the preceding investigation.
For the saved floor-supported Masheen encounter, summed two-car contact damage
was 34,193 / 91,546 / 51,989 / 51,243 at 21/60/120/240 Hz. It is now 12,092 at
all four rates, from eleven transfer branches. This is an observed consequence
of the approach rule, not its acceptance target.

In the six saved campaign openings per rate, four-second elimination totals
change from 15 to 3 at 21 Hz and 10 to 4 at 120 Hz. First-two-second losses at
21 Hz are zero; two 120 Hz cases still lose a car. These small seeded windows
include possible post-race neutral continuation and do not establish general AI
survival. The [combat-ablation data](measurements/campaign-combat-ablation-2026-11-14.csv)
retain v95, v96 and v97 observations.

The saved Mighty Eight launch remains approximately 223 cm at 21 Hz and 94 cm
at 120 Hz. Its damage remains unchanged across rates. This repair does not
resolve that separate lift/exposure question and was not chosen to improve it.

The complete simulation/content suites pass 770 tests, including 598 simulation
unit tests. Strict Clippy passes for sim/content/tools, all targets/features.
The pinned Java oracle verifies the old and new fixtures without rewriting them.
The final guard also passes eight twenty-second mixed-pack GGRS replay controls
with both compression choices. Platform/hardware qualification remains separate.

```sh
cargo run -p nfm-tools -- oracle reference/multiplayer-java
cargo test -p nfm-sim --all-features car_contact_tests -- --include-ignored
cargo test -p nfm-content --test opening_pack -- --ignored --nocapture
```
