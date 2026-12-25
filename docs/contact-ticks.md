# Following a car collision one tick at a time

The extra contact samples at high rates mostly reflect the smaller timestep.
The damaging exchanges depend on which wheel wins a strict momentum
comparison at each sample. In one extreme crash, changing one wheel speed
by about 0.002 across that boundary changed the remaining damage by 42,491
with exactly the same number of contact ticks.

## Dr Monstaa and Masheen at 120 Hz

Start [case 1122](impact-rates.md) 980 cm apart on flat ground with neutral
controls and forward channels +160 and −120. The first collision deals 6,238
combined damage. Count that query as tick zero. Velocities below are forward
wheel channels in authored units. Wheel indices start at zero.

| Tick | Time (ms) | Z gap (cm) | Overlapping wheel pairs | X/Z transfers | Damage this tick |
| --- | ---: | ---: | ---: | ---: | ---: |
| 10 | 83.3 | 348.87 | 3 | 0 | 0 |
| 11 | 91.7 | 333.00 | 3 | 0 | 0 |
| 12 | 100.0 | 316.47 | 3 | 1 | 1,043 |
| 13 | 108.3 | 314.06 | 3 | 2 | 4,829 |
| 14 | 116.7 | 295.26 | 3 | 3 | 4,890 |
| 15 | 125.0 | 250.77 | 11 | 6 | 11,648 |
| 20 | 166.7 | 61.01 | 16 | 8 | 12,423 |

At tick 12 Masheen wheel 3 hits Dr Monstaa wheel 1. Its Z channel jumps
from −72.86 to +136.77. Grip reduces it to +133.21 before the next query.
At tick 13, Masheen wheel 3 meets Dr Monstaa wheel 0, moving at −198.81.
The solver compares absolute speed times the car's moment on each axis.

| Query | Masheen wheel 3 × 3 | Dr Monstaa wheel 0 × 2 | Z exchange |
| --- | ---: | ---: | --- |
| 120 Hz, 108.3 ms | 133.21 × 3 = 399.63 | 198.81 × 2 = 397.62 | Yes |
| 60 Hz, 116.7 ms | 126.24 × 3 = 378.72 | 197.56 × 2 = 395.12 | No |

The 60 Hz branch starts from the same post-hit snapshot and has its own
intervening trajectory. Both pairs are inside the radius. The 120 Hz
exchange adds 300 to Masheen's wheel and pushes the other wheel to +67.61.
The next pair immediately uses +433.21 against wheel 1. Masheen's wheel
reaches +733.21. Both exchanges use the original Java coefficients.

### What drive does next

| Stage at tick 13 | Masheen Z channels | Mean |
| --- | --- | ---: |
| After collision | −117, −117, −109.41, 733.21 | 97.45 |
| After clamp | −103, −103, −103, 297 | −3.00 |
| After grip | −106.96, −106.96, −106.96, 293.04 | −6.96 |

The clamp uses the truncated mean of 97 and bounds each wheel to 97 ± 200.
It changes the mean. Translation uses the clamped mean before grip, so
Dr Monstaa at +108.05 gains ground on Masheen at −3.00. The gap falls by
18.8 cm in one tick. At tick 14 the faster wheel still passes the momentum
test and more pairs exchange speed.

### Replaying just the comparison

Restore tick 13 immediately before collision. Keep pose, history, other
wheel speeds, damage mesh and random stream fixed. The cutoff on Masheen
wheel 3 is 132.540756. The following totals include ticks 13 through 23.

| Wheel 3 Z | First pair damage | Contact ticks | Remaining damage |
| --- | ---: | ---: | ---: |
| 132.539749 | 0 | 11 | 0 |
| 132.541763 | 2,283 | 11 | 42,491 |
| 133.210068 (original) | 2,283 | 11 | 58,068 |

In a separate replay, suppress only tick 13's discrete transfers, keeping
detection and ongoing lift. Damage after entry over the full 200 ms falls
from 61,674 to 3,606, with 19 occupied ticks in both runs. Skipping tick 14
instead raises damage to 80,954. Earlier lateral transfers matter too.
Tick 8 deals zero damage, yet skipping its exchanges drops follow-up damage
to 4,228. Each intervention changes later wheel states and random draws.

