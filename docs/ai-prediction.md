# Motion prediction for AI

`Simulation::forecast(player)` forks one vehicle's current body, wheel momentum,
air actuators, integration state and random generator. `MotionForecast::step`
runs the production movement and stunt solver with ordinary inputs. Branches
share immutable terrain and copy-on-write polygon geometry; they cannot mutate
the live simulation. Forecasts do not run AI recursively.

The same capability is available to controllers through `Context::forecast()`.
These full rollouts are an opt-in tool for stunt decisions. Default stunt control
uses the small actuator estimate and ballistic queries described in [AI](ai.md);
ground steering uses the planar estimate below by default. Contact-dependent
blocked-path feasibility retains production forecasts.

The static supporting surfaces and connected ramp features used by geometry
queries are described in [AI navigation](ai-navigation.md). Actual vehicle movement always uses the production solver; estimates only choose
ordinary inputs.

## Ground steering estimate

`Driving.prediction.model = "planar"` is the default for predictive profiles.
`"physics"` retains the more expensive coupled-solver reference search. Direct
profiles with no prediction remain available. The selected model participates in
race agreement (AI driver v51, wire version 143).

The planar estimate reuses the source acceleration function and models wheel
steering, speed-dependent yaw, surface grip and planar momentum. It moves with
the previous velocity before applying grip, matching the source solver's phase.
A tick-local wall broad phase is shared across candidates; wheel paths are swept
continuously. It does not predict changing support, vertical impacts, damage,
random bumps or stunts. Moving alternatives are preferred unless they predict a
wall impact or missed gate; braking is not a substitute for making a wide turn.
When every estimate is blocked, one ordinary-input continuation can be qualified
through the actual solver, which can represent harmless glancing contacts.

The live controller checks current path and input demand every physics tick.
It reuses a bounded steering program while that demand remains valid. Changed
steering/throttle demand, a different path, wall contact, skipped controller ticks
or expiry of the configured `replan_ms` horizon triggers a fresh local estimate.
This is reuse of a completed search, not work staggered across cars or budgeted
across ticks. Throttle continues to follow the current speed cap each tick.

A slow planner can propose a fresh program for its application pose. Installation
requires the actual motion key to match that pose; otherwise the current program
keeps its phase. New live demand still takes priority. This applies to both
planar and opt-in coupled-solver programs. Exact terrain-command proofs retain
their existing per-command validation. Route search and full physics qualification
remain outside fast control. With absent or sloped current wheel support, the
horizontal model yields to ordinary path feedback.

Fast obstacle feedback follows retained detours and brakes for an obstructed
approach while the next route is being planned. It does not choose a competing
side route merely because a conservative ray sees an obstacle. Immediate escape
steering remains available when the current footprint already overlaps a wall.
This keeps narrow launch alignment with its route owner without trapping cars
that have been displaced into obstacles. Traffic and stability remain live.

Flat-road obstacle checks use the same estimate with feedback steering and both
wheel and body clearance. A current slope, lost support or an incline along the
approach keeps the full contact solver. Successful contact qualification retains
only commands before the next steering replan, with exact motion validation as
described below. This is bounded reuse of completed work, not a background search
or a stale clearance verdict.

Opportunistic power searches consider visible ramp approaches. They do not build
a separate obstacle detour to every possible jump before choosing a goal. This
may skip a jump requiring its own obstructed approach until it becomes visible.
Explicit repair routes still use reachable approaches. Normal ground navigation
continues to handle the selected goal's obstacles.

## Obstacle feasibility

The visibility planner uses horizontal rays inflated by the car footprint and
preferred clearance. That is conservative: a flat ray can intersect a low wall
even though the requested drive climbs a ramp above it. When a ray reports an
obstruction, the obstacle policy can validate the unmodified approach through
the production solver for its configured `horizon_ms`. This uses the same
steering deadzone, speed feedback and handbrake controller as live driving.

Admission rejects wall contact, new damage, capsizing and destruction. It also
sweeps the physical footprint between forecast positions, so a coarse physics
sample missing a thin face cannot authorize driving through it. The final
position must clear each reported obstruction toward the intended target;
a safe prefix ending before the wall does not discard a detour. Otherwise the
existing visibility graph, braking and emergency-stop policy remain available.

