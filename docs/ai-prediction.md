# Motion prediction for AI

`Simulation::forecast(player)` forks one vehicle's current body, wheel momentum,
air actuators, integration state and random generator. `MotionForecast::step`
runs the production movement and stunt solver with ordinary inputs. Branches
share immutable terrain and copy-on-write polygon geometry; they cannot mutate
the live simulation. Forecasts do not run AI recursively.

The same capability is available to controllers through `Context::forecast()`.
No alternative bicycle model or hand-written approximation of trick rotation
is required for these rollouts. Existing lightweight terrain/trajectory queries
remain useful where a full rollout is unnecessary.

## Flight admission

Advanced profiles enable `Stunts.predict_maneuvers`. Once per eligible stable
flight, the planner tests configured maneuvers in their ordered/cycling preference,
with route correction taking priority. For each maneuver it compares starting
immediately against a 250 ms balanced Up+Down preparation. Down during a backflip
and during preparation supplies the real solver's upward translation. The input
sequence must land without new damage, wall contact, destruction or capsizing,
and earn power through the normal landing award. The policy retains its height,
maneuver-count and execution-time limits.

The forecast uses the same feedback stunt controller as execution. An admitted
maneuver can continue beyond the neutral ballistic landing estimate because its
own inputs change the flight. Actual contact, the execution budget and angular
feedback still end it. New collision damage invalidates this commitment and
restores the ordinary landing guard. This does not grant extra forces, power or
special collision rules.

A saved low-power Tornado Shark flight at both 21 and 120 Hz now completes a turn
and lands with approximately 35 power from 20; the former neutral-flight admission
rejects the turn and earns none. This is a capability result, not evidence that
every possible high fall or every whole race improves.

## Ground input sequences (opt-in)

`Driving.prediction = { horizon_ms = 450, replan_ms = 150 }` enables a bounded
search of steering sequences through the same solver. See
[the runnable example](../examples/races/predictive-ai.toml). Default advanced
profiles retain the existing ground follower until full-track execution improves.

The driver considers held turns, release pulses, a later steering change and
explicit braking. It follows the actual incoming/outgoing route or obstacle
corridor; temporary steering points are not treated as new physical path origins.
It scores collision/capsize/damage before path distance and lateral deviation.
Throttle remains feedback-controlled every live and forecast tick. A transient
obstacle speed cap is distinct from a deliberate stopping action.

Planning cadence does not determine steering duration: a plan can release a turn
after one physics tick even if the next search is later. Saved actuator sequences
and their phase participate in rollback; goal/contact/path changes or interrupted
execution invalidate them. Candidate counts and simulation horizons are bounded,
with stable ties and no wall-clock cutoff.

The isolated corner scenario reduces maximum overshoot from roughly 33–35 m to
12 m. Lead Oxide's straight-line scenario checks chassis displacement and racing
speed, with default steering still covered separately; frequent tiny corrective
pulses are not themselves swerving. Full-track experiments still regress Nimi's
Stretch detour and mixed traffic. Those failures are why this remains opt-in.

## Limits and cost

Forecasts include static terrain and the current copied RNG state. They exclude
other-car collisions, checkpoint/race transitions and repair-ring awards. A shared
live RNG consumed by other cars can subsequently diverge. Flight admission also
assumes neutral ground inputs while waiting for the delayed power confirmation;
actual driving or later interference can change that outcome. It is a bounded
policy comparison, not a promise of a perfectly known future.

A five-second, six-bot debug-build cost report at 120 Hz measured mean step cost
of 0.08/0.43 ms on stages 1/7 with ordinary ground following versus 1.42/2.31 ms
with predictive ground steering. Recorded maxima reached 25.4/12.3 ms. Both cases
used predictive flight admission. These are environment-specific observations,
not portable timing budgets. Run the optional report on the target machine:

```sh
cargo test -p nfm-content --test ai_diagnostics report_predictive_steering_cost -- --ignored --nocapture
```

Core tests compare full isolated body/dynamics/integration/RNG state against real
simulation ticks, including terrain and contacts at 21/120/240 Hz. Branch isolation,
actual low-power reward, ground corners, straight tracking and rollback have
separate tests. Whole-track loading/pace checks retain their existing budgets.
AI agreement is v17; wire schema is 132; physics agreement remains v86.