## Across the encounter grid

Restore the same 120 Hz post-impact state for each of 1,913 starts that
made contact. Run each branch for 200 ms. Occupancy counts queries with
at least one eligible overlap including entry. Estimated exposure is that
count divided by tick rate. This is sampled time within the window, not a
measurement of continuous overlap or time to final separation. All other
counts and damage exclude the first collision. Values are means.

| Hz | Occupied ticks | Exposure (ms) | Damaging ticks | Axis transfers | Follow-up damage |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 | 4.50 | 149.9 | 0.75 | 1.18 | 908 |
| 60 | 8.53 | 142.2 | 0.89 | 1.36 | 1,035 |
| 90 | 12.63 | 140.4 | 0.94 | 1.47 | 1,081 |
| 120 | 16.64 | 138.7 | 0.99 | 1.56 | 1,146 |
| 180 | 24.74 | 137.4 | 1.03 | 1.71 | 1,340 |
| 240 | 32.77 | 136.6 | 1.04 | 1.72 | 1,307 |

Of these 1,913 starts, 1,666 have the same number of damaging follow-up
ticks at 60 and 240 Hz, 208 have more at 240 Hz, and 39 have fewer.
Allowing entry to occur naturally at each rate gives similar mean occupied
counts of 8.55, 16.64 and 32.98 at 60, 120 and 240 Hz.

When drive, detection and ongoing lift all run at 240 Hz, allowing discrete
transfers at 60, 120 and 240 Hz yields mean damage of 937, 1,151 and 1,307.
Case 1122 yields 3,684, 50,265 and 87,440. This diagnostic separates
opportunities to exchange momentum from the frequency of movement updates.

At 120 Hz disabling only the horizontal wheel clamp reduces mean follow-up
damage to 998. Disabling only horizontal grip reduces it to 766. Case 1122
falls to 3,327 and 2,522 respectively. These interventions change driving
behavior and are diagnostic only. The single-case threshold result does
not establish how many other crashes follow that same sequence.