This additional rollout runs only for ray-blocked approaches or detours whose
braking decision can be qualified. It has the same tick size as the race and no
wall-clock decision cutoff. Candidate-local direct/detour traces reuse exact
motion proofs. Successful live contact proofs may retain a short checked input
prefix until the next normal steering replan. Every consumed command requires
the exact forecast motion key and unchanged checkpoint/lap. After exact motion validation, a terrain proof can bypass conservative static
rays while following its retained route. Cheap live traffic,
cornering and stability policies still run; changed desired inputs interrupt it. Changed motion,
objective, speed cap or steering-replan phase discards it. Racing pursuit points
may move along the same anchored segment without invalidating that segment. It forecasts static terrain; other cars and
future controller changes can still alter execution. Cost therefore depends on
tick rate, nearby geometry and the number of blocked cars. Use the existing
planning-cost report before claiming a frame-time improvement.

## Static wall queries and work attribution

Supporting surfaces and walls share the same sparse-cell implementation, built
once with the immutable track index. A swept ray selects cells covering its X/Z
rectangle expanded by clearance, then runs the unchanged directed, three-dimensional
wall test on deduplicated candidates. Cell selection uses inclusive bounds and
f64 margin expansion. Giant colliders remain in every candidate set; giant rays
fall back to the complete wall set. Neither case discards geometry. Hit distance
and tracker-index tie-breaking remain unchanged.

Opt-in `nfm_sim::ai::search` trace events distinguish unavailable commands,
scheduled replans, changed objectives/motion/inputs and successful reuse. Contact
spans record the intended path, player, tick, actual solver steps and rejection
reason. A safe forecast that still ends behind an obstruction is reported
separately from an unsafe forecast. Wall-query events count selected versus
full-scan candidates. None of these observations enter rollback state or affect
control decisions.

Two contact forecasts in one tick can be legitimate: the original approach and
a newly proposed detour have different paths. A safe but insufficient forecast
cannot authorize that path, and a changed live motion state cannot reuse its
previous proof. No cross-tick cache of failed clearance verdicts is introduced.
Use the work report to identify these cases before changing the cadence or
removing safety checks.

## Planning and control clocks

Cheap observations, steering, recovery and airborne feedback run every physics
tick. Expensive goal selection, route searches and candidate forecasts run in
concurrent per-car jobs on a shared slower clock. `race.ai_planning_interval_ticks`
sets the integer interval; automatic resolves to six ticks at 120 Hz. Interval 1
plans synchronously each tick. No car-slot
staggering, incremental search budget or wall-clock fallback is used.

Each batch owns frozen inputs. A short forecast follows existing fast control
through the lead interval before planning for the application pose. Results apply
only on the agreed tick. Exact command tapes require matching live motion and
progress; semantic advice preserves live controller memory. A late job stalls
simulation locally at application, while rendering remains isolated. Rollback
saves the pending source and recreates work as needed. See
[client frame isolation](client-concurrency.md) for the full ownership contract.

The batch coordinator spawns all owned car tasks on the same bounded AI pool,
then awaits their handles. All cars may execute concurrently; awaiting handles
in roster order does not serialize their computation. The coordinator yields
while waiting rather than occupying a worker inside a nested scoped executor.
Results are sorted by player ID before installation. Dropping a superseded batch
drops its remaining task handles; an already executing synchronous car plan still
runs to its next task boundary. None of this changes frozen inputs, planning
cadence, control algorithms or the designated application tick.

## Flight admission

`Stunts.predict_maneuvers = true` enables the full-physics reference mode (disabled
in default profiles). The planner compares configured
maneuvers through the real solver. It tests immediate execution and Up, Down or
balanced Up+Down preparation, starting at 250 ms and doubling within the existing
maneuver commitment budget. Longer holds stop once that maneuver reaches the
configured power/protection target. Preparation must finish before ground contact.
Reward-based racing/power choices compare navigation proposals with other safe
awards; explicit repair/combat navigation retains priority.
`selection = "reward"` compares successful power/protection outcomes; ordered and
cycling policies remain configurable. Advanced racers use reward selection;
focused racers prefer front flips and allow up to three maneuvers per flight.

