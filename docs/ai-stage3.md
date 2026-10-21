# Stage 3 AI diagnosis and qualification

Stage 3 (Do The Snake Dance) exposed a route-boundary bug. Its 42 authored
points include the 35-point racing circuit, followed by `po` (kind -3), five
repair-road points, and another `po`. AI skipped the two markers but followed
the intervening ordinary points every lap, detouring through the central repair
road before returning to the start. The route arrow shared that interpretation.

[Java Mad.drive resets normal guidance focus to zero at a -3 marker](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1613).
`Track::racing_route()` now exposes the circuit ending at the first such marker
**after the last required gate**. AI acquisition, waypoint advancement, bend
preview and player guidance use this view. The original route, objects and
collision data remain intact. Stage 26 has an earlier off-route marker followed
by required gates, so that marker does not truncate its circuit. Tests check all
32 original stages retain every required gate. Physics and handling are unchanged.

A focused regression launches a racer on the return-to-grid bend. The previous
code enters the repair road; the fixed code stays on the circuit and reaches the
first checkpoint at 21/120 Hz, including GGRS save/load/replay equality. Separate
geometry and arrow tests cover auxiliary points and markers before required gates.

The isolated qualification runs all 16 models with the racing preset on stage 3,
seed 0, three laps, and a 200-second budget. The inactive human starts off-track
at x=100,000 to avoid testing collisions with a car parked on the grid. An
unfinished race counts as 200 seconds in the bounded mean.

| Rate | Three-lap completions before / after | Bounded mean race time before / after |
| --- | ---: | ---: |
| 21 Hz | 15/16 / 16/16 | 174.2 / 133.7 s |
| 120 Hz | 15/16 / 16/16 | 173.2 / 135.3 s |

The first snake section is unchanged by this fix: mean time through its six gates
is 16.7 s at 21 Hz and 16.8 s at 120 Hz. Mean accumulated damage there is only
11.3 and 16.8 units respectively in these isolated runs. The larger losses and
wasted cars in packs require traffic/collision work rather than attributing every
non-finisher to slow steering or stuck navigation.

Traffic qualification uses six racing bots, seeds 0–2, both rates, and 90 seconds
per run, with the human off-track. Catalog indices are
`1 + (seed*4 + slot*7) % 15`, plus the human's catalog-0 car. Each stage has 36 bot
entries. An unfinished first lap counts as 90 seconds in its bounded mean.

| Stage | First-lap completions before / after | Bounded mean first lap before / after | Total laps at 90 s before / after |
| --- | ---: | ---: | ---: |
| 1 | 35 / 35 | 26.83 / 26.83 s | 107 / 107 |
| 3 | 34 / 34 | 52.10 / 49.50 s | 34 / 45 |
| 17 | 30 / 26 | 60.73 / 64.92 s | 34 / 31 |

Stage-3 wasted cars at 90 seconds increase from 2 to 4 as packs complete more
laps. This is a pace/progress improvement, not a survival guarantee. Stage 17's
pack regression remains unresolved; correct circuit boundaries do not establish
expert driving on every track. Older measurements with a stationary human on the
starting grid are different scenarios and should not be combined with this table.

## Contact-friendly traffic policy

A subsequent change removes general passing offsets and traffic braking. Racers
hold their line through parked, slower and crossing cars, and dodge predicted
oncoming collisions without lifting. This changes AI decisions only, not vehicle
physics. The same six-bot qualification above, comparing the route fix with the
new traffic policy, measures the cost of that more confrontational style:

| Stage | First-lap completions before / after | Bounded mean first lap before / after | Total laps before / after | Wasted before / after |
| --- | ---: | ---: | ---: | ---: |
| 1 | 35 / 33 | 26.83 / 33.68 s | 107 / 92 | 1 / 6 |
| 3 | 34 / 28 | 49.50 / 60.55 s | 45 / 35 | 4 / 8 |
| 17 | 26 / 25 | 64.92 / 65.23 s | 31 / 29 | 4 / 11 |

This is an intentional contact-policy change, not a pace improvement. More
collisions mean more eliminations and slower packs. Separate stage-1 regression
scenarios retain four of six finishers within 35 seconds for each tested
seed/rate. The 108-opponent model/grid sweep yields 28 laps within 25 seconds and
65 within 35 seconds, with the inactive human off-track. Its regression bounds
require a quarter and a majority respectively; the older conservative policy's
36/80 targets are no longer claimed. Head-on tests still require less damage
than disabling dodging, plus exact rollback replay at 30/120 Hz.

Further work should focus on:

- Traffic intentionally permits ordinary contact: racers keep their line and
  throttle around stopped or slower cars, dodging only impending oncoming
  collisions. Conservative passing/following is not the intended driving style.
  Qualify oncoming dodges through bends without turning this into general car
  avoidance. Trials of wall-vetoed passing did not consistently improve survival.
- Deliberate access to elevated repair rings via auxiliary approach roads. Current
  repair seeking uses a direct target and height filter; the repair-road points
  retained in `Track::route` can support a separate route plan.
- Focused stage-17 jump/traffic scenarios, with damage and elimination measured
  separately from timing out or missing a checkpoint.
