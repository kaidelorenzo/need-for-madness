# Rough-road and wall response review

This is a historical investigation. Some wall and rough-road adaptations below
were subsequently removed or replaced. The [current audit](physics-audit.md)
describes the selectable legacy/revised rules and their verified behavior.

This follows the [physics audit](physics-audit.md) against multiplayer Java
[`f0874f9`](https://github.com/catb0t/need-for-madness-source/tree/f0874f99c6630085da1d57a51874f68a712a8908).
Java is a behavior reference, not a trajectory to fit with empirical constants.
An adaptation needs an explanation in terms of timestep, event cadence, or
constraint resolution. Agreement at one rate is insufficient.

The numeric tables below describe that review's earlier baseline. See the
[2026-10-21 follow-up](physics-ai-review.md) for current post-protocol-33
measurements of the earlier full-support-only controller. The subsequent
[rough-road feedback investigation](rough-road-feedback.md) separates physical
traction from scalar speed and tests the contact-skin exception.
The later [protocol-44 controller](physics-traction.md) permits horizontal
traction during partial contact; those earlier numeric tables are historical.

## Rough-road kicks

[Mad.drive's grip loop](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836)
assigns an upward velocity to a randomly selected wheel four times per fully
supported rough-road update. Its strength depends on speed, handling bounce,
and the surface grade. Assignment order matters: multiple choices can select
the same wheel. This is a burst of velocity assignments, not a continuous force.

The previous adaptation multiplied each assignment's difference by `dt`, but
still chose four targets on every configured tick. This changed both impulse
strength and random sampling frequency. The replacement keeps the original
target calculation and direct assignment, and schedules whole four-kick bursts
at the authored cadence (1,100 updates per 53 seconds of continuous support).
The first eligible contact kicks immediately. A cooldown advances in elapsed
authored time, including airborne time; inactivity cannot bank future bursts.
Events execute on configured ticks, with at most one configured tick of timing
quantization. At 20 Hz, occasional catch-up bursts account for the authored
cadence being approximately 20.75 Hz. There is no separate movement update loop.

Keeping the four choices together is deliberate. Spreading them over separate
high-rate ticks lets ground contact dissipate individual kicks before the
chassis lifts, changing the correlation of the original event. No kick amplitude
or contact threshold has been tuned to a Java trajectory.

The cooldown belongs to `Integration`: snapshots restore it and fingerprint v9
includes it. Tests check event count, expiration without backlog, and exact
save/restore replay at 20, 30, 59, 60, 120, 144 and 240 Hz. Source-step execution
still emits one burst per supported update, preserving source RNG order.

Six new Java traces cover both roughness grades with handling slots 0, 8 and 11,
using the same controlled Tornado wheel geometry. Each contains 240 complete
movement updates, including wheel velocity bits. These are three handling
records, not a qualification of three complete car meshes. Positive and negative
zero compare as equivalent wheel velocities; nonzero values compare exactly.

## Wall contact

[Mad.drive's four cardinal wall branches](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L988)
project wheel positions, register damage, and subtract the restitution response
from normal velocity. Restitution remains a complete discrete response, with no
`dt` multiplier.

The previous configured-rate implementation classified any normal speed below
one authored maximum acceleration as resting contact. That could discard a real
slow collision, even when there was no motor contribution. The replacement
records each wheel's actual horizontal grip increment during this tick. After
subtracting that increment, inward normal momentum indicates a genuine impact.
A wheel pushed into a wall solely by the tick's drive update instead has its
normal velocity constrained to zero, without manufacturing impact damage or
rearming speed reconciliation. The authored radius-287 unconditional branch and
the source-step path retain their existing special handling.

This is a force/impact distinction: the applied drive increment is proportional
to elapsed time; existing incoming velocity is not. It uses no speed threshold.
Tests distinguish pressure from real 0.5-unit impacts even when both receive the
same drive increment, at all seven configured rates.

The existing configured-rate response still reflects every inward normal wheel
velocity at first contact. Horizontal wheel positions advance with the mean
wheel velocity; resolving just the leading wheel at a finely sampled impact
can leave the chassis translating into the wall. Source-step execution retains
Java's per-wheel response. This is an explicit constraint-model difference,
not complete proof of equivalence under arbitrary grazing/corner contacts.

The oracle now extracts and executes the actual four Java wall branches.
Its 84 cases cover three handling records, all cardinal normals, fast and slow
impacts, grazing, capsizing, combined roll/pitch, skid-dependent RNG, and the
radius-287 stationary/outward cases. Rust checks projection, velocity, damage,
mesh deformation, skid state, contact flags and the next RNG sample. Configured
expectations explicitly account for the all-wheel response. The source case is
unchanged; an outward radius-287 configured contact does not add outward speed.
These are isolated responses, not full wall-driving Java replays.

Equal-time integration tests also check repeated wall damage, steering away,
and half-pipe support. Escape measures maximum clearance/lateral travel during
the original three-second steering interval: a car that escapes and later
circles back has escaped. The distance thresholds have not been relaxed.

## Race integration

The stage-26 completion test initially regressed with the revised wall response.
The AI erased its stall timer and position anchor whenever contact was lost.
Repeated hops could therefore prevent its two seconds of stuck-history from
ever accumulating. Recovery now pauses that history during flight, while still
canceling reverse input and yielding to air control. Actual progress on landing
resets the anchor normally. A focused intermittent-contact test and the existing
30/120 Hz stage-26 lap test pass with the reviewed physics unchanged. This is an
AI driver v4 change; physics is not tuned to the bot's route.

## Remaining qualification

The new source coverage brings the movement oracle to **4,560 frames**, plus the
84 isolated wall cases. It does not qualify complete races or all rate-dependent
contacts. In particular, rough-road free-driving behavior remains substantially
rate-dependent even without added mesh triangles.

A five-second from-grid diagnostic uses eight fixed seeds, Tornado handling,
a long flat rough tracker, held acceleration, and time-weighted measurements.
RMS height is upward chassis displacement from its upright rest height; speed
is the solver's scalar driving speed, in authored units. Peak lift is the
maximum four-wheel mean upward velocity over all eight runs.

| Grade | Hz | RMS height | Peak mean upward wheel velocity | Mean speed |
| --- | ---: | ---: | ---: | ---: |
| 3 | 20 | 29.37 | 37.89 | 195.40 |
| 3 | 60 | 13.08 | 35.97 | 163.57 |
| 3 | 120 | 7.80 | 29.39 | 113.90 |
| 3 | 240 | 3.92 | 23.80 | 85.68 |
| 4 | 20 | 58.06 | 73.73 | 183.49 |
| 4 | 60 | 26.00 | 52.50 | 136.99 |
| 4 | 120 | 11.81 | 30.26 | 93.13 |
| 4 | 240 | 6.96 | 31.25 | 70.84 |

These historical results failed the old twofold ride-envelope bound. Protocol 44
keeps the measurements as a report, rather than treating bounce-height ratios as
acceptance targets. Contact stability, actual driving and rollback have separate
enabled behavior checks. Run the report with:

```sh
cargo test --locked -p nfm-sim --all-features --lib rough_road_rate_ensemble -- --ignored --nocapture
```

It prints every measured rate without claiming equal ride distributions.
Ordinary event-clock, source-reference, and rollback tests remain enabled.

Because kick strength depends on scalar speed, the height comparison does not
isolate the kick response: high-rate cars are also moving substantially slower.
Partial/full support transitions repeatedly trigger Java's scalar-speed
reconciliation; its horizontal-speed calculation and pitched drive targets
are already implicated in the [ramp discrepancy](physics.md#timestep-and-units).
This review does not prove that they explain the entire rough-road difference.
A next experiment should hold launch/drive conditions equal and measure the
speed changes at individual reconciliation events before proposing an adjustment.
The source partial-contact trigger has not been suppressed to improve these
numbers. Contact-skin release, compression/reconstruction, the added support
mesh, and arbitrary combined wall/corner behavior remain provisional.

The rejected experiments changed mesh support, contact-skin geometry or angular
compression merely to see whether height improved. None established the needed
timestep justification, so those changes are not included. Full race replay
hashes establish repeatability of the reviewed solver, not Java equivalence or
mixed-platform determinism. Network protocol 26 rejects older solver builds.