Admission requires a supported upright landing, no wall contact/destruction, and
actual power or renewed protection (including at power 98). Racing/power flights
must retain the selected racing corridor, or improve an existing displacement.
Navigation can justify
a roll without a power gain. `max_landing_damage_percent` bounds forecast damage:
basic defaults to zero, advanced profiles permit 2%. A failed admission waits for
a bounded retry instead of invoking an unforecasted maneuver. Height, maneuver
count and execution limits still apply.

The forecast uses the same feedback stunt controller as execution. An admitted
maneuver can continue beyond the neutral ballistic landing estimate because its
own inputs change the flight. Actual contact, the execution budget and angular
feedback still end it. New collision damage invalidates this commitment, cancels the scoring maneuver
and restores the ordinary landing guard. This does not grant extra forces, power or
special collision rules.

A saved low-power Tornado Shark flight at both 21 and 120 Hz now completes a turn
and lands with approximately 35 power from 20; the former neutral-flight admission
rejects the turn and earns none. This is a capability result, not evidence that
every possible high fall or every whole race improves.

## Ground input sequences

`Driving.prediction = { horizon_ms = 450, replan_ms = 150 }` enables a bounded
search of steering sequences through the same solver. See
[the runnable example](../examples/races/predictive-ai.toml). Advanced profiles
use it by default; basic/custom `Driving::default()` retains the direct follower.

The driver considers held turns, release pulses, a later steering change and
a safety stop. Racing also compares three brief rolling slowdown sequences,
followed by acceleration. A slowdown which would reach the stopping threshold
is inadmissible as a progress maneuver; full stops retain the existing contact/
damage safety policy. That policy still needs qualification at some ramp edges. Stopping competes on collision/damage risk, rather than winning
because a necessary turnaround initially moves away from its target. For racing, each forecast roots its usable corridor at the car's current position.
The old incoming racing line does not constrain a missed-gate reapproach.
Explicit repair/power run-ups retain their physical launch alignment.
Slip/traffic/preview points remain steering refinements.
The next checkpoint is evaluated even when a local detour replaced the immediate
target. If the gate is the corridor corner, its outgoing road cannot count as
progress until the production crossing predicate succeeds. Disposable corners
remain usable when the required gate is farther ahead. Safety takes precedence over gate completion,
then path distance and lateral deviation.
Throttle remains feedback-controlled every live and forecast tick. A transient
obstacle speed cap is distinct from a deliberate stopping action.

Prediction applies to every driving goal, including point pursuit/interception
without route waypoints. An implicit origin which moves with the car does not
invalidate the cached plan; deliberate approaches and actual detours keep their
stable incoming-segment identity.

Planning cadence does not determine steering duration: a plan can release a turn
after one physics tick even if the next search is later. Saved actuator sequences
and their phase participate in rollback; goal/contact/path changes or interrupted
execution invalidate them. Candidate counts and simulation horizons are bounded,
with stable ties and no wall-clock cutoff.

The isolated corner scenario reduces maximum overshoot from roughly 33–35 m to
12 m. Separate scenarios cover straight tracking, starting a turnaround without
parking, actual barrier braking, and an uncleared gate beside its outgoing road.
Earlier navigation qualification cleared the full Stretch with prediction at
21/120 Hz. V22 regressed the full-stage timing budgets; v23 restores them through
physics-validated obstacle feasibility and retains focused wall/ramp replay
coverage. A mixed-pack stage-1 pace regression remains; see [AI testing](ai-testing.md).

A six-run, 60-second comparison (seed 0, stages 1/3/7 at 21/120 Hz) improved best
stage-1 laps from 21.4/22.0 s to 17.5/17.8 s and stage-3 laps from 38.7/40.9 s
to 34.9/32.9 s. Stage 1 at 120 Hz increased lap finishers from five to six.
Stage 3 at 120 Hz had one extra wasted bot. Neither controller completed a stage-7
lap within that window. This is exploratory evidence, not expert-driver or
all-track qualification; stage 7 remains a useful next investigation.

