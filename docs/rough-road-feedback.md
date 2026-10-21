# Rough-road contact/grip investigation

Baseline: `6402203`, protocol 43. No production physics or acceptance bounds were
changed. The experiment restoring Java's contact skin was temporary and reverted.

The subsequent [single-burst cycle trace](rough-road-cycle.md) identifies the
first contact fork and follows its traction deficit through reacquisition.

## What the new probes distinguish

The [previous review](physics-ai-review.md) established a large rough-road rate
difference. These probes separate scalar driving speed, actual wheel velocity,
body travel, power, rough bursts and time spent with full support. Merely matching
`physics.speed` would hide much of the problem.

The full-simulation matrix uses the same five-second, eight-seed Tornado setup as
`rough_road_rate_ensemble_stays_within_twofold_ride_envelope`: a long zero-height
rough tracker, normal controls/power/race updates and held throttle from rest.
There are **no added rough-road support triangles, ramps, walls, AI or other cars**.
It measures grades 3/4 at 20/21/59/120/144/240 Hz. Two exclusions are diagnostic
only: clearing a pending full-support `skid == 2` on entry, and holding power at 98
before each tick. Neither is a proposed runtime change.

```sh
cargo test -p nfm-sim --all-features --lib rough_diagnostics -- --ignored --nocapture --test-threads=1
```

`report_rough_road_feedback` runs the full-simulation matrix.
`report_rough_road_mechanisms` separately holds power constant in movement-only
runs starting at speed 200; those values must not be mixed with from-rest results.
`report_single_rough_kick` runs common-state vertical perturbations for exactly
two source intervals, clipping the last diagnostic step to remove sample-time error.
No further random kicks occur in that short probe.

## Speed reconciliation exposes a gap; removing it does not fix travel

The source has two different speed quantities. Throttle updates scalar `speed`,
including during flight, but ground grip changes the physical wheel velocities
only when the **previous update's `mtouch`** is true. Regaining full support with
`skid == 2` synchronizes scalar speed to the horizontal wheel motion after that
tick's grip step. That reset is meaningful source behavior, not a bad cast.

| Grade | Hz | Normal scalar speed | Normal wheel speed | Scalar with pending reset excluded | Wheel speed with pending reset excluded |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3 | 20 | 195.25 | 184.51 | 211.84 | 203.55 |
| 3 | 120 | 120.55 | 109.01 | 210.81 | 110.53 |
| 4 | 20 | 184.26 | 165.67 | 212.67 | 187.92 |
| 4 | 120 | 100.72 | 87.26 | 211.73 | 90.81 |

All are time-weighted means in authored velocity units. Wheel speed is the
horizontal magnitude of the four-wheel mean velocity. The scalar gap nearly
disappears when pending reset is excluded, but physical speed remains far apart.
Grade-3 five-second forward body travel is 188.68 / 112.85 m at 20 / 120 Hz;
excluding the reset yields 208.46 / 114.91 m. This intervention mostly allows the
requested scalar speed to outrun what the wheels actually achieve.

A concrete 120 Hz grade-3 event at tick-start time 0.641667 seconds has scalar
speed 76.9373 and forward wheel speed 61.5292. Ground grip contributes 3.4591,
then scalar speed becomes 64.9883, matching the wheel speed. Pitch is **zero**.
This rules out slope-projected speed reconstruction as a necessary cause of the
rough-road discrepancy. A pitched-speed compensation would miss this case.

The event log records pre-step scalar speed and post-step scalar/wheel speeds.
Its `net_candidate_speed_loss` includes acceleration/drag and other operations in
that tick; it is not the isolated magnitude of the reset assignment.

## The high-rate run gets less time with ground grip enabled

| Grade | Hz | Full-support fraction | Partial-support fraction | Pending reset candidates | Whole rough bursts |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3 | 20 | 24.875% | 49.375% | 88 | 199 |
| 3 | 120 | 12.563% | 75.208% | 228 | 249 |
| 4 | 20 | 19.625% | 41.375% | 73 | 157 |
| 4 | 120 | 9.458% | 65.063% | 180 | 193 |

Fractions describe the previous-support gate seen by movement; counts total all
eight five-second runs. Burst counts use a cloned production clock to inspect its
actual decision, without consuming simulation RNG or changing the real clock.

With `grip = 20`, a supported 20 Hz tick can change a wheel velocity by 20.7547
units; a supported 120 Hz tick can change it by 3.4591. This is a correct rate
conversion **if support lasts for equivalent physical time**. The measured
high-rate run supplies roughly half as much supported time, distributed across
more brief acquisitions. It cannot transfer the same motion to the wheels.
Much of that time is partial contact, not complete flight: the 120 Hz grade-3
car has some wheel support but no full-support grip for 75% of the run.
Resetting scalar speed then exposes the shortfall. Lower physical speed also
lowers future rough-kick strength, since Java multiplies kicks by `speed / max_speed`.
The contact sequence, traction and roughness therefore feed back into each other.

