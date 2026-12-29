# Separating car-contact transfers

## Current response (race agreement v116)

Java chooses a dominant car using power, speed and mass. Its per-axis
wheel checks then compare absolute momentum without power. Two Tornado
Sharks approaching head-on at equal speed can receive no shove. In the
original Java collision and drive methods with the first car at speed 120
and power 98, a second car at speed 130 passed through at power 90 and
rebounded at power 91. The Java example below also shows a shove reversing
an already separating pair.

With `java_bug_fixes` enabled, the port keeps the stable player ID tie-break
and runs the original wheel exchanges in order. After each directed pass
with contact, it compares mean wheel velocity along the horizontal line
between car origins before and after the exchange. Positive closing speed
means the cars are approaching. The correction limits the final closing
speed to the smaller of the incoming speed and the available gap divided
by the step duration. This lets cars continue toward each other within
the speed-dependent probe radius. Stopping them immediately at that outer
radius reduced median sustained push distance from 5.59 m to 0.73 m.

Each car contributes half its front wheel track to the minimum center
distance. Vertical separation reduces the required horizontal clearance.
Existing overlap recovers over at least one authored update. The correction
uses inverse mass and the original 300-unit per-axis caps. It adds the same
velocity change to each wheel of a car, preserving wheel differences, lift,
damage, impact load and random draws from the exchange. Following drive
and later contacts can still change those outcomes.

This is a velocity constraint on detected contacts. Coincident horizontal
centers have no preferred direction, so the correction skips those pairs.
It also skips pairs already separated vertically by the combined radii.
The impulse caps, later collisions and subsequent drive step can still
allow overlap. The rule does not enforce separation of the rendered meshes.

### Measurements

A temporary simulation trace used the first minute of seven-car races
with six bots and one held throttle. Stages 1, 3, 6, 10, 15, 21, 22 and
26 each ran four rosters at 60, 120 and 240 Hz. For zero-based stage index
`i`, roster `r` and grid slot `j`, the model index was
`(2*i + r + 5*j) % 16` and the seed was `10*stage + r`.

Within each continuous encounter under 6 m, the trace flagged upright
cars whose origins came within 1 m and whose relative horizontal position
changed direction by at least 120 degrees between the 3 m approach and
exit samples within one second. This measures likely crossings. A visual
mesh overlap can occur without meeting these criteria.

| Rate | v115 flags | v116 flags |
| --- | ---: | ---: |
| 60 Hz | 15 | 0 |
| 120 Hz | 7 | 0 |
| 240 Hz | 12 | 0 |

At 120 Hz, 1,913 of the 1,920 controlled starts in `impact_analysis::encounters`
made contact in each build. The push comparison uses the 36 held-throttle
cases in `visit_pushes`. The median gap speed measures longitudinal
separation from 150 to 200 ms after first contact.

| Measurement | v115 | v116 |
| --- | ---: | ---: |
| Median combined collision damage | 2,417 | 2,401 |
| Median gap speed (m/s) | 1.00 | 0.68 |
| Median peak rise (cm) | 44.50 | 45.28 |
| P99 peak rise (cm) | 372.51 | 488.68 |
| Median pushed distance (m) | 5.59 | 5.61 |
| Median combined damage during pushes | 1,038.5 | 826.5 |

The upper tail of launch height increased. These results cover scripted
simulation runs and leave the feel of extreme launches for playtesting.

## Retired playtest

The per-wheel approach check is now confined to simulation unit tests.
The game and Java reference still allow transfers between separating cars.

The prototype reuses the approach rule from `41a98e7` described below.
Positive opening speed along the car center line suppresses that wheel
pair's transfer and associated damage. Zero keeps Java's behavior. Reversing
direction can produce a hit on the very next evaluation.

See the [Dr Monstaa impact traces](dr-monstaa-impacts.md) for a wheel-by-wheel
comparison of opening transfers and repeated closing impacts.

### Controlled approaches

The diagnostic evaluates both policies internally.

```sh
cargo test --locked -p nfm-sim --lib report_approach_guard -- --ignored --nocapture
```

Each `APPROACH` row lists car slot, scenario, starting gap in cm, Hz (0 for
the fixture-checked Rust source step), guard enabled, contact observed,
combined car-contact damage and the portion from opening wheel pairs.
The source comparison uses 21 original steps. Other rates run one second.
These are neutral collision and drive passes without race destruction or AI.

Five attacking cars start 900, 940, 980 or 1020 cm behind Tornado Shark.
Both face forward. The attacker travels at 120 and the target reverses at
45 (centered or offset by 140 cm) or travels forward at 45 (rear-end).
All 60 cases made contact. Totals exclude the five separate overlap controls.

| Timing | Original response | With guard | Original damage on opening pairs |
| --- | ---: | ---: | ---: |
| Source | 209,241 | 93,251 | 72,940 |
| 21 Hz | 252,760 | 93,242 | 105,900 |
| 60 Hz | 233,642 | 107,954 | 100,914 |
| 120 Hz | 285,643 | 99,242 | 109,580 |
| 240 Hz | 559,497 | 94,251 | 277,626 |

The guard reduces variation across rates but also removes substantial source
damage. At 120 Hz, 40 of 60 totals stay unchanged. Masheen accounts for
183,898 of the 186,401 reduction. The guard also changes subsequent motion
and random draws, so its total effect can exceed the damage directly skipped.
These selected encounters do not estimate how frequently this happens in races.

## Archived investigation

The following results and version numbers describe the earlier
`java_bug_fixes` experiment, withdrawn from ordinary builds.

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
