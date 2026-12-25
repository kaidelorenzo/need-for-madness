# Repeated car impact playtest

Run the same offline race as Dr Monstaa with one policy at a time. The
[first two experiments](#filtering-follow-up-transfers) after the regular
build keep the original detection radius.

```sh
cargo run --locked -p nfm-game -- examples/races/car-impacts.toml
cargo run --locked -p nfm-game --features nfm-sim/relative-impacts -- examples/races/car-impacts.toml
cargo run --locked -p nfm-game --features nfm-sim/outward-impacts -- examples/races/car-impacts.toml
cargo run --locked -p nfm-game --features nfm-sim/cap-contact-radius -- examples/races/car-impacts.toml
cargo run --locked -p nfm-game --features nfm-sim/multi-impact -- examples/races/car-impacts.toml
```

The `multi-impact` feature enables all three switches. Any subset can be
selected with comma-separated `nfm-sim/` feature names.

- **Clear** (`clear-dominance`) clears the directed dominance flag on leaving
  the center-distance broad phase. The next entry recomputes dominance.
- **Cap** (`cap-contact-radius`) limits the speed contribution to the probe
  radius to its value on first overlap. The radius can shrink and recover up
  to that limit. Each dominant car remembers the entry value per opponent in
  rollback state. The limit expires on loss of dominance or when all probes
  clear the unmodified envelope. This also limits growth from new driving
  inputs during overlap. It cannot distinguish the source of acceleration.
- **Guard** (`opening-guard`) skips a new impulse and its damage only when
  both the mean horizontal velocity and the wheel pair's horizontal velocity
  indicate separation along the center line. Zero retains the original
  exchange. Overlap credit and sustained lift remain active.

No damage coefficients or timers change. Each effective policy has its own
race agreement hash. When multiple features are enabled, the first available
policy wins in this order — [single-impact](single-impact.md),
[approach guard](separating-car-contact.md), outward, relative, then the
combination of switches above. The reference step remains unchanged.

## Filtering follow-up transfers

Both experiments leave the first directed collision pass intact, including
all wheel pairs. Subsequent passes for the same two cars use the filter
until a full tick passes without wheel contact. The pair history is part of
rollback state. There is no cooldown or tick-rate multiplier.

On each horizontal axis, Java adds `push` to the target wheel and subtracts
`reverse` from the attacking wheel. The change in target speed relative to
attacker speed is therefore `push + reverse`, using the clamped values.

- **Relative** skips a transfer when this change is exactly zero. For example,
  with `push = 300` and `reverse = -300`, both wheels gain 300. The original
  code can charge both for damage while leaving their relative speed intact.
- **Outward** also skips a change pointing back toward the attacker along
  that axis. When the centers line up on an axis either direction is allowed.
  This checks the proposed impulse, so a wheel already moving away can
  still get a separating push.

A rejected transfer also skips its damage, reverse lift and random draws.
Contact credit and the ongoing lift still apply. The test is local to one
wheel pair and axis. Equal shifts can change motion relative to other
wheels, and the line between centers can differ from the contact normal.

| Hz | Relative P99 | Outward P99 | Relative maximum | Outward maximum | Relative speed | Outward speed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 21 | 13,484 | 12,878 | 44,351 | 18,551 | 6.02 | 5.67 |
| 60 | 13,774 | 11,855 | 37,447 | 28,613 | 1.68 | 1.62 |
| 120 | 15,390 | 12,883 | 70,140 | 32,094 | 1.00 | 0.93 |
| 240 | 38,800 | 13,801 | 61,189 | 22,255 | 0.19 | 0.06 |

Relative preserves the median and P95 at 120 Hz. Its 240 Hz P99 exceeds
the regular 24,196. Outward controls the worst spikes more consistently,
but sharply reduces eliminations in races. Neither restores the source
forward rebound. Both remain experiments.

See the [collision radius study](car-contact-radius.md) for the unit conversion,
straight-pass geometry and wider glancing encounters. Both filters matched
every regular first-contact decision in 1,224 glancing starts per rate at
21, 60, 120 and 240 Hz.

## Measurements

The [tick-rate study](impact-rates.md) isolates entry geometry and follow-up contacts.

```sh
cargo test --locked -p nfm-sim --lib report_repeated_impacts -- --ignored --nocapture
cargo test --locked -p nfm-sim --lib report_glancing_envelopes -- --ignored --nocapture
```

The [same 1,920 Dr Monstaa encounters](single-impact.md) run for one second
of damage accounting, including both cars. The source row uses the Rust
source step checked against Java fixtures. The individual scenarios are
synthetic and exclude race destruction, repairs and AI.

The fixed 20 column sums damage for the 20 worst regular 120 Hz starting
conditions, all against Masheen. Percentiles and maxima are recomputed for
each build. The speed column measures the median change in longitudinal
center gap per second roughly 150–200 ms after first contact. Positive means
the target gains forward distance on the attacker. It does not measure
lateral motion or prove physical separation. Rise is the median of the larger
of the two center rises within roughly half a second. Motion comparisons use
the 1,891 cases with contact in both the source and 120 Hz runs.

The PAIRED rows compare each start against that same start at the source
step. Error columns are the 90th percentile of absolute differences.
Damage includes misses. Motion uses only paired contacts. The last column
counts disagreements about whether the target gains longitudinal distance
over the observation window. It does not measure full 3D separation.

| Policy | Damage error | Speed error (m/s) | Different gap trend |
| --- | ---: | ---: | ---: |
| Regular 21 Hz | 776 | 12.03 | 132 / 1,885 |
| Regular 60 Hz | 1,421 | 29.78 | 453 / 1,891 |
| Regular 120 Hz | 1,533 | 33.60 | 517 / 1,891 |
| Relative 120 Hz | 1,520 | 34.20 | 527 / 1,891 |
| Outward 120 Hz | 1,512 | 33.60 | 529 / 1,891 |
| Regular 240 Hz | 1,621 | 36.25 | 558 / 1,891 |

Neither follow-up filter consistently improves both damage and motion.
The regular build retains Java's full wheel response.

| 120 Hz unless marked | Median | P95 | P99 | Maximum | Fixed 20 | Speed (m/s) | Rise (cm) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Source | 2,658 | 9,454 | 14,993 | 47,323 | 273,661 | 4.98 | 28.0 |
| Regular | 2,501.5 | 8,343 | 19,919 | 127,686 | 1,155,259 | 1.12 | 46.0 |
| Relative | 2,501.5 | 8,343 | 15,390 | 70,140 | 603,942 | 1.00 | 46.0 |
| Outward | 2,455.5 | 7,886 | 12,883 | 32,094 | 354,389 | 0.93 | 41.3 |
| Clear | 2,508 | 7,860 | 19,919 | 127,686 | 1,140,488 | 0.68 | 45.9 |
| Cap | 2,508 | 8,206 | 21,720 | 59,280 | 640,104 | 0.98 | 43.5 |
| Guard | 2,405 | 7,871 | 14,347 | 61,624 | 658,095 | 0.29 | 39.4 |
| Clear + cap | 2,524 | 7,726 | 21,720 | 59,280 | 640,104 | 0.57 | 43.2 |
| Clear + guard | 2,410.5 | 7,739 | 14,347 | 61,624 | 658,095 | 0.13 | 39.4 |
| Cap + guard | 2,388.5 | 7,873 | 14,405 | 59,177 | 498,542 | 0.04 | 39.4 |
| All | 2,410 | 7,699 | 14,405 | 59,177 | 498,542 | −0.03 | 39.4 |

| Hz | Regular P99 | All P99 | Regular maximum | All maximum | Regular speed | All speed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 21 | 13,484 | 13,484 | 60,894 | 33,504 | 5.98 | 5.21 |
| 60 | 14,335 | 11,457 | 100,580 | 31,352 | 1.73 | 0.95 |
| 120 | 19,919 | 14,405 | 127,686 | 59,177 | 1.12 | −0.03 |
| 240 | 24,196 | 14,644 | 78,589 | 46,325 | 0.31 | −0.97 |

At 21 Hz six additional source encounters missed contact, leaving 1,885
paired motion samples. All damage summaries include misses.

The cap alone preserves typical damage and rebound most closely relative to
the regular 120 Hz build, but increases P99. The combined changes improve P99
and reduce the worst observed spikes while weakening forward rebound further.
The 20 selected crashes still produce 82% more combined damage than the
same starts at the source step. This experiment leaves the default unchanged.

## Seven-car race openings

Run the regular build and repeat with each feature listed above. The second
command shows the radius cap example.

```sh
cargo test --locked -p nfm-content --test impact_pack report_impact_minute -- --ignored --nocapture
cargo test --locked -p nfm-content --test impact_pack --features nfm-sim/cap-contact-radius report_impact_minute -- --ignored --nocapture
```

Each build runs 32 matched starts per rate. Stages 21 and 22 use their NFM2
campaign rosters. Stages 1 and 26 use a fixed mixed pack with Masheen and
Dr Monstaa. Each stage uses seeds 0–3 with either Dr Monstaa or Tornado Shark
in the player slot. The player holds throttle without steering. Six AI drivers
run normally. The simulation stops at a race decision and retains that result
for subsequent observations.

Eliminations are cumulative totals out of 224 starting cars. The first numeric
column is the 21 Hz comparison. All other columns use 120 Hz. Repairs count
all cars and checkpoint totals count only bots. Both are measured at 60 seconds.

| Build | 21 Hz at 4 s | 4 s | 20 s | 60 s | Added after 4 s | Repairs | Bot checkpoints |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Regular | 27 | 44 | 50 | 72 | 28 | 9 | 489 |
| Relative | 7 | 19 | 37 | 64 | 45 | 31 | 532 |
| Outward | 5 | 7 | 9 | 11 | 4 | 23 | 669 |
| Clear | 18 | 39 | 57 | 65 | 26 | 13 | 483 |
| Cap | 10 | 16 | 30 | 40 | 24 | 20 | 589 |
| Guard | 9 | 18 | 25 | 35 | 17 | 21 | 606 |
| All | 5 | 5 | 11 | 16 | 11 | 29 | 659 |

At 21 Hz the regular, relative and outward builds lost 48, 18 and 15 cars
respectively by 60 seconds. At 120 Hz relative reduced opening losses by 25
but there were 17 more losses over the remaining 56 seconds than in regular.
Outward lost only four more cars after the opening. The 21 Hz build is a
low-rate comparison using the continuous solver, separate from the source
step used for the two-car reference.

The cap removes 28 opening eliminations while the next 56 seconds show only
four fewer eliminations than regular. More cars survive to face those later
hits, so similar counts do not imply identical risk per car. All three rules
together substantially reduce losses throughout the minute. These are
controlled Rust playtests. They do not establish a Java elimination target
or measure human driving feel.
