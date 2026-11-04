# Landing rotation and contact comparison

The joint comparison does not support a global physical-rotation slowdown. The
previous pitch-only threshold overstated what was known about whole-car
flattening. A car can have nearly zero pitch and still be substantially rolled.
The body-follower time correction remains justified independently; this
investigation changes no runtime physics or model following.

## Measurements

Four neutral Tornado falls share mean initial downward wheel velocity 125 and
forward velocity 240, in source units per authored update:

| Case | Initial roll / pitch | Front/rear velocity spread | Lowest initial probe gap |
| --- | --- | ---: | ---: |
| Near-flat | 0° / 5° | 0 | 6 cm |
| Steep | 0° / 55° | 0 | 6 cm |
| Combined, uniform | 20° / 65° | 0 | 75 cm |
| Combined, uneven | 20° / 65° | 30 | 75 cm |

A spread of 30 means front rates 95 and rear rates 155. Controls remain neutral.
The floor has no terrain trackers. Damage polygons are omitted to match the
independent native harness; this isolates chassis/contact motion rather than
qualifying deformed cars or car-to-car collisions. Physical tilt means the angle between the
car's up axis and world up: `acos(cos(roll)*cos(pitch))`. Model tilt uses the
followed body angles in the same expression. Neither is pitch alone.

The pinned native Java runner records physical and model angles, origin height,
all four wheel rates and both contact latches for 21 authored updates per case.
Rust's source-step path matches every recorded field within arithmetic roundoff.
The timeline report extends the source replay to two seconds and compares runtime
21/60/120/240 Hz. Extra 21/120 Hz runs disable Java fixes, and one 120 Hz run
disables experimental scaling, to separate rate effects from option effects.

Times start at the common pre-impact state. Java samples every 48.18 ms, so a
crossing first observed at one sample happened somewhere after the preceding
sample. For example, the uneven case's half-tilt crossing is bracketed by
48.18–96.36 ms in Java and 41.67–50.00 ms at 120 Hz. These intervals overlap;
comparing endpoint timestamps alone is not a continuous angular-speed measurement.
The near-flat case already starts at the 5° band, so its small threshold crossings
are not a useful headline comparison.

## Straight tilted landing: close, expected stagger

For the steep case, first observations are:

| Measurement | Native Java | Runtime 21 Hz | Runtime 120 Hz | Runtime 240 Hz |
| --- | ---: | ---: | ---: | ---: |
| Physical tilt ≤5° | 48.18 ms | 47.62 ms | 50.00 ms | 45.83 ms |
| Model tilt ≤5° | 144.54 ms | 142.86 ms | 158.33 ms | 154.17 ms |
| Last initially falling wheel reflects | 96.36 ms | 95.24 ms | 91.67 ms | 91.67 ms |

Java's rear pair reflects first, and its physical pitch becomes 3° in that same
update. Its front pair reflects in the following authored update. Thus physical
flattening before every channel has rebounded is native behavior, not evidence
of a delayed-force bug. The corrected model follower retains the visible settling
interval rather than making it catch up on each fine tick.

## Combined angles: contact grouping changes the response

The uneven case has different behavior:

| Measurement | Native Java | Runtime 21 Hz | Runtime 120 Hz | Runtime 240 Hz |
| --- | ---: | ---: | ---: | ---: |
| Physical tilt ≤5° | 192.72 ms | Not within first second | 250.00 ms | 237.50 ms |
| Model tilt ≤5° | 192.72 ms | Not within first second | 325.00 ms | 325.00 ms |
| Last initially falling wheel reflects | 144.54 ms | 142.86 ms | 433.33 ms | 437.50 ms |

The earlier 75 ms statement measured 120 Hz **pitch**, while roll was still about
20.5°. It did not establish that the car had become flat. The full physical car
actually enters the near-flat band later than Java in this case. The last channel
still reflects much later, so that specific contact-sequence difference remains
worth investigating. These numbers do not reproduce a motionless pause on the
floor; a small first rebound precedes the later larger rise.