## Reproduce

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib contact_ticks:: -- --include-ignored --nocapture --test-threads=1
```

NATURAL uses each rate's own entry. TICKS restores the common entry.
FIXED keeps 240 Hz movement and varies transfer opportunities. Columns
after case, rate and mode are occupied ticks, separate runs of contact,
ticks with transfers, ticks with damage, axis transfers and damage.
PASS gives tick-level totals. WHEEL includes directed IDs, wheel indices,
distance, radius, before and after XYZ, axis flags and damage. DRIVE shows
Z channels at entry, after the clamp (free), after grip (collision) and
after reconstruction. SKIP omits the indicated transfer pass. BOUNDARY
and REMAINDER show the single-wheel perturbations.

## Does preserving the wheel mean help?

The **Project** diagnostic keeps Java's bounds of ±200 around the truncated
mean and retains the incoming sum of the four velocities on each horizontal
axis. It minimizes the sum of squared changes by finding a common offset
before clipping. **Rescale** keeps the same sum and bounds by shrinking
all deviations from the true mean in proportion. Both leave already valid
channels alone. The test implementation uses a numerical search for the
projection. Its runtime cost has not been qualified for gameplay.

### Change one drive pass in case 1122

At tick 12 the original clamp clips Dr Monstaa wheel 1 from −250.52 to
−238.00. Project also distributes the correction over the three other
wheels. After grip, wheel 0 is at −202.985 instead of −198.811. On tick 13
the comparison changes from 399.63 > 397.62 to 399.63 < 405.97. Masheen
never receives the two linked exchanges on that pass.

| Only altered drive pass | Method | Gap after drive (cm) | Damage next tick | Follow-up damage over 200 ms |
| --- | --- | ---: | ---: | ---: |
| 12 | Original | 314.06 | 4,829 | 61,674 |
| 12 | Project | 314.60 | 0 | 3,606 |
| 12 | Rescale | 314.60 | 4,829 | 35,006 |
| 13 | Original | 295.26 | 4,890 | 61,674 |
| 13 | Project | 312.52 | 3,089 | 14,613 |
| 13 | No clamp | 313.07 | 5,013 | 65,781 |

Changing only tick 13 leaves the two exchanges intact. Masheen's projected
channels are 28.40, 28.40, 35.99 and 297, preserving +97.45 instead of
reversing to −3. The two tick-12 branches show why matching a car's average
speed alone cannot guarantee similar damage. The individual channels
determine eligibility on the next pass.

### Natural entry and one second of damage

The [same grid of 1,920 starts](repeated-impacts.md#measurements) uses
the selected clamp throughout. Rebound is median longitudinal gap speed
around 150–200 ms. Compare methods within each row.

| Hz | Original maximum | Project maximum | Original rebound (m/s) | Project rebound (m/s) | Case 1122 original / Project |
| --- | ---: | ---: | ---: | ---: | ---: |
| 21 | 60,894 | 67,579 | 5.98 | 5.67 | 10,603 / 16,297 |
| 60 | 100,580 | 36,537 | 1.73 | 2.52 | 68,866 / 11,184 |
| 90 | 139,834 | 27,057 | 1.17 | 1.71 | 88,497 / 11,452 |
| 120 | 127,686 | 22,872 | 1.12 | 1.85 | 67,912 / 11,429 |
| 144 | 106,202 | 35,849 | 0.49 | 1.60 | 66,866 / 11,433 |
| 240 | 78,589 | 32,372 | 0.31 | 1.43 | 48,450 / 11,501 |

At 120 Hz Project reduces median damage from 2,501.5 to 2,416 and P99
from 19,919 to 11,655. The fixture-checked source values are 2,658 and
14,993. The 90th percentile of absolute damage error per start increases
from 1,533 to 1,684. Rebound remains below the source 4.98 m/s.
Rescale reaches a maximum of 122,298 at 144 Hz. Removing the clamp reaches
165,419 at 240 Hz.

In disposable builds applying each method throughout the [32 seven-car
starts](repeated-impacts.md#seven-car-race-openings), the 120 Hz one-minute
elimination totals out of 224 were 72 original, 61 Project and 79 Rescale.
At 21 Hz they were 48, 47 and 54. Opening losses at four seconds rose from
27 to 34 with Project at 21 Hz. These race results include changes to driving
outside car contact. The workspace retains only test diagnostics.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_clamp_forks report_wheel_clamps --ignored --nocapture
```

CLAMP shows the single modified drive tick, method, mean Z channels after
limiting, subsequent gap, next hit damage, total follow-up axis transfers
and follow-up damage. LIMIT shows both cars in slot order. The grid uses
RESULT and PAIRED as in the repeated-impact study.

## Repeated clamping and consistency across rates

Feed Masheen's rounded post-hit Z channels `[-117, -117, -109.41, 733.21]`
back through the limiter alone. The mean starts at +97.45. Each pass recomputes
the ±200 bounds around the truncated mean. Clipping one fast wheel reverses
the mean on the first pass, then the bounds move again on the next pass.
With no further impulses the means are −3, −28, −34.25, −35.75, −36,
−36.25 and −36.25. More drive ticks can therefore change the motion between
hits even when the elapsed time is the same.

Two controls separate the initial reversal from later drift. KeepFirst clips
once and projects around the resulting mean (−3). Settle repeats the original
clip to convergence within one tick (−36.25). Project and Rescale both keep
the incoming mean (+97.45).

For each of the 1,920 moving starts, take the highest minus lowest combined
collision damage over one second across 60, 90, 120, 144, 180 and 240 Hz.
The table summarizes those **within-start ranges**. Rebound uses the change
in longitudinal gap from 150 to 200 ms after first contact, interpolating
positions at both endpoints. Of 1,913 starts with contact at every rate,
flips counts cases where the gap grew at some rates and held or shrank at others.