The partial-contact stabilization timer was checked separately: timer-origin
full-support samples account for at most 0.25% of all samples in the four normal
cases above, and zero at 120 Hz. Its one-tick grant is **not** the dominant
explanation in this ensemble.

## A single kick exposes the stale-support/grip ordering effect

Give all four wheels the same initial vertical velocity of -40 authored units,
starting at the resting height with scalar/forward speed 200. Suppress further
rough bursts through the existing cooldown. At exactly two source intervals
(96.3636 ms):

| Initial support gate | Rate | Body y (cm, down-positive) | Mean vertical velocity |
| --- | ---: | ---: | ---: |
| `mtouch = true` | 20 | 166.9715 | -5.2453 |
| `mtouch = true` | 120 | 153.3199 | -22.5409 |
| `mtouch = false` | 20 | 147.0000 | -26.0000 |
| `mtouch = false` | 120 | 147.0001 | -26.0000 |

The equal airborne cases agree: isolated gravity/translation are not causing this
difference. With old full support still true, positions advance using the upward
velocity, then ground grip pulls vertical velocity toward the flat drive target.
Only afterward does collision establish that the wheels left the ground. At the
coarse rate, one large grip increment absorbs much more of the kick before this
handoff; at the high rate a smaller increment does so. Subsequent unsupported
flight preserves that difference. The initial state deliberately models a kick
with support still latched, rather than asserting that all random bursts hit all
four wheels equally.

This is the source's update ordering coupled to a smaller timestep. Making kicks
weaker globally or applying an extra `dt` to them would obscure it, not derive a
consistent response. One-wheel and diagonal probes additionally exercise partial
support and reconstruction; their height/velocity responses also differ, so the
uniform-kick explanation is not a complete model of every bump.

## The configured rough-road contact-skin exception contributes

Java acquires wheels within five units of a horizontal surface regardless of
vertical velocity. Our configured rough-road path instead releases a separating
wheel inside that skin. Ordinary surfaces already retain Java's acquisition rule.
The exception was previously marked provisional; it changes both support and the
next tick's drive/grip availability.

For one controlled comparison, the global-ground call to
`touches_horizontal_surface` in `movement.rs` passed `true` for `source_skin`,
instead of `step.is_source_step() || !matches!(n22, 3 | 4)`. The zero-height tracker
has no elevated collision plane, so this is the only acquisition site exercised.
No kick, grip, gravity, RNG or reconstruction formulas changed. The file was then
restored. The same full-simulation matrix gives:

| Grade | Hz | Normal wheel speed | Java-skin wheel speed | Normal RMS height | Java-skin RMS height |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3 | 20 | 184.51 | 188.82 | 29.34 | 28.56 |
| 3 | 120 | 109.01 | 133.38 | 9.17 | 31.53 |
| 4 | 20 | 165.67 | 163.34 | 68.75 | 55.28 |
| 4 | 120 | 87.26 | 103.19 | 16.51 | 69.69 |

At 120 Hz, full-support fractions rise to 32.917% and 17.958%; reset candidates
fall to 88 and 86. This is a substantial causal contribution. But actual wheel
speed remains far below 20 Hz. The source skin can also capture a rising wheel
before it moves five centimetres away at very small steps; the isolated 240 Hz
uniform-kick case then fails to launch. Thus restoring acquisition alone is not
qualified as a complete arbitrary-rate solution, even when one ride-height table
looks closer.

## What is established, and what remains

Established for this baseline and cohort:

- The extra rough-road mesh and AI are not required to reproduce the discrepancy.
- Power is not the main cause: holding it at 98 gives grade-3 mean scalar speeds
  196.79 / 120.13 at 20 / 120 Hz, and grade-4 speeds 182.73 / 106.71.
- Changing only speed reconciliation hides a scalar discrepancy while leaving
  most of the travel discrepancy. It is not an adequate fix.
- Prior-support grip gating and contact acquisition materially change traction
  and the response to an identical kick as timestep changes.
- The rough-road-only separating-wheel exception is a measurable contributor.

The experiments do not yet apportion every remaining difference among collision
projection, compression alignment, body reconstruction, and correlated random
bursts. Cross-rate seeds do not imply identical event histories, and eight seeds
are a diagnostic cohort, not a distributional qualification.

The next useful experiment is a **single asymmetric burst through one complete
support-loss/reacquisition cycle**, logging projected wheel positions and grip
transfer at common times. Compare Java-skin acquisition and the configured release
as two explicit models. Any eventual adaptation must preserve a coherent balance
between kick response, support and traction; it must not grant extra speed, delete
valid resets, or add a special multiplier merely to pass a landing/height test.

[Full feedback measurements](measurements/rough-road-feedback-2026-10-21.csv)
retain normal and temporary Java-skin results. The production baseline remains
unchanged, and rough-road cross-rate qualification remains open.
