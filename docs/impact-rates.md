# Car impacts across tick rates

The game keeps Java's wheel-by-wheel response. These comparisons isolate
changes in contact timing and the feedback between impacts and driving.

## Separating entry from follow-up contacts

See the [tick-by-tick trace](contact-ticks.md) for the wheel values, clamp,
grip and momentum comparison behind the Masheen spike.

Use the [1,920 Dr Monstaa starts](single-impact.md) with neutral input.
Compare the 1,911 starts with contact within one second at all four rates.
The first pass includes every wheel pair in that query. Follow-up damage
is the sum of both cars' collision damage after that pass and before
200 ms, excluding damage from driving. Gap is the target's Z minus the
attacker's Z at entry. All columns below are means.

| Hz | Entry gap (cm) | First damage | Follow-up damage | Total | Follow-up axis transfers |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 | 308 | 1,833 | 809 | 2,642 | 1.09 |
| 60 | 337 | 1,595 | 971 | 2,566 | 1.30 |
| 120 | 351 | 1,455 | 1,147 | 2,601 | 1.56 |
| 240 | 358 | 1,419 | 1,236 | 2,655 | 1.73 |

Finer steps catch the probes earlier. The smaller first hit and greater
follow-up damage almost cancel in the average. Individual crashes diverge.

Restore each 120 Hz post-hit snapshot, including wheel velocities, mesh
and random stream. Branch the next 200 ms at each rate. A second branch
runs only drive after the first hit. Speed is the change in longitudinal
gap from 100 to 200 ms in m/s. The last two columns give mean absolute
speed differences from the same start at 120 Hz.

| Hz | Mean follow-up damage | Maximum | With contacts | Drive alone |
| --- | ---: | ---: | ---: | ---: |
| 30 | 909 | 13,546 | 3.68 | 0.54 |
| 60 | 1,036 | 30,473 | 1.46 | 0.19 |
| 120 | 1,147 | 61,674 | 0 | 0 |
| 240 | 1,309 | 87,440 | 1.31 | 0.12 |

Case 1122 starts Dr Monstaa and Masheen 980 cm apart with no lateral
offset and forward channels +160 and −120. From the same 6,238-damage
entry the 60, 120 and 240 Hz branches add 4,474, 61,674 and 87,440
damage through 7, 48 and 67 axis transfers. Drive alone gives −34.35,
−34.18 and −34.00 m/s. Repeated contact and its feedback into movement
are the main source of divergence here. Holding entry fixed also shows
why changing the detection radius alone cannot solve the problem.

## Why retain the Java response?

A discarded prototype applied a closing-speed impulse to all four wheels
at once. It kept median forward rebound within 2.23–2.47 m/s at 21–240 Hz
in the one-second sweep. However, only one of 224 cars was eliminated in
the 120 Hz seven-car races, compared with 72 in the regular build. It
also bypassed the individual cars' push and reverse push characteristics.
The prototype has been removed.

## Reproduction

```sh
cargo test --locked -p nfm-sim --lib report_impact_rates -- --ignored --nocapture
cargo test --locked -p nfm-sim --lib report_repeated_impacts -- --ignored --nocapture
```

For the first command, join rows on the zero-based encounter index and
retain IDs present at all rates. RATE gives ID, Hz, entry tick, gap, first
damage, follow-up damage, follow-up axis count and speed. POST gives ID,
Hz, follow-up damage, axis count, speed and drive-only speed.

