# Does the speed bonus scale with tick duration?

Keep the source formula for admitting a first impact. Replacing its entire
speed term with distance traveled per tick changes which glancing impacts count.
The tests below do not establish why the Java authors chose this formula.

## Units and geometry

Let `v` be the horizontal relative speed of the mean wheel channels in
centimetres per source update, `C` the sum of both cars' collision multipliers,
and `f` the configured ticks per second. The port stores the speed in these
units at every tick rate, as described in [the physics model](physics-model.md).
The following conversions give the same travel in cm at constant speed.

```text
T = 53 / 1100 seconds
h = (1 / f) / T
travel = v h = (v / T) / f
```

Writing speed in cm/s removes the source clock from the travel calculation.
It cannot tell us what collision reach to preserve. The source threshold is
`R² = C (28000 + floor(v²))`. In seconds its speed term uses a fixed time
scale T. Replacing T with the current tick interval is a gameplay assumption.

For a straight constant-speed pass with equal heights and no rotation, the
nearest sample lies at most half a step from closest approach. With lateral
offset b, the worst nearest squared distance is `b² + (v h / 2)²`. This assumes
the pass spans both sides of closest approach and ignores dominance, broad
phase and integer narrowing. Keeping Java's guaranteed lateral reach for that
one probe pair gives `R²(h) = R²(1) + v² (h² − 1) / 4`. It preserves one
geometric boundary, not the order, frequency or strength of transfers.

For example, take C = 1, v = 200 and b = 220 cm. Even the worst source phase
has a sample within 242 cm of the other probe, inside the 261 cm radius.
Scaling the whole speed term gives only 171 cm at 120 Hz. Even a sample
exactly at closest approach cannot hit. A segment sweep at the static
167 cm radius also misses. This is lost lateral reach, independent of
how accurately the crossing is sampled.