| Method | Median damage range | P90 | P99 | Largest | P90 rebound range (m/s) | Flips |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Original | 162 | 1,530 | 39,999 | 128,841 | 27.03 | 377 |
| KeepFirst | 154 | 1,425 | 31,680 | 90,831 | 23.24 | 361 |
| Settle | 163 | 1,605 | 20,208 | 89,680 | 28.37 | 349 |
| Project | 156.5 | 1,418 | 7,477 | 42,025 | 23.77 | 340 |
| Rescale | 147 | 1,532 | 4,777 | 113,327 | 23.22 | 358 |

Keeping the first reversal still leaves large differences. Project reduces
the worst range most, though case 1122 reaches 51,735 damage at 180 Hz
versus 11,184–11,501 at the other five rates. This run includes each rate's
own approach to contact. The earlier fork started from a shared state.

Adding 21, 30 and 45 Hz changes the tradeoff. Project lowers P99 damage
range from 50,659 to 16,112, while the median rises from 593.5 to 622
and P90 rebound range rises from 47.92 to 49.90 m/s. The limiter explains
part of the sensitivity. These experiments leave gameplay unchanged.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- repeated_clamps_of report_clamp_consistency --include-ignored --nocapture
```

## Motion and handling with the mean preserved

Run the same grid with neutral controls. This comparison includes only
starts that actually made contact (1,913 of 1,920 at 120 Hz). Damage is
combined car collision damage over the first second from launch. Gap speed
measures motion along the initial Z axis from 150 to 200 ms after contact.
It can turn negative when cars pass through each other. Distance uses both
horizontal axes at 500 ms. Peak angles measure the largest absolute departure
of either car from its initial orientation during that half second, wrapped to
180 degrees. They measure orientation change, not accumulated turns. Rise
uses the higher lift of the two cars relative to their own entry heights.

| 120 Hz | Original median | Project median | Original P99 | Project P99 |
| --- | ---: | ---: | ---: | ---: |
| Damage | 2,508 | 2,418 | 19,919 | 11,655 |
| Gap speed (m/s) | 1.00 | 1.75 | 81.50 | 58.72 |
| Horizontal distance (m) | 5.62 | 5.56 | 40.29 | 30.97 |
| Rise (cm) | 44.5 | 39.4 | 372.5 | 293.0 |
| Yaw (degrees) | 53.5 | 53.5 | 179.6 | 179.9 |
| Roll (degrees) | 3.1 | 3.4 | 13.0 | 12.6 |
| Pitch (degrees) | 7.5 | 6.9 | 12.6 | 12.6 |

Project still loses rebound with increasing rate. Median gap speed goes from
2.33 m/s at 60 Hz to 1.28 at 240 Hz, compared with 1.62 to 0.18 originally.
The source reference gives 4.98 m/s over its nearest three-to-four-update
window. At 21 Hz P99 damage rises from 13,484 to 17,644. For rates without
a sample at 500 ms the pose measurements use the final sample before it.

Tornado Shark's snapshots matched every tick during two ten-second flat
runs (accelerating with a right turn, and sustained left plus handbrake
after two seconds) at 21, 30, 60, 90, 120, 144, 180 and 240 Hz. From a shared
stage 26 takeoff the pitch at one second, time to landing and forward travel
matched at those rates. The straight wall fixture also gave identical peak
damage and final Z at 20, 21, 30, 59, 60, 120, 144 and 240 Hz. These checks
cover scripted inputs and leave subjective handling untested.

### Why 180 Hz stands out

With Project, case 1122 deals 11,486 at 179 Hz, 51,735 at 180 Hz and
11,185 at 181 Hz. Both 180 and 181 start contact on simulation tick 14
and reach 8,811 damage three ticks later. On contact tick 15 at 180 Hz
a lateral transfer occurs just inside the radius (228.35 vs 228.97 cm).
At 181 Hz the first such exchange after tick 3 waits until tick 16.

On contact tick 35 Masheen wheel 3 has a Z channel of −116 at both rates.
Its weighted speed is 348. Dr Monstaa wheel 1 is at −175.58 at 180 Hz
(weighted speed 351.16) and −173 at 181 Hz (346). The pair exchanges
Z velocity only at 181 Hz. At 180 Hz a different pair, wheels 2 and 2,
exchanges instead. By tick 38 eight pairs overlap and five axis transfers
deal 9,702 damage in that tick alone. At 500 ms the 180 Hz cars are
28.65 m apart with Project versus 6.32 m with the original clamp.

Restore each rate's own tick 35 snapshot. Vary only Dr Monstaa wheel 1 Z
across the strict threshold. Totals include damage before the fork.

| Rate | −174.001 | −173.999 |
| --- | ---: | ---: |
| 180 Hz | 36,920 | 63,321 |
| 181 Hz | 57,455 | 11,185 |

The same exchange can worsen or mitigate the outcome depending on the
other wheels. Suppressing all discrete transfers on tick 35 at 180 Hz
while retaining sustained lift increases total damage to 68,158. The
clamp cannot smooth a discontinuous decision made earlier in collision.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_clamp_motion report_clamp_driving report_clamp_spike --ignored --nocapture
```