The second command compares one-second runs against the fixture-checked
source step. See the [paired comparisons](repeated-impacts.md#measurements).

## What changes between damaging wheel exchanges?

Each run uses the same 1,920 starts and one second of damage accounting.
A repeat requires a previous damaging exchange for the same directed wheel
pair and uninterrupted eligible overlap at every intervening query. A return
after a missed query counts as re-entry. Losing dominance can also cause a
miss. A pair's first damaging exchange can occur well after the cars first
touch. The source row uses the Rust source step checked against saved Java
fixtures. The full grid has not been run in Java.

| Rate | Repeats | Median travel (cm) | Turn (°) | Depth before / after (cm) | Approach (cm) | Velocity change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Source | 1,358 | 86.2 | 10.0 | 96.6 / 72.4 | 24.5 | 91.2 |
| 21 Hz | 1,272 | 88.6 | 10.9 | 98.9 / 76.6 | 24.0 | 93.2 |
| 30 Hz | 1,366 | 76.6 | 7.9 | 95.8 / 73.3 | 25.1 | 90.8 |
| 45 Hz | 1,387 | 60.3 | 5.2 | 89.6 / 66.2 | 20.0 | 76.7 |
| 60 Hz | 1,489 | 51.0 | 4.3 | 87.2 / 57.8 | 16.5 | 77.0 |
| 90 Hz | 1,507 | 36.8 | 3.5 | 87.9 / 57.8 | 12.9 | 64.9 |
| 120 Hz | 1,612 | 31.9 | 2.6 | 88.1 / 58.6 | 10.4 | 81.5 |
| 144 Hz | 1,754 | 31.2 | 2.3 | 87.3 / 62.4 | 10.2 | 83.5 |
| 180 Hz | 1,408 | 21.9 | 1.8 | 86.5 / 54.6 | 7.9 | 63.1 |
| 240 Hz | 1,424 | 18.8 | 1.4 | 89.6 / 56.7 | 6.3 | 75.8 |

All motion columns are independent medians. Travel measures the change
in the 3D vector between probes. Turn is the largest wrapped change of
any orientation angle on either car. Depth is the current collision radius
minus probe distance at each hit. Approach is the decrease in probe distance.
Velocity change measures the change in the relative 3D wheel velocity from
just after the previous hit to just before this one, in authored velocity
units. Other wheel exchanges and drive both contribute.

At 120 Hz, 26.8% of damage came from uninterrupted repeats and 8.4% from
re-entry, versus 18.5% and 3.2% at the source step. At 240 Hz the shares
were 22.7% and 11.4%. Even a perfect filter on repeated hits would leave
the re-entry path open. The shares describe unmodified runs. Suppressing
an exchange changes subsequent motion and damage.

### Spatial eligibility trials

Three two-car diagnostics retain Java's detection, transfer order, damage
and lift. They remember each directed pair's last horizontal transfer,
including transfers below the damage threshold. A break in eligible overlap
clears that pair's record. None changes the game build.

- **Depth** requires relative probe travel at least as large as the smaller
  of the two overlap depths.
- **HalfTrack** requires travel of half the narrower car's front track width.
- **Growth** rejects increased overlap depth when the probes did not move
  closer. This isolates growth in the speed-dependent radius.

| 120 Hz rule | Median damage | P99 | Maximum | Median rebound (m/s) | P90 absolute rebound error (m/s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 2,501.5 | 19,919 | 127,686 | 1.12 | 33.60 |
| Depth | 2,537.5 | 19,233 | 53,817 | 1.36 | 35.14 |
| HalfTrack | 2,506.5 | 16,473 | 92,797 | 0.55 | 33.59 |
| Growth | 2,501.5 | 19,813 | 94,530 | 1.10 | 33.59 |

Rebound uses the [150–200 ms longitudinal measurement](repeated-impacts.md#measurements).
Depth improved the 120 Hz maximum but increased it at 60 Hz from 100,580
to 106,102 and at 240 Hz from 78,589 to 95,219. None consistently brought
both damage and rebound closer to the reference.

The saved Dr Monstaa / Tornado Shark opening is a useful counterexample
to rejecting all short moves. The source second hit adds 1,014 damage after
95.6 cm of travel. The original 120 Hz response adds the same 1,014 after
16.9 cm and the 240 Hz response after 8.4 cm. In case 1122, a damaging
120 Hz repeat adds 2,546 after only 5.0 cm of travel and a relative velocity
change of 281.3. Short travel alone cannot establish that an impact is wrong.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib moving_car_contact_phases_match_java
cargo test --locked -p nfm-sim --features legacy-oracle --lib progression -- --include-ignored --nocapture --test-threads=1
```

PROGRESSION lists damage by first hit, re-entry and uninterrupted repeat,
then the repeat count and six motion medians in table order. Encounter 1920
is the extra Tornado Shark check and is excluded from those summaries.

## Does the speed bonus create re-entries?

The clearest effect is **a shrinking radius after a hit**. In many cases
the wheels spend the entire gap inside the radius from the last overlapping
query. The hit changes their mean relative velocity, so the next query uses
a smaller radius. Subsequent motion can bring them inside that smaller
radius without a second large expansion.

The table weights each return by the damage of its first damaging exchange.
All percentages are shares of re-entry damage, excluding initial hits and
uninterrupted repeats. A gap ends on renewed overlap, even when damage
comes later. If several gaps precede a damaging return, use the last gap.

| Hz | Re-entry damage | Exit required shrinkage | Inside old radius throughout gap | Return required expansion | Exit disappears in replay |
| --- | ---: | ---: | ---: | ---: | ---: |
| Source | 207,350 | 54.3% | 33.4% | 7.2% | 72.8% |
| 21 | 187,455 | 55.7% | 36.8% | 11.0% | 72.2% |
| 30 | 243,974 | 65.2% | 51.6% | 11.6% | 78.1% |
| 45 | 291,798 | 70.6% | 62.5% | 10.8% | 79.8% |
| 60 | 353,164 | 76.7% | 66.5% | 11.5% | 83.8% |
| 90 | 467,879 | 83.0% | 73.9% | 15.3% | 86.8% |
| 120 | 574,334 | 85.5% | 77.7% | 14.8% | 86.2% |
| 144 | 589,245 | 86.4% | 80.2% | 12.6% | 89.6% |
| 180 | 652,146 | 86.7% | 81.6% | 18.2% | 89.5% |
| 240 | 765,404 | 86.9% | 78.6% | 18.4% | 88.9% |

For each boundary, compare the actual new squared probe distance with the
previous query's squared radius. The exit needs shrinkage if the new distance
would still qualify. The return needs expansion if the new distance would
still miss. All comparisons use the solver's integer narrowing and strict
inequality. The whole-gap check covers sampled poses only.

As a separate check, restore the state just before the collision pass
preceding each exit, omit that one pass, run drive, then query the pair.
At 120 Hz, 86.2% of re-entry damage followed exits that disappear in this
branch. Substituting only the replay radius at the actual exit pose gives
83.6%. These are one-step checks. They cannot predict how much damage a
different response would prevent over the rest of the encounter.

In Dr Monstaa–Masheen case 1122, directed pair (3, 0) went from a 410.4 cm
radius to 293.9 cm at tick 11. The probes were 334.3 cm apart and never
farther apart during the gap. Without the preceding collision they were
321.3 cm apart inside a 410.4 cm radius. Overlap returned at tick 18 and
the first damaging return at tick 23 added 2,283. All five damaging returns
in that run stayed inside their respective previous radii during the gaps.
Together they added 8,677 of 67,912 damage. Removing re-entry alone cannot
be assumed to resolve the spike.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib reentry:: -- --include-ignored --nocapture
```

EDGES gives damage by exit row and return column. The four categories in
order are missing dominance, motion sufficient at the old radius, radius
change already sufficient after the preceding directed exchange, and change
requiring later updates. No analyzed boundary lacked dominance. GAPS gives
whole-gap containment, overlap in the replay, overlap at the original pose
with the replay radius, and unavailable replay scans. FORK details case 1122.

## Remembering contact through a radius contraction

These are two-car tests only. Java's current radius still determines contact,
credit and sustained lift. Each directed wheel pair remembers the squared
radius at its first horizontal transfer. Later transfers update the location
used to measure travel but leave the initial radius unchanged. A miss inside
that original radius marks an interruption. A miss outside both radii clears
the record, as does losing dominance. No time interval controls rearming.

The controls distinguish remembering contact from suppressing transfers.
**Depth** is the spatial rule above. **HeldDepth** keeps its last transfer
location across interruptions. **EntryDepth** also measures both overlap
depths using the initial radius. **ReturnDepth** uses that test only after
an interruption, until a transfer succeeds. **BlockReturns** preserves all
uninterrupted exchanges and rejects every return until clearance. **Once**
allows one exchange per directed wheel pair per continuous overlap.
**HeldOnce** extends that limit across interruptions.

| 120 Hz | Median damage | P99 | Maximum | Median rebound (m/s) | Masheen case 1122 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Source step | 2,658 | 14,993 | 47,323 | 4.98 | 10,603 |
| Original | 2,501.5 | 19,919 | 127,686 | 1.12 | 67,912 |
| BlockReturns | 2,455.5 | 15,850 | 75,659 | 0.65 | 13,818 |
| Depth | 2,537.5 | 19,233 | 53,817 | 1.36 | 53,817 |
| HeldDepth | 2,537.5 | 19,233 | 53,817 | 1.36 | 53,817 |
| EntryDepth | 2,455.5 | 15,524 | 64,499 | 0.57 | 11,825 |
| ReturnDepth | 2,488.5 | 19,585 | 87,000 | 1.07 | 13,469 |
| Once | 2,420 | 14,197 | 39,700 | −0.40 | 27,569 |
| HeldOnce | 2,358.5 | 13,492 | 26,400 | −1.88 | 17,597 |

BlockReturns and ReturnDepth preserve the saved 1,014-damage follow-up
against Tornado Shark at all tested rates. Both once-per-wheel controls
remove it. In case 1122, blocking returns reduces the 120 Hz total by
54,094 even though re-entries originally dealt only 8,677 directly.
Changing an exchange changes the rest of the encounter. At 60 Hz the
same rule increases damage from 68,866 to 88,282 in that case.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_hysteresis report_progression_examples --ignored --nocapture
```

Across 1,920 starts per rate, carrying the original Depth history across
misses left its median rebound and P99 damage unchanged at every tested
rate. A shallow overlap can satisfy that rule with very little travel.
Using the original radius to evaluate depth changes more encounters, but
the improvement at one rate does not generalize.

| Hz | Original maximum | ReturnDepth maximum | Original rebound (m/s) | ReturnDepth rebound (m/s) |
| --- | ---: | ---: | ---: | ---: |
| 21 | 60,894 | 58,560 | 5.98 | 5.98 |
| 60 | 100,580 | 58,644 | 1.73 | 1.73 |
| 90 | 139,834 | 70,534 | 1.17 | 1.15 |
| 120 | 127,686 | 87,000 | 1.12 | 1.07 |
| 144 | 106,202 | 106,202 | 0.49 | 0.57 |
| 240 | 78,589 | 108,794 | 0.31 | 0.18 |

The rebound window rounds to whole ticks, so compare policies within
each row. ReturnDepth still leaves most of the high-rate rebound difference
from the source. The tests do not support a change to the default response.

## Does earlier sampling weaken the initial shove?

Vary the rate through the first collision query, then switch to 120 Hz
before the first post-hit drive. Keep subsequent contacts enabled. Compare
only the 1,911 starts with contact at all four rates. Depth is the largest
difference between the contact radius and the distance between an admitted
pair of wheel probes at entry. It measures overlap of the detection regions,
not chassis penetration. Speed is the change in target Z minus attacker Z
from 100 to 200 ms after entry. All entries in this table are means.

| Approach Hz | Depth (cm) | Wheel pairs | Axis transfers | Original speed (m/s) | Project speed (m/s) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 30 | 148.18 | 4.55 | 2.70 | 10.37 | 9.64 |
| 60 | 128.10 | 3.85 | 2.44 | 6.50 | 6.14 |
| 120 | 116.69 | 3.48 | 2.28 | 4.29 | 4.56 |
| 240 | 110.55 | 3.30 | 2.20 | 3.11 | 3.35 |

With Project, 799 starts admit more wheel pairs at 30 than 240 Hz.
The median within-start speed difference (30 minus 240) is +6.50 m/s
for those starts, +0.04 m/s for the 1,108 with equal counts and −13.14 m/s
for the four with fewer pairs. Original gives +6.10 and +0.06 m/s in the
first two groups. Depth gates admission and never multiplies the shove.
Changing the approach also changes the pose and wheel speeds, so the groups
show an association rather than the effect of adding one pair in isolation.

Run `cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_entry_depth --ignored --nocapture`.
DEPTH gives start ID, approach Hz, maximum depth, pair count, axis transfer
count, clamp, post-hit Hz, whether contacts continue and gap speed. Select
120 Hz post-hit rows with contacts enabled for the table above.

## Sharing the first impact with nearby wheels

The test variants use the [mean-preserving clamp](contact-ticks.md) and
the original momentum rule. A real overlapping pair and closing center
motion are required. Project the wheel pairs onto the incoming horizontal
path and find where each would enter the existing collision radius. Use
the earliest crossing among approaching contacts as the origin. This
prevents a late sample from extending the reach. No car moves forward
during this calculation.

HalfTrack lets nearby pairs within half the narrower car's track width
participate in Java's transfer loop. SpeedBonus uses the speed-dependent
increase in collision radius as the distance instead. Limited takes the
smaller of those two distances. None applies sustained lift outside actual
overlap. These extra transfers can amplify each other within the same pass.

Carry instead copies the mean outward change of the struck wheels along
the approach direction to nearby wheels with zero change along that axis.
It adds motion, so the car's total impulse can increase. It does not
register extra damage for those wheels. Fade reduces this copy with
distance. Divide redistributes the original outward impulse, preserving
its sum. These three use the HalfTrack geometry.

Encounter uses Carry once while the cars remain within Java's broad
collision region. The original wheel response continues on every contact.
For case 1123 (Dr Monstaa against Masheen, 1,020 cm apart at +160 and
−120), wheel contact starts on ticks 10, 12 and 21 at 120 Hz. All three
runs deal 6,238, 2,563 and zero on those particular ticks. Letting the
extra motion restart after gaps raises the one-second total from 11,596
to 84,041. Remembering the first hit through those gaps restores 11,596.

| Method | Median damage at 120 Hz | Median gap speed at 120 Hz (m/s) | P99 damage range, 60–240 Hz | Worst range |
| --- | ---: | ---: | ---: | ---: |
| Clamp alone | 2,416 | 1.75 | 7,477 | 42,025 |
| HalfTrack | 2,434.5 | 1.98 | 5,816 | 98,224 |
| Carry | 2,396 | 2.25 | 7,477 | 97,716 |
| Fade | 2,405 | 1.88 | 7,360 | 73,040 |
| Divide | 2,411 | 1.84 | 25,245 | 95,474 |
| Encounter | 2,399.5 | 2.08 | 6,154 | 42,025 |

Use the same 1,920 starts, one-second damage and 150–200 ms longitudinal
gap speed as the clamp study. Encounter raises median gap speed from
2.33 to 2.68 m/s at 60 Hz and 1.28 to 1.50 at 240 Hz. At 21 Hz it stays
5.27. At 120 Hz median peak yaw stays 53.5 degrees and median horizontal
separation at 500 ms goes from 5.56 to 5.58 m. The median within-start
damage range rises slightly from 156.5 to 160. Case 1122 still deals
51,735 at 180 Hz. The change improves some high-rate extremes while
leaving a substantial rate dependence in typical rebound.

In 1,224 offset passes per rate, the same starts made contact at 60,
120 and 240 Hz as with the clamp alone (563, 570 and 572 respectively).
The 240 Hz maximum remains 98,954. These straight approaches do not
establish handling in angled crashes or full races. Gameplay is unchanged.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_shared_ report_carried_rates report_sharing_ a_gap_between_wheel --include-ignored --nocapture
```

## Scaling follow-up impacts

These test-only trials use the mean-preserving clamp without entry sharing.
Keep the original wheel momentum comparison and the full first collision
pass. Scale capped push, reverse push and reverse lift together before
deformation. Sustained lift remains integrated separately. Each attacking
car tracks the other car's slot in its rollback snapshot. The history
clears when that directed pass loses contact.

- Duration scales subsequent transfers by elapsed authored updates, capped
  at one. This uses the existing step conversion to test a time-based rule.
- Closing compares each wheel pair's relative speed along each horizontal
  axis before collision with its value after the previous collision pass.
  Use the current wheel separation sign for both samples. For current closing
  speed c and previous closing speed p (both floored at zero), use zero
  when c is zero and otherwise max(0, c − p) / c. The reduced mass cancels
  for a fixed pair. This measures a change in closing speed, which can
  include grip and clamping as well as driver input. It cannot determine
  the physical source of every change.
- NewPair uses Closing only if the same wheel pair overlapped last tick.
- AxisDuration and AxisClosing wait for the first actual transfer on each
  wheel pair and axis before scaling repeats. The pair's first transfer is
  full strength even if it spent several ticks overlapping without a shove.

### Results

Across all 1,920 starts at each of 60, 120 and 240 Hz every variant matched
the control's first contact tick and damage. At 120 Hz the control dealt
2,661,752 combined damage on uninterrupted follow-up ticks. Duration
produced 53,388 axis transfers on those ticks and zero damage. The scaled
forces were too small to cause deformation in this sample. Contact after
a gap still contributed 260,163 damage. Closing retained 949,453 during
uninterrupted contact, rising to 2,315,175 with AxisClosing.

Damage is the median over all starts at 120 Hz. Motion columns are medians
among starts that made contact. Gap speed is signed Z separation speed over
150–200 ms, so a negative value can also occur when cars pass each other.
Distance is horizontal center separation at 500 ms. P99 range compares
damage for the same start across 60, 90, 120, 144, 180 and 240 Hz.

| Rule | Damage | Gap speed (m/s) | Distance (m) | Peak yaw | P99 range | Worst range |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Clamp alone | 2,416 | +1.75 | 5.56 | 53.5° | 7,477 | 42,025 |
| Duration | 783 | −4.78 | 3.14 | 48.3° | 4,857 | 7,911 |
| Closing | 1,206 | −7.13 | 5.26 | 43.2° | 4,761 | 8,872 |
| NewPair | 2,263.5 | −1.82 | 4.79 | 57.8° | 7,709 | 25,668 |
| AxisDuration | 2,108 | −1.71 | 4.87 | 74.8° | 11,488 | 30,721 |
| AxisClosing | 2,339.5 | +0.84 | 5.13 | 72.3° | 6,838 | 30,868 |

Adding 21, 30 and 45 Hz changes the comparison. Duration increases the
median damage range from 622 to 1,565.5. AxisClosing gives 691. In the
60–240 Hz set AxisClosing increases the median range from 156.5 to 200
and changes the sign of gap speed across rates in 493 starts versus 340.

### Low-speed pushing

Run 36 Dr Monstaa approaches to a stationary Tornado Shark with three
entry speeds, three offsets and four starting gaps. Apply throttle from
first contact for two seconds or coast for that period. At 120 Hz median
target travel with throttle is 5.59 m with the clamp alone, 1.73 m with
Duration, 2.21 m with Closing and 2.87 m with AxisClosing. Coasting gives
1.91, 1.56, 2.40 and 1.58 m respectively. The target can spin or slip
sideways. This measures forward travel in a scripted push, not force.
The smaller extreme ranges come with substantial losses in pushing or
rebound. Neither rule is enabled in gameplay.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_follow_up_ follow_up_preserves only_the_increase --include-ignored --nocapture
```

## Separating deformation from the shove

Keep the full Java transfers and the mean-preserving clamp. In these
test-only variants the damage routine applies the car's damage multiplier
and subtracts the original threshold of 100 before the experimental weight
scales the remaining force. The weight affects both mesh deformation and
damage points. It never scales the velocity change, reverse lift or sustained
lift. Deformation below one point per vertex can still round to zero.

Use the five follow-up rules above plus Peak. Peak tracks the largest
absolute capped push or reverse push per wheel pair and axis. If the
previous peak was 150 and the new strength is 200, one quarter of the
remaining deformation force applies. As with AxisClosing, the history
resets when the directed contact ends. None of these trials uses entry
sharing.

| Damage rule | Median at 120 Hz | P99 at 120 Hz | Case 1122 at 180 Hz | Median range | P99 range | Worst range |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Clamp alone | 2,416 | 11,655 | 51,735 | 156.5 | 7,477 | 42,025 |
| Duration | 959 | 8,606 | 8,765 | 405 | 4,675 | 8,282 |
| Closing | 916.5 | 8,373 | 6,268 | 87.5 | 5,037 | 6,783 |
| NewPair | 1,554 | 8,860 | 14,207 | 145 | 5,410 | 17,636 |
| AxisDuration | 1,888 | 9,975 | 26,320 | 328.5 | 6,774 | 21,411 |
| AxisClosing | 1,882 | 9,742 | 24,777 | 193.5 | 5,592 | 23,042 |
| Peak | 1,864 | 9,742 | 28,076 | 171 | 6,254 | 22,759 |

Ranges compare damage within each of 1,920 starts across 60–240 Hz.
AxisClosing preserves the first actual transfer on each axis of each pair,
then uses only the fraction of newly gained closing speed for deformation.
Median damage at 60, 120 and 240 Hz is 1,904, 1,882 and 1,909. Similar
medians conceal a slight increase in typical within-start variation.
The more aggressive Closing rule reduces median damage by 62% at 120 Hz.

### Motion, random draws and destruction

Median longitudinal gap speed at 120 Hz stays +1.75 m/s across all six
variants. In the low-speed push test every variant gives 5.59 m median
target travel with throttle and 1.91 m coasting. Case 1122 also has a
per-tick regression test comparing shoves from identical incoming states.

Identical initial shoves do not guarantee identical paths. Deforming a
mesh changes which vertices qualify for later random draws. With AxisClosing
the random state differs in 531 of 1,920 starts at 120 Hz and motion differs
in 103 over one second. Replay those starts with the control's random state
immediately before every drive, retaining the modified mesh. No motion
differences remain. The same control eliminates the measured differences
for all five other rules. This replay is diagnostic only.

The clamp control records 1, 0 and 3 destroyed cars at 60, 120 and 240 Hz
after one second. AxisClosing and Peak record zero at each rate. These
short, neutral-control encounters provide little evidence about full-race
eliminations. The game default is unchanged.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_deformation_ report_follow_up_push report_follow_up_damage damage_only_retains follow_up_preserves --include-ignored --nocapture
```

PATH counts starts with differences after collision, after drive, in the
random stream, in pose, and after restoring the control's drive random
state. LOSSES counts destroyed cars and starts with unchanged final damage
totals for both cars, including drive damage.

## Slow bumps and the number of events

Launch Dr Monstaa at a stationary Tornado Shark at 15, 30 or 45 authored
speed units (about 11, 22 or 34 km/h at launch). For each speed use three
offsets and four starting gaps. Coast until first contact and then either
coast or hold throttle. Count queries in the first two seconds beginning
with contact. Source uses the reference solver with 42 sampled updates.
The other rows use the current runtime response. These are means for the
12 slowest coasting starts.

| Rate | Runs of consecutive contact | Overlap ticks | Ticks with a shove | Axis transfers | Combined damage |
| --- | ---: | ---: | ---: | ---: | ---: |
| Source | 3.42 | 16.83 | 12.50 | 23.25 | 936 |
| 21 Hz | 3.92 | 12.75 | 11.25 | 20.00 | 805 |
| 60 Hz | 4.17 | 22.42 | 15.00 | 22.83 | 923 |
| 120 Hz | 3.25 | 37.58 | 16.33 | 23.58 | 1,004 |
| 240 Hz | 3.08 | 82.92 | 22.00 | 31.25 | 1,285 |

A new run begins after any gap, even one tick. Several wheel pairs can
transfer on both axes during one shove tick. At the slowest speed all
shove ticks in this table dealt some damage. At 21 and 240 Hz the first
query dealt 85 and 82 damage respectively. The repeats explain the increase.
Holding throttle instead gives 12.67 and 16.67 shove ticks and 1,159 and
1,013 damage. At 34 km/h coasting, shove ticks fall from 7.42 to 2.00.

HalfRepeat tests a 50% floor on AxisClosing's deformation weight. The first
transfer remains full and repeats use half plus half the newly gained
closing fraction. The original impulse is untouched. Integer vertex rounding
means this is not a 50% floor on damage points. In the slowest coasting cases
the means at 21, 60, 120 and 240 Hz become 681, 627, 665 and 832 damage.
Across the larger grid median damage at 120 Hz is 2,240 versus 2,416 with
the clamp alone. The worst within-start range across 60–240 Hz falls from
42,025 to 32,237 but the median range rises from 156.5 to 184.5. This is a
test setting. The results do not establish a preferred combat balance.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_slow_contacts report_half_repeat --ignored --nocapture
```

SLOW gives policy, rate (0 for source), throttle, launch speed, overlap ticks,
runs, shove ticks, axis transfers, damaging ticks, total damage, first damage,
shove ticks and damage in the first 200 ms, and final target travel in metres.

## Combat tuning in mixed races

All settings below are test-only. Push and reverse push scale each car's
coefficients before the original ±300 caps. The threshold applies only to car
damage. A 50% repeat floor gives full deformation on the first transfer for
each wheel pair and axis, then half plus half the regained closing fraction.
The shove itself stays at full strength.

With the mean-preserving wheel clamp and a 50% floor, raising push or reverse
push by 10% raised the maximum damage in the 240 Hz Dr Monstaa grid from
25,898 to 74,362 or 67,869 respectively. At 120 Hz, changing the threshold
from 100 to 90 instead brought median damage from 2,240 to 2,378.5, close
to 2,416 with the clamp alone. All three had a median separation speed of
1.75 m/s 150–200 ms after contact.

With the original clamp, threshold 90 and the 50% floor, mean damage in the
slowest coasting bumps was about 733, 668, 709 and 886 at 21, 60, 120 and
240 Hz. In the 120 Hz Dr Monstaa grid, median damage fell from 2,501.5 to
2,398.5 and the 99th percentile fell from 19,919 to 16,396. The worst case
still dealt 89,596. The median separation speed stayed at 1.00 m/s.

For each rate and setting, run 32 seven-car starts on stages 1, 21, 22 and
26 with seeds 0–3. Swap Dr Monstaa and Tornado Shark between the first two
slots. Keep models 12, 14, 13, 11 and 1 in the remaining slots. The first
car holds throttle without steering and the other six use the race AI.
Several seeds repeat identical openings. The counts describe these specific
grids, and include eliminations from all causes. The 21 Hz control uses the
Rust simulation.

Each cell counts eliminations before 4 s / before 20 s out of 224 starters.

| Setting | 21 Hz | 60 Hz | 120 Hz | 240 Hz |
| --- | ---: | ---: | ---: | ---: |
| Current game | 12 / 24 | 12 / 25 | 48 / 72 | 36 / 37 |
| Current clamp, threshold 90, floor 50% | 0 / 8 | 0 / 12 | 48 / 64 | 36 / 40 |
| Mean-preserving clamp alone | 24 / 28 | 24 / 40 | 36 / 58 | 84 / 88 |
| Mean-preserving clamp, threshold 90, floor 50% | 24 / 28 | 24 / 40 | 24 / 40 | 84 / 84 |
| Mean-preserving clamp, threshold 80, floor 25% | 24 / 30 | 24 / 40 | 24 / 44 | 84 / 84 |

At 240 Hz the 84 early losses with the 90/50 setting come from two
reproducible pileups. With Dr Monstaa first, three cars go out on frames
364–378. Swapping the first two slots takes out four on frames 416–421.
Each sequence occurs 12 times across stages 1, 21 and 22. Stage 26 has
neither. The clamp alone reproduces the count. Changing the repeat floor
and threshold has little leverage over these outcomes.

Over one minute at 120 Hz, the mean-preserving clamp with 90/50 reduced
eliminations from 86 to 70. The median elimination time among destroyed cars
rose from 3.43 to 9.27 s, and losses after 4 s rose from 38 to 46. At 21 Hz
it changed total losses from 32 to 29 but left only five after 4 s. Keeping
the original clamp with 90/50 gave 77 losses at 120 Hz and 16 at 21 Hz.

Heavy cars retain a strong advantage with the mean-preserving clamp and
90/50. In 64 equal-speed starts per matchup at 120 Hz, Dr Monstaa averaged
6.9% of its destruction threshold against Tornado Shark's 25.8%. Masheen
averaged 18.7% against Tornado Shark's 76.8%. These measure one second of
car-contact damage, including overkill, across four speeds, offsets and gaps.

Keep both clamp variants as controls. Trace the two 240 Hz pileups from the
first divergent wheel velocity before choosing gameplay defaults.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_combat_ --ignored --nocapture
```

TUNE reports the setting, rate, truncated mean slow damage coasting and
under throttle, median target travel under throttle across all speeds,
median, 99th percentile and maximum grid damage, and median separation speed.
RACE and LOSS share setting, rate, stage, seed and whether Dr Monstaa starts
first. RACE adds elapsed frames, repairs and bot checkpoint count. LOSS adds
eliminated model, frame and credited model (99 for no credit).

## Does more travel after first contact improve rebound?

Use the original clamp and collision response on the 1,913 starts with
contact at 60, 120 and 240 Hz. Entry means the first admitted wheel pair,
even if no horizontal transfer occurs. Rebound is the signed change in
target Z minus attacker Z between 150 and 200 ms, divided by 50 ms.
It measures longitudinal separation, which can differ from center distance.

### Cross the approach and follow-up rates

Switch timing immediately after the entry collision pass, before drive.
Each row restores the same post-hit state for both columns. Values are
median rebound in m/s.

| Rate through entry | Follow at 60 Hz | Follow at 240 Hz |
| --- | ---: | ---: |
| 60 Hz | 1.62 | 1.68 |
| 120 Hz | 0.87 | 0.86 |
| 240 Hz | 0.28 | 0.18 |

Entry timing explains most of the shift in the grid median. Individual
trajectories still vary. For example, with a 60 Hz entry the mean absolute
difference between the two follow-up speeds is 2.87 m/s.

To isolate entry geometry, replay to just before the first query that hits
at each rate. Use 240 Hz timing for the query and everything afterwards,
including sustained lift. Swap only X and Z between the two poses for that
query, then restore actual positions before drive. These hybrid states are
diagnostics. Two fine starts miss on the substituted query and remain in
the totals.

| Approach | Positions for entry query | Mean pairs | Mean first damage | Mean follow-up damage | Median rebound (m/s) |
| --- | --- | ---: | ---: | ---: | ---: |
| 240 | 240 | 3.30 | 1,418 | 1,235 | 0.18 |
| 240 | 60 | 3.81 | 1,587 | 1,130 | 0.60 |
| 60 | 60 | 3.84 | 1,594 | 1,235 | 1.68 |
| 60 | 240 | 3.32 | 1,423 | 1,309 | 0.72 |

The position swap changes which pairs participate and shifts some damage
between entry and later contacts. Geometry explains part of the rebound
difference. In 1,509 fine starts swapping entry positions leaves rebound
exactly unchanged.

### Separate translation from elapsed drive time

After a 120 Hz entry, drive at 240 Hz without intervening collision queries.
Compare a query at 4.17 ms, that same state with only X/Z advanced to their
16.67 ms values, and the complete 16.67 ms state. Group by change in
horizontal center distance between those times. Each cell counts starts
with at least one horizontal transfer at the sampled query.

| Center motion | Starts | Early | Later X/Z only | Full later state |
| --- | ---: | ---: | ---: | ---: |
| Separating | 592 | 102 | 93 | 39 |
| Closing | 1,321 | 450 | 483 | 514 |

More time lets some cars escape and brings others deeper into contact.
Without horizontal tire grip during the four drive steps, restoring normal
late X/Z before the query gives 34 and 482 transfers by start respectively.
Grip alone does not account for the difference.

### Change the opportunities to shove

Restore the 120 Hz post-hit state. Keep continuous lift active on every
overlap, even when suppressing transfers. These schedules isolate timing
effects and do not run in gameplay. Measure follow-up damage over 200 ms.

| Drive and shove opportunities | Mean axis transfers | Mean damage | P99 damage | Case 1122 |
| --- | ---: | ---: | ---: | ---: |
| 60 Hz | 1.36 | 1,035 | 5,957 | 4,474 |
| 240 Hz | 1.72 | 1,307 | 8,401 | 87,440 |
| 240 Hz, defer only the first recheck to 16.67 ms | 1.60 | 1,144 | 7,240 | 87,440 |
| 240 Hz, permit transfers every fourth step | 1.37 | 937 | 5,319 | 3,684 |

The extreme case survives the initial delay intact. Later exchanges matter
throughout the encounter. A fixed delay would also suppress legitimate
contacts and does not address the earlier sampling of the initial hit.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_after_entry --ignored --nocapture
```

MOTION gives approach rate, start ID, schedule, transfers, damage and gap
speeds over 100–200 and 150–200 ms. PROBE gives ID, position branch, pairs,
axes, first and later damage and rebound. MOVE gives ID and center distance
change in cm. NEXT gives ID, branch, pairs, axes and query damage.

## Can a damaging transfer recur before drive?

After each damaging collision pass except the last tick, save the entire
state and immediately run collision again. Restore before driving normally.
For each *actual* damaging transfer on the following tick, check whether
the same attacker, target, two wheel indices and horizontal axis dealt
damage both on the preceding tick and in the immediate replay. The extra
query never contributes damage to the totals. It still runs all ordered
wheel exchanges, so a match does not prove that the impulse was identical
or redundant.

Share of total car-contact damage across 1,920 starts, using 21 queries
for the fixture-checked source step and one second at the other rates.

| Rate | Consecutive damaging transfers | Also damaging before drive |
| --- | ---: | ---: |
| Source | 12.1% | 8.0% |
| 60 Hz | 16.8% | 12.6% |
| 120 Hz | 18.7% | 13.6% |
| 240 Hz | 16.0% | 11.9% |

Case 1129 at 120 Hz dealt 127,686 damage. Of that, 62,686 came from
consecutive same-axis transfers and 54,944 also qualified in the immediate
replay. The corresponding source amounts were 21,644, 4,252 and 4,252.
This signature exists at source cadence and peaks at an intermediate rate
in this grid. Filtering it would affect source-like encounters too.

Run `cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_immediate_repeats --ignored --nocapture`.
RECHECK gives rate (0 for source), start ID, then count and damage for all
damaging axes, consecutive axes and consecutive axes matched by immediate
replay. The last two counts give immediate repeats and eligible axes,
regardless of what happens after drive.

## Which exchanges need another wheel or drive?

For each actual consecutive damaging transfer above, restore the state
before the preceding pass. Preserve the ordered exchanges through the
selected wheel pair. Then vary two things independently before testing
the same pair again.

- Include or omit the remaining wheel pairs of the first pass and the
  preceding pairs of the next pass.
- Include or omit the intervening drive step.

Both horizontal axes of the selected pair still run. Each branch recomputes
the contact radius and momentum tests. With everything included the replay
must reproduce the exact observed damage on that axis. The other branches
test whether the same axis still deals any damage. Omitting exchanges also
omits their random draws, so damage amounts can differ. Only one out of the
3,473 repeats changed category when using transfer eligibility instead of
positive damage.

| Rate | Actual repeats | Pair alone can repeat | Other pairs alone suffice, drive alone fails | Drive alone suffices, other pairs alone fail | Either suffices | Both required |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Source | 723 | 552 | 31 | 90 | 19 | 31 |
| 60 Hz | 863 | 697 | 24 | 98 | 23 | 21 |
| 120 Hz | 1,000 | 752 | 39 | 141 | 35 | 33 |
| 240 Hz | 887 | 717 | 30 | 79 | 27 | 34 |

The last four columns partition cases where the isolated pair fails.
At 120 Hz, 646 of the 752 isolated successes stop after one extra damaging
exchange. Only 106 continue for two or more. The longest lasts six, below
the diagnostic limit of eight. These are separate counterfactuals starting
at each observed repeat, not additive extra damage.

In case 1129 at 120 Hz, Masheen wheel 2 hits Dr Monstaa wheel 1 on X.
After tick 40 their channels are −493.03 and −82.12. Masheen still wins
the magnitude comparison by 1,479 to 164. The pair can deal damage again
immediately. After the actual tick 41 exchange the values are +89.26 and
−217.19. Now Masheen loses 268 to 434. Tick 42's repeat disappears if
other pairs are removed, even with drive enabled. With them included it
can repeat even without drive. In the actual pass the channels have reached
+293.67 and −215.87 before that comparison.

Run `cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_pair_renewal --ignored --nocapture`.
RENEW reports rate, case, tick, directed axis index, observed damage,
transfer mask and damage mask. Bits 0–3 represent isolated, other pairs,
drive and full replay. CHAIN reports consecutive isolated successes after
the previous hit. TRACE gives the actual before/after channels for case 1129.

## Does a repeat act like sustained force?

Keep the original wheel clamp and full initial impulse. Test three ways of
deciding which later transfers to integrate over elapsed time. AxisDuration
scales a previously used wheel pair and axis until the cars lose directed
contact. Consecutive requires a transfer on the preceding tick for that pair
and axis. Residual additionally requires the attacker to have retained the
larger absolute axis momentum immediately after that exchange. This last
test approximates eligibility without rerunning the full collision query.
The two new rules multiply capped push, reverse push and reverse lift by
elapsed time in authored units. All rules leave damage calculation unchanged.

### Equal time after identical entry

At 120 Hz check entry tick, damage and wheel velocities against the control.
Branch the 1,913 contacts for 200 ms after entry. For each car and exchange
use the car's moment times the change in the wheel's Z channel divided by
four as a momentum proxy. Exclude grip and terrain corrections. Gross sums
absolute changes. Net sums signed changes for each car before taking the
absolute values and adding the two cars. These are game units, not physical
measurements of energy or force.

| Control rate | Mean follow-up damage | Gross | Net | Cancellation within a wheel in one pass | Same wheel across passes | Across wheels |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 60 Hz | 1,035 | 234.5 | 209.1 | 7.3 | 12.2 | 5.9 |
| 120 Hz | 1,146 | 252.9 | 219.6 | 6.6 | 17.5 | 9.3 |
| 240 Hz | 1,307 | 280.5 | 222.0 | 12.4 | 32.3 | 13.8 |

The three cancellation columns successively sum signed changes within each
wheel per pass, within that wheel over time, then across wheels of each car.
Opposing impulses can produce rotation and legitimate damage. These totals
cannot establish which hits should count.

Dr Monstaa versus Masheen accounts for 421,198 of the 520,602 increase
in total follow-up damage from 60 to 240 Hz. Excluding the 20 starts with
highest damage at either rate reduces the mean difference from 272 to 67.
In case 1122 at 240 Hz, gross reaches 14,103 and net 1,589. Of the difference,
4,147 cancels within a wheel in one pass, 5,310 across passes on the same
wheel and 3,058 across wheels.

### Tradeoffs

The first two columns use the matched entries. The next two use natural
entries at 60, 90, 120, 144, 180 and 240 Hz and measure one-second damage
range within each start. Travel is median target travel in 36 two-second
pushes under throttle at 120 Hz.

| Response | Mean follow-up damage 60 / 240 Hz | Mean absolute paired damage difference | Median range | P99 range | Travel (m) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 1,035 / 1,307 | 434 | 162 | 39,999 | 5.59 |
| AxisDuration | 487 / 658 | 284 | 355.5 | 15,884 | 2.08 |
| Consecutive | 752 / 1,017 | 398 | 259 | 29,486 | 5.65 |
| Residual | 772 / 1,144 | 511 | 213 | 31,846 | 5.59 |

Consecutive preserves typical pushing and reduces some spikes, but the
median range increases. Scaling each immediate repeat also makes the next
transfer full strength after a single skipped tick. In the slowest 12 pushes
at 240 Hz it raises mean axis transfers from 24.6 to 86.3. None of these
rules provides a consistent extension across the tested speeds and rates.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_sustained_ --ignored --nocapture
```

IMPULSE reports variant, rate, start ID, follow-up transfers, damage, gross
and signed totals by car. CANCEL gives the intermediate absolute totals
after combining by wheel per pass and by wheel over time. LOAD records
variant, rate, throttle, start ID, speed, shove ticks, transfers, damage
and travel. RAMP and SPREAD use the same grid as the other rate sweeps.

## Fractional wheel transfers

The [feedback calculation](contact-ticks.md#feedback-in-the-push-equations)
suggests a way to split the original uncapped exchange into equal time
steps. On one horizontal axis let a and b be the two wheel velocities,
p the attacker's push and r its reverse push. Put h equal to elapsed seconds
divided by the duration of one source update. For an eligible pair the
uncapped transformation is M = I + J, where

```text
J = [ 0  -r ]      J² = -pr I
    [ p   0 ]

q = sqrt(pr)
g = (1 + pr)^(h/2)
angle = h atan(q)
M^h = g (cos(angle) I + sin(angle) J / q)
```

For q = 0 the limit is I + h J. This takes the principal real power. In
coordinates weighted by sqrt(p) and sqrt(r), it scales amplitude by g and
rotates through the indicated angle. Two half steps compose to one full
step when the coefficients stay fixed and no gate or cap intervenes.
The test covers 2, 3, 6, 12 and 24 subdivisions. At h = 1 the implementation
returns the original impulse directly to preserve the exact source arithmetic.

### Where the extension breaks down

For Masheen attacking Dr Monstaa, p = r = 2 and the moments are 3 and 2.
Start with velocities (100, 50). The full exchange gives (0, 250). A half
step gives roughly (87.89, 142.22). Masheen's weighted speed is now 263.7
against 284.4. The next query rejects the second half even without drive,
caps, another wheel or a change in pose. The original test for whether a
shove occurs is already sufficient to break composition.

The damage law adds another difference. Each transfer is tested against
the existing deformation threshold separately. A series of small changes
can move the cars without deforming either mesh.

### Controls

Use the original clamp and leave all contact detection, dominance, damage
and sustained lift rules intact. Linear scales the capped impulse by h.
Post applies the fractional power then caps each horizontal change at ±300.
Local reduces p and r to their effective values when the full exchange
would clip, then takes the power and caps the changes. Recomputing these
coefficients each query does not give an exact power of the clipped map.
All three scale reverse lift by h. Gain alone takes the full local turn and
reverse lift, scaling only the amplification, with the same final caps.
This last control retains an instantaneous response as h tends to zero.

The repeat variants use the existing test-only previous-transfer mask and
apply the chosen method only to consecutive transfers of the same directed
pair on the same axis. A gap restores the full shove. The all-hit variants
require no contact memory.

Across 1,920 one-second encounters at 120 Hz, compare median damage and
median 150–200 ms longitudinal gap speed. Push uses the median target travel
across 36 two-second throttle starts. Range columns compare damage for the
same encounter at 60, 90, 120, 144, 180 and 240 Hz.

| Method | Damage | Gap speed (m/s) | Push (m) | Median range | P99 range |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 2,501.5 | 1.00 | 5.59 | 162 | 39,999 |
| Linear | 0 | −6.00 | 0.83 | 0 | 2,962 |
| Post | 0 | −1.58 | 3.46 | 382.5 | 8,133 |
| Local | 0 | −2.94 | 3.46 | 0 | 4,389 |
| Gain alone | 888 | −4.19 | 0.69 | 377 | 4,665 |
| Repeat linear | 2,411 | 0.92 | 5.65 | 259 | 29,486 |
| Repeat post | 2,456 | 1.74 | 5.59 | 272 | 35,997 |
| Repeat local | 2,440.5 | 1.58 | 5.59 | 226 | 32,110 |

Small ranges for the all-hit methods reflect the loss of much of the
damage. Repeat local preserves more of the original response. Its worst
range drops from 128,841 to 64,542, but 497 of 1,913 matched starts change
the sign of gap speed across rates compared with 377 originally.

Across the [mixed race openings](#combat-tuning-in-mixed-races), each method
had 32 starts per rate. The counts below are eliminations from all causes
over the first four seconds. Several starts share opening sequences.

| Method | 60 Hz | 120 Hz | 240 Hz |
| --- | ---: | ---: | ---: |
| Original | 12 | 48 | 36 |
| Linear, Post or Local on all hits | 0 | 0 | 0 |
| Gain alone | 16 | 0 | 0 |
| Repeat linear | 0 | 72 | 36 |
| Repeat post | 12 | 60 | 36 |
| Repeat local | 12 | 12 | 36 |

Selecting a different cap interpretation alone changes repeat-only losses
from 60 to 12 at 120 Hz. This sensitivity and the loss of combat in the
stateless versions argue against changing defaults.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- fractional --include-ignored --nocapture
```

## One full shove per proximity encounter

Java's `caught` flag remembers proximity and the dominance decision. It
can be set before any wheels exchange velocity. The prototype uses one
existing snapshot bit per unordered pair to remember whether a horizontal
transfer has occurred during that proximity. The first directed pass with
a transfer gets the full response, including every wheel in that pass.
Later passes use the fractional response, even after gaps in wheel contact.
Leaving proximity clears the bit. There is no elapsed-time counter.

The first transfer tick, axis count and damage matched the original in
all 1,920 starts at 120 Hz, including starts without any transfer. The
same fixtures and units as above give the following results.

| Method | Median damage | Maximum damage | Gap speed (m/s) | Push (m) | Median range | P99 range |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Original | 2,501.5 | 127,686 | 1.00 | 5.59 | 162 | 39,999 |
| Encounter linear | 955 | 9,920 | −4.89 | 1.64 | 243 | 4,434 |
| Encounter post | 965 | 12,694 | −3.50 | 3.16 | 465 | 7,267 |
| Encounter local | 961 | 9,920 | −3.97 | 3.16 | 351.5 | 5,239 |
| Encounter gain alone | 1,705 | 11,228 | −2.28 | 1.30 | 266 | 4,479 |

At 120 Hz the original produced damage on 3,273 of 4,549 follow-up
transfer ticks, totaling 3,621,003 damage. Encounter local produced
damage on 30 of 28,262 such ticks, totaling 407. Small transfers rarely
clear the existing deformation threshold. In the slowest 12 throttle
starts, mean shove ticks rose from 16.7 to 56.2 while mean damage fell
from 1,016 to 242. A negative gap speed means the cars are still closing
along the track at the median.

Mixed opening eliminations at 60, 120 and 240 Hz were 0, 2 and 12 for
local and 12, 0 and 64 for post. The large outliers shrink in isolated
collisions, but the typical damage range across rates grows and rebound
weakens. The pair bit treats a newly engaging wheel like a repeated shove
from an already loaded wheel. Keep this experiment test-only.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_encounter_ --ignored --nocapture
```

## Progressive decay during an encounter

The diagnostic keeps a load for each opponent on the dominant car. Pair
mode uses one value. Wheel mode keeps one for each of the 16 possible
wheel pairs. All wheels read the load from before the directed pass.
A pass that transfers on either horizontal axis counts once per affected
pair. Gaps leave the load alone while `caught` holds. Clearing `caught`
discards it. The simulation snapshot includes the test history.

With n prior events, exponential uses 0.8ⁿ and hyperbolic uses
1 / (1 + 0.25n). Both give 80% on the second shove. Impulse uses 0.8ⁿ
with n equal to the sum of absolute horizontal velocity changes applied
to both cars divided by 600, the sum of two source caps. This is a proxy
for impulse without mass weighting. These three scale the capped exchange
and reverse lift. Gain uses 0.8ⁿ as the exponent on the local amplification
factor, preserving the turn and reverse lift as in the fractional experiment.
None of the weights reads the tick rate. A higher rate can still spend the
response faster by producing more transfers per second.

The same 1,920 starts, including Dr Monstaa in all six matchups, were
run at nine rates from 21 to 240 Hz. Damage, gap speed and push below
are medians at 120 Hz. The range is each start's highest minus lowest
damage across the six rates from 60 through 240 Hz. The last column
counts all eliminations in 32 seven-car openings per rate in the first
four seconds. Several openings share trajectories.

| Scope and curve | Damage | Max damage | Gap (m/s) | Push (m) | Median range | P99 range | Losses 60 / 120 / 240 Hz |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Original | 2,501.5 | 127,686 | 1.00 | 5.59 | 162.0 | 39,999 | 12 / 48 / 36 |
| Pair exponential | 1,747.5 | 17,012 | −1.35 | 2.89 | 200.0 | 4,250 | 0 / 24 / 0 |
| Pair hyperbolic | 1,780 | 14,430 | −1.00 | 2.87 | 193.5 | 3,714 | 0 / 0 / 32 |
| Pair impulse | 1,783.5 | 12,005 | −1.34 | 3.11 | 161.0 | 4,152 | 0 / 0 / 0 |
| Pair gain | 2,128.5 | 16,910 | −0.23 | 2.23 | 200.0 | 4,784 | 0 / 4 / 16 |
| Wheel exponential | 2,321 | 26,484 | −0.08 | 3.08 | 197.5 | 9,597 | 12 / 24 / 24 |
| Wheel hyperbolic | 2,324 | 44,702 | −0.11 | 3.09 | 194.0 | 12,827 | 12 / 12 / 0 |
| Wheel impulse | 2,417.5 | 52,962 | 0.57 | 4.63 | 166.0 | 28,889 | 12 / 28 / 20 |
| Wheel gain | 2,432.5 | 49,848 | 0.57 | 2.73 | 165.0 | 15,381 | 12 / 24 / 17 |
| Wheel 90% | 2,456 | 59,645 | 0.53 | 3.54 | 185.0 | 35,122 | 12 / 60 / 48 |
| Wheel 95% | 2,508 | 79,655 | 0.68 | 2.64 | 167.0 | 37,977 | 12 / 48 / 4 |
| Wheel 98% | 2,508 | 91,243 | 0.60 | 4.62 | 161.5 | 41,844 | 12 / 76 / 16 |

Wheel 90%, 95% and 98% vary the exponential retention per event.
Increasing retention recovers median damage, but at 98% the P99 range
exceeds the original. At 80%, the wheel exponential cuts that range by
76% and reduces median push travel by 45%.

Wheel impulse preserves more push travel. In start 1122 (Dr Monstaa
against Masheen), damage at 60, 120 and 240 Hz changed from 68,866 /
67,912 / 48,450 to 15,758 / 12,261 / 13,295. Across all starts its
median gap speed at those rates was 1.31 / 0.57 / −0.27 m/s, compared
with 1.62 / 1.00 / 0.18 originally. Gap speed changed sign across rates
in 381 of 1,913 matched starts compared with 377 originally. The
experiment reduces extreme damage while leaving rebound sensitive to
sampling. Keep it test-only.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_decay_ report_gentle_ --ignored --nocapture
```

## Keeping the shove while reducing repeated damage

These variants use the same accumulated horizontal velocity change as
impulse decay. At retention r, the weight for the next directed pass is
r raised to the accumulated change divided by 600. A first hit has weight
one. All variants leave unconditional contact lift alone.

- **Force** preserves motion and scales the inputs to horizontal and
  vertical damage registration before the existing deformation threshold.
- **Wear** preserves motion and applies the weight to the excess force
  after the threshold, before vertex deformation and damage accumulation.
- **Opening** preserves the full velocity exchange and reverse lift on
  axes where (push + reverse) times the signed center gap is positive.
  Elsewhere it scales motion too. Both branches discount damage inputs
  once before the threshold.

The same fixtures and units as the progressive decay table apply.
Retention is 80% unless indicated. All nine variants gave 5.59 m median
push and all except Opening gave +1.00 m/s median gap speed at 120 Hz.

| Scope and rule | Median damage | Max damage | Median range | P99 range | Losses 60 / 120 / 240 Hz |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 2,501.5 | 127,686 | 162 | 39,999 | 12 / 48 / 36 |
| Pair force | 1,728.5 | 21,391 | 161 | 4,115 | 0 / 0 / 0 |
| Pair wear | 2,062.5 | 24,831 | 167 | 4,205 | 0 / 8 / 0 |
| Pair opening | 1,728 | 21,704 | 160 | 5,062 | 0 / 12 / 0 |
| Wheel force | 2,376.5 | 66,690 | 166.5 | 28,666 | 0 / 48 / 36 |
| Wheel wear | 2,452.5 | 81,727 | 162.5 | 32,190 | 0 / 48 / 36 |
| Wheel opening | 2,381 | 56,395 | 166 | 29,139 | 12 / 24 / 16 |
| Pair wear 90% | 2,291 | 33,268 | 177 | 10,484 | 0 / 24 / 0 |
| Pair wear 95% | 2,401 | 41,169 | 169 | 20,303 | 0 / 48 / 36 |
| Pair wear 98% | 2,458 | 73,550 | 163 | 31,070 | 6 / 48 / 36 |

At 120 Hz all Force and Wear runs matched the original 150–200 ms
gap speed bit for bit across all 1,920 starts. Pair opening changed
130 speeds and reversed nine signs. Wheel opening changed 83 speeds and
reversed four signs. Their median speeds were +0.71 and +0.93 m/s.

Pair wear at 95% needs only one accumulated value per opponent. It kept
96% of median damage while approximately halving the P99 range. The
median range grew slightly. Two starts took more damage than originally.
Mesh changes can affect subsequent vertex eligibility and random draws.
Matching these isolated speeds does not guarantee identical race paths.
At 60 Hz the mixed openings lost all 12 original eliminations. The
experiment leaves the original rate dependence of rebound intact.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_split_ report_wear_ --ignored --nocapture
```

## Playable impact wear

Drive Dr Monstaa against four bots at 120 Hz with 95% pair wear.

```sh
cargo run --locked -p nfm-game -- examples/races/car-impacts.toml
```

Impact wear is on by default under `experimental_scaling`. Other collision
playtest features take precedence when enabled. The source comparison step always
keeps the original rules.

The dominant car stores one accumulated value per opponent in rollback
state. Each directed pass reads the weight once. After that pass, add
the absolute changes in both cars' horizontal wheel velocities from
each wheel pair, divided by 600. Clearing Java's proximity flag clears
the value. Each new pass multiplies deformation above the existing
threshold by 0.95 raised to that accumulated value. This leaves motion,
tire impact cues, walls and terrain alone. The change updates the race
agreement hash and active loads enter the snapshot digest.

### Matched approaches

Each rate runs 1,536 one-second starts across all 16 models. Each model
approaches four opponents at three speeds (50, 120, 200), four relative
headings (0°, 45°, 90°, 180°) and two lateral offsets (0, 180). The
target starts at half the attacker's speed. Results include misses and
zero-damage transfers. These are combined raw contact damage totals,
which can exceed both cars' durability in the isolated solver.

| Hz | Original median | 95% median | Original P99 | 90% P99 | 95% P99 | 98% P99 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 60 | 729.5 | 710.5 | 85,302 | 29,167 | 48,711 | 68,680 |
| 90 | 745.5 | 728.5 | 91,568 | 31,323 | 42,787 | 62,921 |
| 120 | 751.5 | 740.5 | 106,895 | 28,785 | 48,914 | 71,548 |
| 240 | 767.5 | 756.5 | 127,722 | 25,119 | 45,872 | 70,468 |

At 120 Hz the 95% median for Dr Monstaa as the approaching car was
1,277 against 1,312 originally. Over all cars the head-on median fell
from 1,720 to 1,670. Masheen and Mighty Eight produced the highest 95%
total at every rate. Their 240 Hz side hit still reached 111,141.

In the separate 36 sustained throttle starts with Dr Monstaa pushing
Tornado Shark, median travel matched the original at 60, 120 and 240 Hz
(1.82, 5.59 and 4.50 m). Median damage was 953.5, 1,038.5 and 973.5,
within 10 points of the original. The spread in travel remains.

### Mixed racing

Each setting ran 16 seven-car races per rate on stages 1, 3, 6, 10, 15,
21, 22 and 26, up to 12 seconds each. Two rotating rosters per stage
put every model in the throttle-only seat once. Six default bots drove
the other cars. A directed encounter starts at the first horizontal
transfer and ends when proximity clears or the run ends. An uncaught
transfer counts for that tick alone. Severity is the larger fraction
of either car's full durability dealt to it during the encounter.
These reporting bins have no effect on physics.

| Retention | Encounters | Under 10% | 10 to under 50% | 50 to under 100% | At least 100% | Eliminations, all causes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Original | 746 | 488 | 189 | 31 | 38 | 57 |
| 90% | 742 | 476 | 205 | 39 | 22 | 45 |
| 95% | 729 | 472 | 194 | 30 | 33 | 50 |
| 98% | 740 | 490 | 183 | 31 | 36 | 51 |

At 95%, the counts reaching full durability were 11/170, 5/180, 8/182
and 9/197 at 60, 90, 120 and 240 Hz. Of 729 encounters, 275 involved
transfers on multiple ticks and 201 began after the first four seconds.
The 95% setting keeps more severe hits than 90% while moderating the
extreme tail more than 98% in matched approaches. A handful of severe
hits per rate gives limited evidence about their long-run frequency.
These short races do not measure human driving feel.

In a default build the reports include both `wear95` (diagnostic)
and `playable` (build policy). Comparing the records after removing the
policy label and sorting to ignore worker order gave identical results
for 6,144 ANGLE, 729 DUEL and 64 FINISH records. ANGLE reports combined
damage over the one-second window. DUEL ends with damage taken by the
dominant car and its opponent, respectively. Divide each by its model's
`maxmag` before taking the larger fraction. FINISH ends with the count
of eliminated cars. P99 uses the nearest rank.

```sh
cargo test --locked -p nfm-sim --features legacy-oracle --lib -- report_playtest_ --ignored --nocapture
```
