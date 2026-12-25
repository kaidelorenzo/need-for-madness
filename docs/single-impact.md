# Single-impact playtest

Drive Dr Monstaa on stage 1 with Tornado Shark, Mighty Eight, Radical One
and Masheen at 120 Hz. The three commands select the single-impact prototype,
the regular game and the [approach guard](separating-car-contact.md), respectively.

```sh
cargo run --locked -p nfm-game --features nfm-sim/single-impact -- examples/races/car-impacts.toml
cargo run --locked -p nfm-game -- examples/races/car-impacts.toml
cargo run --locked -p nfm-game --features nfm-sim/approach-guard -- examples/races/car-impacts.toml
```

Each build uses a distinct race agreement hash. If both features are enabled,
including with Cargo's `--all-features`, single impact takes precedence.
The source reference step always retains the original response.

## What counts as an impact

The first directed collision pass that finds overlapping wheel probes gets
the complete original response. All qualifying pairs in that pass still
exchange momentum in Java order. Damage coefficients are unchanged. A light
first touch can use up the impact even if it does zero damage.

While contact persists, either direction can report contact and apply sustained
lift. Both directions skip the horizontal transfers, reverse lift and associated
damage. There is no separate horizontal pushing force in this prototype.
Check whether a glancing hit leaves cars sliding through each other and whether
sustained ramming feels too weak.

One full collision pass with no eligible overlap in either direction rearms
the pair. This uses the existing speed-dependent wheel envelope, so a brief
loss of probe contact can count as separation even if the models still look
close. A different opponent always has its own impact. The lower roster slot
stores the contact bits in rollback state. Each tick rebuilds them from scratch.

## Uncompensated damage

```sh
cargo test --locked -p nfm-sim --lib report_single_impact_distribution -- --ignored --nocapture
```

Each row summarizes 1,920 neutral flat-floor encounters. The measure is the
sum of both cars' contact damage over one second, including any re-entry.
The source row uses 21 Rust source steps checked against Java fixtures.
These are synthetic comparisons without AI, race destruction or repair.

| Response | Zero damage cases | Median | 90th | 95th | 99th |
| --- | ---: | ---: | ---: | ---: | ---: |
| Source | 71 | 2,658 | 6,856 | 9,454 | 14,993 |
| Regular 21 Hz | 75 | 2,586.5 | 6,782 | 9,886 | 13,484 |
| Regular 120 Hz | 79 | 2,501.5 | 5,959 | 8,343 | 19,919 |
| Approach guard 120 Hz | 79 | 2,336.5 | 5,959 | 7,594 | 12,883 |
| Single 21 Hz | 92 | 1,074 | 5,332 | 7,157 | 10,073 |
| Single 60 Hz | 97 | 910 | 4,157 | 6,378 | 9,106 |
| Single 120 Hz | 98 | 762 | 3,818 | 5,939 | 8,835 |
| Single 240 Hz | 98 | 774 | 3,874 | 5,949 | 9,620 |

Dr Monstaa approaches each of the five playtest cars. The sixth matchup
reverses the Tornado Shark pairing. Each uses four approach speeds, four
target speeds, five lateral offsets and four initial gaps. See
[the individual traces](dr-monstaa-impacts.md) for examples of why early
sampling changes the first exchange.

At 120 Hz, matching the source median would require about 3.5 times the
observed damage, while matching the 95th percentile would require about
1.6 times. A uniform multiplier on final damage cannot match both.