In the uniform combined case, native Java retains about 20° of roll throughout
the first second; 120 Hz reaches the near-flat band at about 158 ms. The key source
rule is the exact equal-velocity guard: a wheel pair with equal vertical channels
produces no compression turn. Coarse updates can reflect left/right channels
simultaneously and keep them exactly equal. Split contacts introduce unequal
rates and enable a different roll response. That is event grouping and a source
branch discontinuity, not an omitted global duration multiplier.

The 21 Hz option ablation matters too. With Java fixes enabled, the uneven case
keeps symmetric lateral rates and retains roll during the first rebound; without
them it loses roll much sooner. Source coordinate reconstruction and its
qualified correction change contact grouping even near the original rate. This
comparison must not attribute every difference between native Java and runtime
to tick frequency or undo a proven coordinate correction to recover one landing.

## Rotation contributions

The report separates compression rotation from the final flat-contact snap.
It records the selected pair on each axis, its free and contact contributions,
and the normalized squared shortening supplied to the nonlinear response.

In the uneven 120 Hz case, the 15.57° pitch turns at 33 and 42 ms are from free
wheel-rate response, not a repeated ground impulse. The normalized free
shortenings are about 1.59 and 1.32, in the existing compression curve's saturated
domain. Those turns already multiply by elapsed authored time. Later, the weak
one-degree authored response contributes about 0.173° per 120 Hz step. Neither is
an accidentally unscaled per-tick angular increment.

The free response is nonlinear, so its finite-step shape still needs mechanical
qualification. The existing equal-duration isolated report illustrates why a
single slowing multiplier is unsuitable: from pitch 53.38°, one authored update
turns about 52.59°, versus 49.70° with six subdivisions; from pitch 10°, it turns
1° versus 6.90° with six subdivisions. Finer sampling can see compression before
the coarse virtual edge has passed its shortest point and stretched again.
These are state-dependent effects, not a uniform speed ratio or proof that either
whole trajectory is the desired gameplay result.

A separate focused test confirms the original four-wheel snap: equal reflected
rates suppress compression rotation in the near-flat first contact, but the
subsequent shared-floor classification resets both physical and model angles to
zero. This reset is geometric source behavior and should not be slowed like the
model follower.

## Remaining focused work

- Keep the authored-time model follower; do not add a global physical slowdown.
- Investigate the remaining falling corner in combined-angle contacts, comparing
  the actual probe reach/rebuild and velocity guard with the native event sequence.
- Qualify near-flat split contacts separately. At 240 Hz, the rear pair and front
  pair reflect on successive updates, so there is no four-contact snap in either
  update. Tiny unequal rebound channels can activate the source minimum-turn
  branch and produce about 13° of tilt before the next landing, whereas the
  coarse case has snapped flat. This is a real remaining difference, not yet
  classified as a Java bug or a missing time factor.
- Do not change contact grouping, synchronize wheel impulses or remove source
  guards merely to force endpoint agreement. Such changes need their own model
  rationale and source evidence.

## Reproduction

```sh
cargo test -p nfm-sim report_long_rebound_phases -- --ignored --nocapture
cargo test -p nfm-sim prompt_and_staggered_body_contact_timelines_match_native_java
cargo test -p nfm-sim near_flat_four_wheel_snap_is_distinct_from_compression_rotation
cargo test -p nfm-sim report_free_rotation_over_equal_elapsed_intervals -- --ignored --nocapture
cargo run -p nfm-tools -- oracle reference/multiplayer-java
```

The joint report writes `nfm-rotation-{case}-{mode}.csv` with one row per completed
tick, plus the full `nfm-long-rebound-{case}-{mode}.csv` solver phases, under the
system temporary directory. The first row is the common initial state. A reflected
mask identifies channels crossing from downward to upward in the actual contact
pass; it is not inferred from body height. Source decomposition fields are empty
when the experimental operator did not run.

Validation: 614 active simulation/content tests pass serially, all pinned native
Java fixtures verify, and strict Clippy passes for simulation/content/tools with
all targets and features. The previously documented graphics qualification and
combined-angle contact discrepancy remain open. No runtime physics behavior or
content fingerprint changes in this investigation.