## Controlled comparisons

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib car_contact_tests::repeated::envelopes -- --include-ignored --nocapture
```

These test-only alternatives leave dominance, transfer order, impulse
strength and damage intact. All comparisons use the fixture-checked Rust
source step as the reference. The new cases were not run in a Java process.

- **Travel** replaces v² with (v h)² before integer narrowing.
- **Coverage** preserves the worst-phase straight-pass boundary derived above.
- **Sweep** checks closest approach on the relative line segment between
  consecutive reconstructed 3D wheel positions at the static radius. It fills
  crossings missed by both endpoints without counting departure as another
  crossing. It retains the current dominance check and resolves at the
  sampled pose. This is a two-car diagnostic, not a time-of-impact solver.
- **Closing** drops the speed bonus while centers are opening. It does not
  suppress exchanges inside the static radius.
- **Cap** is the existing [first-contact cap](repeated-impacts.md). It cannot
  change initial contact in these isolated encounters.

The glancing grid has 1,224 passes per policy and rate. Six matchups use
90, 160 or 240 against −80, 17 offsets from 280 through 600 cm and four
starting gaps. The reference reports contact in 559 passes. Each cell gives
missed reference contacts / additional contacts over about one second.
These deliberately wide passes do not represent the frequency of misses in races.

| Rule | 21 Hz | 60 Hz | 120 Hz | 240 Hz |
| --- | ---: | ---: | ---: | ---: |
| Regular or cap | 2 / 3 | 3 / 7 | 1 / 12 | 1 / 14 |
| Travel | 2 / 2 | 267 / 0 | 339 / 0 | 355 / 0 |
| Coverage | 2 / 3 | 23 / 3 | 30 / 6 | 33 / 8 |
| Sweep | 355 / 0 | 355 / 0 | 355 / 0 | 355 / 0 |
| Closing | 82 / 1 | 10 / 3 | 5 / 6 | 5 / 11 |

On the separate [1,920 closer approaches](repeated-impacts.md) all 120 Hz
variants hit all 1,891 source contacts and another 22. Median rebound is
the target's forward speed minus the attacker's over roughly 150–200 ms
after first contact. A negative value means the attacker gains ground.

| Rule at 120 Hz | Median combined damage | P99 | Maximum | Median rebound (m/s) |
| --- | ---: | ---: | ---: | ---: |
| Source step | 2,658 | 14,993 | 47,323 | 4.98 |
| Regular | 2,501.5 | 19,919 | 127,686 | 1.12 |
| Travel | 2,473.5 | 19,842 | 40,098 | −1.34 |
| Coverage | 2,508 | 22,163 | 119,693 | 0.57 |
| Sweep | 2,489.5 | 18,870 | 39,811 | −0.70 |
| Closing | 2,498.5 | 19,813 | 85,685 | 1.01 |
| Cap | 2,508 | 21,720 | 59,280 | 0.98 |

The smaller maxima under Travel and Sweep come with missed glancing hits
and weaker forward rebound. No candidate consistently improves entry,
damage tails and rebound. Investigate repeated transfers separately from
first-contact detection before adopting a new default.

## Collision timestep audit

The conversion from stored velocity to elapsed travel is necessary regardless
of the simulation frequency. The Java time unit also appears implicitly in
collision reach. Treat these as separate decisions.

| Quantity | Timestep treatment | What to check |
| --- | --- | --- |
| Wheel travel, gravity, supported grip | Integrate over elapsed time | Smaller steps move less before another collision query. Grip also has less time to undo the preceding shove. |
| Unconditional lift per overlapping pair | Integrate over contact time | With fixed overlap the same elapsed time gives the same lift at 1–24 subdivisions. Changing which probes overlap still changes total lift. |
| Push, reverse push, reverse lift and deformation | Full strength for each qualifying transfer | A single encounter can qualify again after one short step. Multiplying every transfer by elapsed time would also weaken isolated hits. |
| Wheel speed clamp | Enforce the original ±200 deviation bound per drive pass | The original clamp can change mean speed. Repeated clipping after impulses or grip can therefore change the next query. |
| Dominance and transfer order | Retain the original ordered comparisons | An earlier transfer changes later comparisons within the same tick. Stale dominance can admit a distant pair on later ticks. |
| Speed bonus to reach | Original velocity term by default | Tangential speed changes lateral reach. Separating speed can keep a departing pair eligible. |

### Directional reach experiments

Both test variants keep original reach during approach. OpeningTravel uses
tick travel for the entire speed bonus when the horizontal centers separate.
RadialTravel changes only the receding component. With unit vector n from
the first center to the second and relative mean wheel velocity v of the
second car minus the first, set u = max(0, v · n). Use u = 0 at coincident
centers. Replace the original squared speed before narrowing with

```text
|v|² − u² + (u h)²
```

This preserves transverse reach and agrees with the original formula at
h = 1. Center motion is a proxy for wheel motion on a rotating car.
Neither variant changes dominance, transfer order, clamp, damage or lift.

RadialTravel reproduced all 1,224 individual glancing hit decisions of the
current simulation at each of 21, 60, 120 and 240 Hz. OpeningTravel missed
5 source contacts and added 6 at 120 Hz. Both yielded the same aggregate
shove counts and damage as the current game in the slowest twelve starts
at each rate, both coasting and under throttle.

For each of 1,920 closer starts, take the range of combined damage across
60, 90, 120, 144, 180 and 240 Hz. The speed columns show median change of
longitudinal gap over 150–200 ms after first contact in m/s.

| Rule | Median range | P99 range | Worst range | 60 Hz speed | 120 Hz speed | 240 Hz speed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Current | 162 | 39,999 | 128,841 | 1.62 | 1.00 | 0.18 |
| OpeningTravel | 158 | 27,284 | 127,147 | 1.38 | 0.92 | 0.18 |
| RadialTravel | 156.5 | 28,570 | 130,126 | 1.59 | 0.98 | 0.18 |

For the [two four-second stage 1 starts](contact-ticks.md#seven-car-pileups-with-original-damage)
at 240 Hz with the original clamp, combined collision damage fell from
148,842 to 79,685 under RadialTravel and 46,101 under OpeningTravel. At
60 Hz OpeningTravel instead raised it from 43,235 to 84,228. These starts
are stress cases. Retain the original defaults. The speed bonus explains
some extreme variation but leaves both weak high-rate rebound and repeated
slow shoves unresolved.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_directional_rates report_pileup_starts --ignored --nocapture
```