MOTION gives rate (0 for source), method, contact count, metric, median,
P90 and P99. ROAD counts unequal snapshots. HIT gives rate, relative tick,
Z gap, pair count, transfer count, damage and cumulative damage. THRESHOLD
and OMIT show the full one-second damage after each intervention.

## Softening the wheel momentum cutoff

Keep the mean-preserving clamp throughout. On each axis, let A and B be
the absolute wheel speeds multiplied by their respective car moments.
The one-sided trial keeps Java's A > B test and multiplies the capped
push, reverse push and associated reverse lift by

```text
min(1, (A − B) / (width × A))
```

At 15% width the shove reaches full strength when B is at most 85% of A.
Damage uses the resulting forces. Sustained contact lift is unchanged.
A second version keeps the original entry response and applies the ramp
only while the car pair remains in contact. A centered version gives half
strength at a moving tie and ramps linearly with (A − B) / max(A, B)
from zero at −width to full at +width. Stationary pairs get no transfer.
The widths are experimental. None depends on tick duration. The impulses
vary continuously near a moving tie, but eligibility, spark random draws,
contact geometry and deformation thresholds still introduce discrete changes.

### Isolated cutoff and moving approach

Start with the same two tick 35 snapshots used above and enable the 15%
one-sided ramp from that tick onward. The damage difference across the
0.002 speed change falls from 26,401 to 5 at 180 Hz and from 46,270 to
27 at 181 Hz. Both runs retain the same damage before the fork.

With the rule active from launch, case 1122 deals 10,437 at each of 179,
180 and 181 Hz. Across every integer rate from 150 through 210 Hz its
maximum falls from 64,602 to 10,711. Width matters. A 5% ramp raises
the maximum to 127,669 and a 30% ramp reaches 47,108.

### Across all 1,920 starts

Damage and longitudinal gap speed are medians at 120 Hz. The damage
ranges compare each start across 60, 90, 120, 144, 180 and 240 Hz. Unlike
the motion-only table, damage here includes starts without contact.

| Rule with Project | Damage | Gap speed (m/s) | Median range | P99 range | Worst range |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original cutoff | 2,416 | +1.75 | 156.5 | 7,477 | 42,025 |
| 5% | 2,023.5 | −0.45 | 452 | 10,134 | 111,399 |
| 15% | 1,898.5 | −1.71 | 360 | 3,975 | 45,978 |
| 15% after entry | 1,936 | −1.70 | 366.5 | 5,011 | 53,292 |
| 30% after entry | 1,749.5 | −2.17 | 251.5 | 5,232 | 46,329 |
| 100% after entry | 1,410.5 | −4.11 | 146 | 3,506 | 6,011 |
| Centered 5% | 2,094.5 | −1.42 | 414.5 | 11,456 | 76,063 |
| Centered 15% | 1,874.5 | −1.77 | 282 | 7,691 | 77,537 |