## Limits and cost

Forecasts include static terrain and the current copied RNG state. They exclude
other-car collisions, checkpoint/race transitions and repair-ring awards. A shared
live RNG consumed by other cars can subsequently diverge. Flight admission also
assumes neutral ground inputs while waiting for the delayed power confirmation;
actual driving or later interference can change that outcome. It is a bounded
policy comparison, not a promise of a perfectly known future.

A five-second, six-bot release-build report at 120 Hz measured mean step cost
of 0.24/0.55/1.21 ms on stages 1/7/26 with prediction, versus 0.05/0.20/0.46 ms
with the direct follower. Predictive p99 costs were 1.4/2.3/5.3 ms. In the same
stage-26 diagnostic, forcing the optimized single-core path measured 3.01 ms mean
and 16.14 ms p99. These are environment-specific observations, not portable
timing budgets.

Independent candidate rollouts run on a dedicated pool bounded to four threads,
so the nested simulation schedule does not block Bevy's ECS workers. Every
candidate still runs through every solver step, and private branch RNG never
affects the live race. Results are restored to candidate order before the
deterministic comparison. A safety-stop rollout retains the monotonic
contact/damage bound because it only needs to beat the best moving candidate.

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_predictive_steering_cost -- --ignored --nocapture
```

Core tests compare full isolated body/dynamics/integration/RNG state against real
simulation ticks, including terrain and contacts at 21/120/240 Hz. Branch isolation,
actual low-power reward, ground corners, straight tracking and rollback have
separate tests. Whole-track loading/pace checks retain their existing budgets.
AI agreement is v24; wire schema is 135; movement model remains v86.

Airborne repair interception also compares a bounded set of seven short input
holds over 100 ms in the coupled solver. It scores ring approach, rejects contact
or damage, and never recurses into more AI searches. Static feasibility remains
approximate; other-car impacts can invalidate the result.


## Checked landing prefixes and diagnostic views

A scoring rollout may have verified a safe upright landing and its actual award
while the next checkpoint remains outside the continuation horizon. Previously,
that horizon result discarded all its commands and used feedback control instead.
The planner now retains the checked prefix through the settled landing. If it can
verify the checkpoint continuation too, it retains that longer sequence. A known
bypass or unsafe continuation still rejects the candidate. After a short prefix
ends, normal ground navigation takes over; objectives and observed motion can
invalidate it earlier.

`AiState::planned_flight()` provides an immutable view with a stable plan identity
and the remaining inputs. `RollbackState::simulation()` permits ordinary read-only
forecasting without bypassing ordered rollback requests. Neither adds diagnostic
state to snapshots. Tests fork the existing motion forecast for those inputs and
compare actual motion/awards tick by tick. The view is a prediction, not a promise:
other cars, repairs and the shared random stream can change execution. An inactive
human above/outside contacts isolates the exact command-execution contracts.

Power search stops when a candidate meets the configured power/protection target,
passes existing motion checks and causes zero damage. Otherwise it retains the
existing bounded comparison of partial/damaging candidates. This is deterministic
goal satisfaction, not a CPU-time deadline. It avoids continuing to rank already
adequate, damage-free outcomes by tiny protection-clock or route differences.


## Reusing preparation work

One flight search keeps a local cache indexed by preparation input/duration.
Before a maneuver begins, those fixed controls are identical for every candidate.
A successful prefix retains the complete forecast (including private RNG and
integration), checkpoint progress, checked commands, controller clocks and gate
passage detector. Subsequent maneuvers fork that state at the same tick, before
that tick's observation/control. A failed prefix is also reusable when support,
wall/damage or gate checks reject the preparation before the maneuver begins.
A rejected maneuver or score must not mark its shared preparation invalid.

The cache lives only within one admission call with the same context and limits.
It is not new rollback state and is never reused after the world advances.
Candidate order, preparation budgets and safety checks are unchanged.

Landing outcomes are also screened for resource relevance and ability to replace
the current maneuver's best verified outcome before forecasting ground
continuation. These are the existing selection conditions, moved earlier; an
irrelevant or worse landing cannot become preferable through that continuation.
Every candidate which can still win retains the original continuation checks.


## Turns, parallel traffic and launch handoff

Route preview includes the upcoming bend angle and the source steering actuator's
turn time; the configured preview remains its minimum, and required gates still
bound it. Preview distance uses powered cruising speed to avoid a near-zero
steering target at low speed. The controller releases the wheel when its stored
steering angle already supplies the remaining turn. These are input decisions,
not changes to traction, turning strength or car statistics.

The traffic policy preserves a straight lane beside a parallel car while their
longitudinal footprints overlap. It does not install an overtaking route or
brake for every nearby racer. The candidate lane is checked for static walls;
oncoming avoidance and intentional attacks retain their separate policies.
A car closing on a slower parallel leader limits speed to preserve the available
gap over the configured traffic horizon. Intentional combat targets remain exempt.
Traffic updates the forecast's path, not just its initial steering input; otherwise
optimization would undo the avoidance decision. A moving traffic aim has a stable
identity, while entering/leaving avoidance still interrupts stale controls.

A brief near-surface support gap does not start a trick: the driving layer keeps
control while a Ready car's chassis is within two wheel offsets of support.
Otherwise a seam could start a trick and the next ramp contact would cancel it
into Recovery before takeoff. Solver contacts and aerial permissions stay raw.
Committed ramp approaches finish only at their selected crest, not at unrelated
road hops. Launch and point-interception admission check the ballistic arc for
static walls, including descent, rather than accepting a nearby target alone.

Advanced repair profiles search within 200 metres of a usable ramp; custom
profiles retain their explicit radius. Attempt timeout bounds execution rather
than silently expanding the spatial search. Airborne interception has its own
flight deadline instead of a ground-distance cutoff. Qualified ramps rank by
the distance to their run-up, rather than the last metres to the ring. Planner and
controller still use bounded geometric/ballistic estimates; no new grid of full
physics simulations, async AI task or simulation timing rule was introduced.

Launch joins reserve estimated ground alignment before the slope: source wheel/
yaw response plus component-wise tyre-velocity settling at the observed grip.
The closest join can vary across the lane, but cannot discard this staging
distance by choosing the ramp base while approaching sideways or backwards.
An already aligned driver can still join nearer the slope. This shared repair/
power query is a geometric proposal, not a guarantee of reaching the launch;
the normal steering controller and live handoff checks remain responsible for
execution. See [repair staging findings](ai-repair-investigation.md#launch-staging-driver-v52).


Repair selection queries flight candidates and collision-free run-up destinations,
not complete ground routes for every ramp. The selected goal then uses the shared
driving/obstacle planner. A candidate is an opportunity, not a reachability proof.
The full geometric route query remains available to callers which need it.
Direct visibility and point-overlap queries share the track's spatial wall index;
directed cache entries are reused by subsequent graph queries without changing
wall response or tie-breaking.


Run-up alignment uses the same wall-checked outgoing-leg preview as obstacle
corners. Preview changes the steering aim while preserving the actual path corner
for forecasting and arrival bookkeeping. Required race checkpoints retain their
existing gate-bounded guidance; a literal destination without an outgoing leg
keeps point aiming. Corner preview lives in the shared corner-planning module,
so repair/power approaches and obstacle detours do not carry separate followers.

The planar model prepares wall bounds once per steering search. Each short wheel
sweep rejects disjoint closed bounds before the existing one-sided slab query;
it preserves inside-to-outside escape, contact distances and tracker-index ties.
Non-finite or negative-margin queries use the original full query. The model's
material lookup searches backward for the last authored containing material,
which preserves overlap priority while avoiding unnecessary earlier checks.
These are query accelerations: candidate inputs, horizons, scoring and the
production physics material/contact rules are unchanged. Component tests compare
the accelerated queries against the original rules, including open material
boundaries and closed wall contacts.
