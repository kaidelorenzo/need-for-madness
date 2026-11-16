# Reducing only the added negative-compression response

The [opposing-channel scope retest](opposing-stretch-investigation.md) adds a
limited sign condition to the negative-strain branch. It retains the quarter-
strength landing benefit but still leaves near-overturns on the dirt ramp.


This investigation tests the suggestion to use the least additional rotation
that retains a single initial rise. It adds a test-only strength scope to the
current response and the two minimal curves. It changes no runtime/default
setting or simulation agreement; v107 / wire 146 remain unchanged.

## What strength means

For a negative-compression pair, let `source` be the original compression
candidate and `extended` the corresponding stretch candidate:

```
result = source + strength * (extended - source)
```

Positive/zero compression is unchanged. Strength zero returns the source
candidate exactly; strength one returns the existing extended candidate exactly,
without interpolation roundoff. The strengths tested are 0, 1/32, 1/16, 1/8,
1/4, 1/2, 3/4 and 1.

This scales the **signed addition**, not the whole car's rotation, gravity or
restitution. For the simple curves, source and extended directions agree. The
current geometric policy can change direction, so an intermediate signed blend
can also cancel some of the source minimum. That is an explicit property of
this diagnostic interpolation, not an added minimum-angle repair.

An active integration check verifies that zero strength reproduces every
compression snapshot exactly across the three saved controls at 21/120 Hz,
including damage, RNG and other state. Separate component checks qualify exact
endpoints, the signed interpolation and scoped restoration after unwinding.

## Lower strength retains the useful effect

The matched-approach sweep contains nine setups, four rates (21, 60, 120 and
240 Hz), three response curves and eight strengths: 864 trajectories. Starting
states immediately before contact are restored from the compression control.

For the **current bounded response**, quarter strength is the lowest sampled
strength that retains one initial mean-channel upward reversal in all nine
setups at all four rates. Eighth strength still has separate rises in the two
saved combined-angle controls at the higher rates. This brackets a useful
coarse test range; it is not a universal minimum or a fitted transition value.

| Current response strength | 75 cm fall: last initial reflection at 120 Hz | 20 m fall: last initial reflection at 120 Hz | Initial rises in those two controls |
| --- | ---: | ---: | ---: |
| 0 | 408 ms | 550 ms | 2 / 2 |
| 1/16 | 358 ms | 467 ms | 2 / 2 |
| 1/8 | 317 ms | 375 ms | 2 / 2 |
| 1/4 | 258 ms | 242 ms | 1 / 1 |
| 1/2 | 192 ms | 150 ms | 1 / 1 |
| 1 | 142 ms | 108 ms | 1 / 1 |

In the large-fall control's first 100 ms, accumulated roll/pitch travel changes
from about **13.0° / 99.1°** at full strength to **3.0° / 75.5°** at quarter
strength. Compression alone gives **2.1° / 71.0°**. Thus there is substantially
less additional rotation while the selected controls retain one initial rise.
There remains a longer wait for the last reflection; one rise does not imply
immediate or necessarily natural-looking rebound timing.

## Why ramps acquire extra roll

An identical-input operator experiment follows a compression-only dirt-ramp
trajectory (model 29, Tornado Shark, 120 Hz, entry speed 100). At each saved
update it separately evaluates quarter/full stretch and records the wheel-pair
inputs and increments. Neither counterfactual alters the next saved input.

At the first added roll event, update 135 (zero-based):

- All four outgoing channels point upward: approximately
  `[-62.19, -45.37, -47.79, -47.97]`.
- The front roll pair's free shortening is −0.00103; after slope/contact
  contribution its combined shortening is −0.04262.
- The source front/rear roll candidates are approximately +0.173° / −0.173°.
- Full stretch raises the front candidate to +0.585°, while the rear remains
  −0.173°. Source strongest-pair selection chooses the larger front turn.
- Quarter strength instead gives +0.276° from exactly those same inputs.

By update 155 on that same compression trajectory, the full front candidate
is about +7.481°; quarter strength gives +2.000°, with the source candidate still
about +0.173°. The four outgoing channels still all point upward.

The negative-compression addition is therefore not specific to a pending
wheel descending against three rebounding wheels. Unequal upward slope-driven
motion can stretch an edge too. The general strain response amplifies that
motion, and strongest-pair selection converts the imbalance into chassis roll.
The closed-loop ramp controls confirm that unwanted overturns persist even
with the smaller increments. This is evidence about the extension, not proof
that Java's ramp data or strongest-pair rule is itself a bug.

## The remaining ramp tradeoff

Three authored ramps, four rates and two entry speeds give 24 approaches per
curve/strength (576 trajectories in total). For the current response:

| Strength | Overturned approaches out of 24 |
| --- | ---: |
| 0 | 0 |
| 1/32 | 0 |
| 1/16 | 0 |
| 1/8 | 4 |
| 1/4 | 8 |
| 1/2 | 8 |
| 1 | 8 |

The tested coarse strengths that preserve the two saved high-rate single rises
do not eliminate the ramp overturns. A lower increment can still accumulate
into excessive rotation. Reducing strength helps the landing response, but
alone does not distinguish the useful mixed landing from this all-upward case.

## Broader neutral grid and non-monotonic behaviour

The 721-case grid at 21/120 Hz is also rerun at eighth, quarter and half strength.
At 120 Hz, the counts of multiple initial mean-channel rises are:

| Current response strength | Cases out of 721 |
| --- | ---: |
| 0 | 249 |
| 1/8 | 241 |
| 1/4 | 2 |
| 1/2 | 70 |
| 1 | 5 |

All initial reflections complete in the reduced-strength runs and their shared
motion observer raises no alarms. These counts are descriptive, not a gameplay
fitness score: not every extra mean-channel rise is the reported ghost bounce.
The broad grid includes changed approach motion, whereas the selected landing
sweep matches the pre-contact state.

At fixed pair inputs, each signed addition scales linearly. The selected axis
can nevertheless change its winning pair at those same inputs as strength
changes. The full trajectories also change subsequent pose, contacts, timings
and pair selection. Consequently there is no basis for binary-searching one global gain
under the assumption that more strength always means fewer separated rises.

## Conclusion and next step

Quarter strength is a promising **empirical playtest candidate** for the current
response, not a mathematically determined constant or a universal minimum. The
sweep supports decreasing the addition instead of demanding the fastest final
wheel arrival. It also identifies a separate remaining problem: the general
extension acts strongly on unequal upward ramp motion.

Runtime remains unchanged pending a deliberate choice of that compromise. The
next investigation should distinguish those source-shaped pair motions without
assuming that all negative strain needs the same extra turn, or silently adding
a landing timer, a fourth collision or a new reconstruction model.

## Reproduction

```sh
cargo test -p nfm-sim --all-features --lib stretch_strength -- --include-ignored --nocapture
```

The four reports write these files under the system temporary directory:

- `nfm-stretch-strength-landings.csv` and `nfm-stretch-strength-ramps.csv`.
- `nfm-stretch-strength-operator.csv` for identical-input pair attribution.
- `nfm-stretch-eighth-grid.csv`, `nfm-stretch-quarter-grid.csv` and
  `nfm-stretch-half-grid.csv`.

The normal suite passes 646 active simulation unit tests and 36 integration
tests, with 148 ignored tests. The four reports were explicitly run as well.
Strict all-target/all-feature simulation Clippy, formatting and whitespace
checks pass. No source behaviour or previously recorded v107 AI regressions
are changed or requalified by the test-only scopes.