The signed Z speed can mislead when cars cross. At 120 Hz the median
horizontal center distance after 500 ms also falls, from 5.56 m to 4.37 m
with the 15% ramp and 4.40 m with entry preserved. Peak yaw falls from
53.5° to 47.6° and 49.5° respectively. Even with the first impact intact,
later exchanges contribute substantially to ordinary separation. The
clamp alone remains the better candidate for playtesting.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_momentum_ report_centered_ramps report_clamp_spike --ignored --nocapture
```

RAMP gives method, rate, median damage, P99, maximum, median gap speed,
case 1122 damage and total damage. A trailing true selects follow-up only.
NEAR gives width, follow-up flag, damage at 179–181 Hz, median, P90 and
maximum over 150–210 Hz. SOFT gives rate, perturbed speed, width and total
damage from the shared-state experiment.

## Seven-car pileups with original damage

Use stage 1, seed 0 and the [two mixed grid orders](impact-rates.md#combat-tuning-in-mixed-races).
The first driver holds throttle. All measurements below sum car-contact
damage across the pack, excluding terrain damage. Tick numbers start at zero.
Both the original and experimental clamps use the original Java impulse and
damage rules here.

### Same state, same elapsed time

Save the 240 Hz race using the mean-preserving clamp immediately before
ticks 285 and 327 respectively. Restore each snapshot at both rates, holding
the preceding controls fixed and advancing only collision and drive. Each
row starts with the same state at both rates. The clamp named in the row
applies from the snapshot onward. Each cell gives 120 Hz / 240 Hz damage.

| First car | Wheel clamp | First query | After 8.33 ms | After 100 ms |
| --- | --- | ---: | ---: | ---: |
| Dr Monstaa | Original | 13,604 / 13,604 | 13,604 / 38,377 | 44,160 / 40,948 |
| Dr Monstaa | Mean-preserving | 13,604 / 13,604 | 13,604 / 55,536 | 58,764 / 74,107 |
| Tornado Shark | Original | 14,611 / 14,611 | 14,611 / 54,140 | 217,663 / 98,784 |
| Tornado Shark | Mean-preserving | 14,611 / 14,611 | 14,611 / 46,564 | 248,224 / 88,678 |

The extra query at 4.17 ms adds a full-strength exchange. The later order
can reverse. These are deliberately selected severe crashes, so the ratios
are unsuitable as global damage multipliers.

### What allows the second hit

With Dr Monstaa first, Masheen's wheel 0 leaves tick 285's collisions with
Z velocity −1,947.59. The experimental clamp moves it to −726 and grip to
−723.90. At tick 286 the exchanges against Tornado Shark take it to
−1,701.21. The four successive exchanges against Radical One each subtract
another 300, ending at −2,901.21 before drive. Grip slightly slowed this
wheel. The collision loop supplied the acceleration.

The closest Masheen and Radical One probes are 982 cm apart, inside a
1,533 cm radius. The radius uses squared relative speed, so fast separation
expands it too. An old dominance decision survives outside the broad phase.
Every damaging pair on this tick has both positive center and wheel relative
velocity projected onto the line between car centers.

Restore each pre-tick snapshot separately and change one condition for that
tick. These rows include the effect on later exchanges within the same tick.

| Intervention | Dr Monstaa first, tick 286 | Tornado Shark first, tick 328 |
| --- | ---: | ---: |
| Original response | 41,932 | 31,953 |
| Compute reach from tick-entry velocities | 41,476 | 39,376 |
| Clear dominance outside broad phase | 0 | 32,211 |
| Suppress shoves when both separation tests are positive | 0 | 17,555 |
| Omit speed term when centers separate | 0 | 11,286 |
| Use per-step travel in the speed term | 0 | 1,692 |

The first spike depends on stale dominance. The second also involves nearby
cars. A successful one-tick intervention can change later trajectories for
the worse. For example, clearing dominance in both complete four-second
starts with the experimental clamp reduces 240 Hz damage from 303,664 to
120,570 but raises 120 Hz damage from 135,689 to 170,198. The experiments
leave gameplay defaults unchanged.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- pileup --include-ignored --nocapture
```

WINDOW prints first query, 8.33 ms and 100 ms totals at each rate. BRANCH
reports one restored tick. START reports four-second damage and eliminations
from the grid. H records individual wheel contacts and V records velocity
channels and positions at each drive phase. The first boolean selects
Dr Monstaa first when true and Tornado Shark first when false.

