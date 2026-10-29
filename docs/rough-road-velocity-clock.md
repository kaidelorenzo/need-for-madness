# Rough-road velocity targets and sampling clock (historical experiment)

**Current status:** probabilistic sampling was removed after `da0f34a`.
The supported wheel loop now performs all four ordered source assignments, with
unscaled velocity targets and no extra sampling draw. Grip remains interleaved
with those assignments exactly as in Java. Matching average event frequency was
not sufficient justification for changing that grouping and overwrite behavior.
The baseline has no replacement sampling model. A later, separately configurable
[complete-burst scheduling experiment](scheduled-roughness.md) preserves grouping
while spacing groups in time. Alternatives must be separately opt-in; see [the adaptation criteria](physics-testing.md#adaptation-criteria).

The observations below describe the earlier sampling experiment, not the current
runtime. The removal revision used content fingerprint v50 / protocol 97.

## Removal observations

The existing drive-speed handoff is retained. In the five-second, eight-seed
grade-3 report, physical horizontal speed changes from 177.25 to 92.59 at 120 Hz
when thinning is removed; default21 changes from 195.80 to 198.86. Body-lift RMS
changes from 13.54 to 17.78 cm at 120 Hz, versus 29.84 cm at default21.
These substantial changes expose remaining frame dependence in the original
rough response. They are not used to select another sampling probability or
reintroduce thinning. This is a source-faithful baseline, not completed arbitrary-
rate rough-road adaptation.

`a_supported_rough_update_preserves_the_ordered_source_burst` runs the real
`bumproad` model at 21/60/120/240 Hz and verifies equal resulting wheel rates and
RNG state between baseline and adapted paths for a supported rough update.
The body-motion and replay regressions remain enabled.

## Historical implementation

Physics revision following `a8737d2`, content fingerprint v48 / protocol 95.
This addresses the report that the green rough road appears inactive at 120 Hz.
The existing experimental flag contains the rate-aware sampling; the ordinary
source path and native source update retain their original behavior.

The [matched-burst traction investigation](rough-road-reacquisition.md) now
isolates an additional speed-reconciliation timing problem. It also corrects
the simple total-grip-time hypothesis: continuous high-rate road gets comparable
actual grip-enabled time, but substantially more reset events.

## Source intent and the error

The green center of `bumproad.rad` is surface grade 3. In
[Mad.drive L836–L841](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836),
Java chooses a wheel and **assigns** an upward velocity based on a random sample,
current speed, maximum speed and bounce coefficient. Grade 4 uses a stronger
coefficient. The assignment happens inside the four-wheel supported-grip loop.
It is not an acceleration increment accumulated over time.

The experiment incorrectly multiplied this assigned velocity by the timestep.
At 120 Hz the target became about 17.3% of its authored value. Movement then
integrated the reduced velocity using elapsed time as well. More frequent
assignments did not add the missing velocity back: assignment overwrites state.
The resulting body motion was almost imperceptible.

## The two clocks now have separate roles

- **Strength:** assign the original velocity target. Do not multiply it by dt.
- **Frequency:** at higher rates, retain each source sampling opportunity with
  probability `h`, where `h = source_updates_per_second / tick_hz`. There are
  still four opportunities per supported update, so expected attempts per
  supported second remain approximately four times the source update frequency.
  At `h >= 1` every opportunity samples, retaining the original coarse behavior.

Frequency uses the existing `PhysicsRandom::adapted_random` helper, not the
source's digit-cycling `random` directly. The latter only returns decimal tenths,
which would quantize a probability such as 0.173 into the wrong event frequency.
All sampler state already belongs to the rollback snapshot; no new clock,
substep, random stream, timer or configurable coefficient is added.

The original target formula, wheel selection, full-support gate and loop order
remain. At the exact authored interval (`h = 1`) no additional probability draw
occurs. Below the source frequency the original four-opportunity update is
retained rather than generating hidden source-rate physics updates.

## Measurements and unresolved differences

Five-second full-simulation ensembles, eight seeds, held throttle from rest,
normal power/race updates, Tornado, long flat rough tracker. Values are body lift
RMS in cm and mean scalar speed in authored units; these are not landing bounce
heights or measurements of physical wheel speed.

| 120 Hz case | Grade 3 lift RMS | Grade 3 mean speed | Grade 4 lift RMS | Grade 4 mean speed |
| --- | ---: | ---: | ---: | ---: |
| Previous scaled target | 1.05 | 189.5 | 1.80 | 175.6 |
| Unscaled target, still sample every tick | 12.76 | 111.3 | 22.19 | 91.6 |
| Unscaled target and supported-time sampling | 6.59 | 146.7 | 12.16 | 127.5 |

The middle row is a causal trial, not the retained runtime. It demonstrates why
restoring strength alone does not address the increased number of opportunities.
The retained frequency adjustment is about event timing, not tuning a multiplier
to obtain one of these heights.

**This is a partial fix, not rough-road parity.** Default21 still gives grade-3
27.71 cm RMS / speed 203.2, versus 6.59 / 146.7 at default120 and 5.35 / 120.3 at
240. Grade 4 gives 58.47 / 185.2 at default21 versus 12.16 / 127.5 at default120.
High-rate rough-road traction, settling and speed reconciliation remain useful
next investigations. Restoring the source velocity target should not be undone
just because those coupled differences become more apparent.

## Regression and validation

`rough_road_still_perturbs_body_motion_at_high_tick_rates` runs the real authored
`bumproad` model from a supported speed-200 state, for 0.4 seconds across eight
seeds, at 120/21/60/240 Hz. It requires wheel kicks to exceed one authored grip
correction and visible body lift to exceed the existing 5 cm contact skin. This
is a presence check, not a fitted Java bounce-height tolerance. Every trajectory
also replays exactly from its snapshot.

Before the fix the reported 120 Hz case fails with peak wheel lift only 9.93,
below the authored grip correction of 20. The test passes with the retained
changes. It does not claim that all wheels have separated whenever the body
origin moves upward.

The complete simulation suite retains 14 known failures, with 201 passed and
45 ignored; no assertions were weakened. Rough recovery and seeded rollback
checks pass. The 20,208-row landing/ramp matrix still has zero experimental motion alarms
and zero nonfinite states, with ordinary-path rows unchanged. Its existing
neutral-slanted first-rebound classification failure remains enabled; passing
rough presence checks does not establish equivalent handling. Strict Clippy and
protocol checks also pass.

```sh
cargo test -p nfm-sim --lib rough_road_still_perturbs -- --nocapture
cargo test -p nfm-sim --lib report_rough_road_rate_ensemble -- --ignored --nocapture
cargo test -p nfm-sim --lib rough_road_motion_and_random_stream_replay
```
