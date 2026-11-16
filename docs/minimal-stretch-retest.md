# Minimal negative-compression retest

The [subsequent strength investigation](stretch-strength-investigation.md) scales
only the added turn. Quarter strength retains the saved single-rise behaviour
with less rotation, while identical-input traces explain a remaining ramp case.


This retests stretch in a small, general form, with no landing phase, three-hit
counter, upward-motion gate or replacement chassis reconstruction. It does not
change runtime settings/defaults or v107 / wire 146 agreement. The candidates
are scoped to tests and remain available for further investigation.

## The two minimal rules

Let `q` be the existing normalized squared-shortening scalar, `h` the existing
elapsed authored time, and `source` the unchanged compression candidate.
Positive/zero shortening returns `source` exactly. For negative shortening:

```
mirrored:   angle = asin(sqrt(clamp(-q, 0, 1)))
reciprocal: angle = atan(sqrt(-q))
turn = sign(source) * max(abs(source), degrees(h * angle))
```

The mirrored rule applies Java's positive compression curve to the magnitude
of negative compression. The reciprocal rule uses the current stretch curve
but removes the extra geometric policy. Both retain the source minimum turn,
direction, equal-channel guard, pair arbitration, individual contact impulses
and temporary-probe lifetime. Existing base timestep adaptations stay intact;
this simplifies only the optional negative-compression addition.

Neither candidate uses the transverse-travel limit, the compression-to-stretch
crossing fraction, the projection permission or its stretch-specific direction.
They apply generally to negative compression, not only to a three-up/one-down
pattern. No fitted gains or new time constants are introduced. The mirrored
curve inherits the compression curve's saturation at 90° per authored unit;
that is not a newly fitted angle cap.

The reciprocal control separates the negative curve choice from removing the
current geometric policy. It does not isolate individual parts of that policy:
removing the geometric limit also removes its stretch-direction choice.

## Saved landings from matched approaches

Each policy restores the identical compression snapshot immediately before
first contact. This prevents changed free-flight rotation before the landing
from confounding the comparison. Nine landing setups are observed at 21 and
120 Hz, with compression, current stretch and both simple candidates: 72 runs.

For the saved 20 m Tornado Shark fall at 120 Hz:

| Response | Last initial reflection after first contact | Initial mean-channel upward reversals | Pitch travel during the first 100 ms |
| --- | ---: | ---: | ---: |
| Compression | 550 ms | 2 | 71.0° |
| Current stretch | 108 ms | 1 | 99.1° |
| Simple mirrored | 92 ms | 1 | 129.4° |
| Simple reciprocal | 100 ms | 1 | 104.8° |

The 75 cm saved fall similarly changes from 408 ms with compression to
108 ms with simple mirrored or 100 ms with simple reciprocal. Current stretch
takes 142 ms. Both candidates therefore retain the useful last-wheel effect;
it does not require the accumulated refinements to exist.

However, the extra rotation remains. In the 75 cm control, initial roll travel
increases from 2.1° with compression and 3.4° with current stretch to 57.4° with
the simple mirror and 46.2° with simple reciprocal. In the large-fall control,
the simple candidates' reported peak centroid rises are about 326/447 cm,
compared with 721 cm for current stretch. These are observations, not targets
used to tune either formula. Flat equal-channel controls remain unchanged.

The initial angular window is two authored updates: 95 ms at 21 Hz and 100 ms
at 120 Hz. Last initial reflection means every channel has reflected at least
once; it is distinct from requiring four current contacts. Mean-channel reversal
counts are not a direct measurement of every visible body movement. The report
also retains physical-angle and centroid timelines separately from the rendered
body follower.

## Authored ramps

Three original ramp models (IDs 26, 28 and 29), two rates (21/120 Hz) and two entry
speeds (100/282 source units) provide 12 straight throttle approaches per policy.

| Response | Overturned approaches out of 12 |
| --- | ---: |
| Compression | 0 |
| Current stretch | 4 |
| Simple mirrored | 8 |
| Simple reciprocal | 7 |

The maximum observed rotation step across those controls is about 15.6°,
29.4°, 64.4° and 45.9° respectively; those maxima include the 21 Hz controls.
The shared existing threshold classifies a control as overturned when its
physical pitch/roll reaches 90° or the source capsized flag is set. These are
repeatable ramp differences, not an argument that every change from Java is bad.

## Broad neutral landing grid

The existing 721 Java-backed initial-condition cases run at both rates. The
current response and both candidates each have compression controls restored
from the same initial setup. All repeated compression-control CSV rows are
identical. Unlike the selected landing report, this grid does not force a
matched pose immediately before contact: changed approach rotation is included.

At 120 Hz, the number of cases with more than one mean-channel upward reversal
before all channels have first reflected is:

| Response | Cases out of 721 |
| --- | ---: |
| Compression | 249 |
| Current stretch | 5 |
| Simple mirrored | 106 |
| Simple reciprocal | 93 |

All cases complete the initial reflections within the observation interval.
A second mean-channel rise is **not automatically the reported ghost-bounce
bug**. These counts characterize different event sequences; they are not a
fitness score or an acceptance requirement for arbitrary-rate physics.

The shared motion observer raises alarms in 47 of the simple mirrored 21 Hz
runs, versus zero for the other three responses. It raises none at 120 Hz for
any response. In particular, absence of an alarm does not establish acceptable
cumulative rotation: the 100 ms angular and ramp measurements remain important.

## Result and next bounded question

The simple addition does get the remaining wheel to rebound sooner. Removing
the refinements does not, by itself, remove the excessive-rotation issue, and
using the current reciprocal curve alone does not resolve it either.

Retain both minimal rules as diagnostic references; do not replace the current
runtime rule based only on the two improved saved falls. The next useful
comparison is an individual excessive-turn event at identical operator inputs:
separate the negative-strain magnitude, source direction, geometric permission
and strongest-pair selection. This will identify what produces the rotation
without adding another fitted gain or rebuilding model.

## Reproduction

```sh
cargo test -p nfm-sim --all-features --lib simple_stretch -- --include-ignored --nocapture
```

The three active component tests qualify curve/clock/minimum behaviour and
scoped restoration. Three explicitly run reports write, under the system
temporary directory:

- `nfm-simple-stretch-landings.csv` and `nfm-simple-stretch-timeline.csv`.
- `nfm-simple-stretch-ramps.csv`.
- `nfm-current-stretch-grid.csv`, `nfm-simple-stretch-grid.csv` and
  `nfm-simple-reciprocal-grid.csv`.

The normal suite passes 644 active simulation unit tests and 36 integration
tests, with 144 ignored tests. Strict all-target/all-feature simulation Clippy,
formatting and whitespace checks pass. Passing the diagnostic reports means
that the measurements completed, not that either candidate met a gameplay goal.
The previously recorded v107 AI regressions are not changed or requalified by
this test-only work.