## Feedback in the push equations

Let a and b be the attacking and receiving wheel speeds on one horizontal
axis. Let p and r be the attacker's push and reverse push coefficients.
An eligible exchange uses both incoming values before writing either result.

```text
a' = a − clamp(r b, −300, 300)
b' = b + clamp(p a, −300, 300)
```

Below both caps, expanding the squares gives

```text
p a'² + r b'² = (1 + p r) (p a² + r b²)
```

This weighted speed measure is a diagnostic. It is distinct from physical
kinetic energy and from the game's moment-weighted dominance comparison.
For Masheen, p = r = 2. The sum of squared speeds increases fivefold in
an uncapped exchange. For example, against Dr Monstaa, (100, −50) becomes
(200, 150), then (−100, 450) with the cap. The attacker now loses the
momentum comparison. An isolated pair can stop in spite of amplification.

The caps limit each increment. For a fixed attacker the exchange also has
a nondecreasing measure through saturation. Let F_c(x) be the integral from
0 to x of clamp(c t, −300, 300). It is convex. The gradient of
F_p(a) + F_r(b) is (push, reverse), perpendicular to the actual change
(−reverse, push). The convex tangent bound therefore gives a change of
at least zero. This applies to each accepted exchange, with other wheels
unchanged. It does not imply indefinite growth. Drive, switches of attacker
and loss of contact are outside the argument.

### Fixed poses versus running the race

In the natural 120 Hz run of case 1122, restore the start of tick 30 and
repeat collision queries without drive. Test every initially transferring
pair separately from the same snapshot, then enable all pairs. Isolated
pairs stop within two passes. Together they still transfer at the 32-pass
diagnostic limit, accumulating 256 axis transfers. Peak absolute horizontal
wheel speed at pass boundaries grows from 467 to 34,917. The normal tick
ends its collision pass at 1,281 and enters the next query at 464 after
drive. The frozen replay demonstrates the mechanism under controlled
conditions. It does not predict the speed reached in a race.

### Read velocities once per directed car-pair pass

The original loop reads current speeds for both eligibility and impulse.
Test reading either or both from the start of that directed pass instead.
Every accepted impulse still updates the live wheel channels. These
experiments also affect the initial impact if multiple wheel pairs qualify.

| Inputs read at entry | 120 Hz median damage | 120 Hz maximum | 120 Hz median gap speed (m/s) | P99 damage range, 60–240 Hz |
| --- | ---: | ---: | ---: | ---: |
| Neither | 2,501.5 | 127,686 | 1.00 | 39,999 |
| Eligibility | 4,376.5 | 295,489 | −1.85 | 212,288 |
| Impulse | 2,680.5 | 23,920 | 3.72 | 10,222 |
| Both | 2,886 | 99,027 | 3.59 | 22,948 |

Reading just the impulse at entry improves the extreme range across the
1,920 two-car starts, but raises the 90th percentile range from 1,530 to
1,957. The maximum at 180 Hz rises from 86,156 to 92,437. Median travel
in the 36 slow pushes at 120 Hz increases from 5.59 to 6.23 m.

The [mixed starting grids](impact-rates.md#combat-tuning-in-mixed-races)
rule out adopting this change on the strength of the two-car tests. Across
32 starts per rate, reading the impulse at entry changes four-second
eliminations from 12 to 12 at 21 Hz, 12 to 24 at 60 Hz, 48 to 116 at
120 Hz and 36 to 92 at 240 Hz. These counts cover all causes. Earlier
exchanges can reduce an impulse as well as amplify it. Reusing an entry
speed for several different wheel contacts also repeats its full shove.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_feedback_ --ignored --nocapture
```

LOOP gives case, rate, tick, incoming and outgoing peak, actual damage,
longest isolated run and largest isolated peak, then all-pair passes, axis
transfers, damage and peak. The rate grid uses live, gate, force and both
for the four rows above. FPUSH reports policy, rate, throttle, speed, shove
ticks, damage and target travel. RACE and LOSS use the mixed-grid format.
