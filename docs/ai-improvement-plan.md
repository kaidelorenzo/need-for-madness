# AI improvement plan

Status: objective/task foundation, shared navigation/power, strategic repair
waiting/preparation, forecast admission and resource metrics implemented.
Whole-race quality remains under qualification; this is not a declaration that
all navigation, combat or power-maintenance weaknesses are solved.

## Outcome

Build racers and wasters that can reliably execute their intentions, maintain
useful power, and prepare for repairs. Stronger play should come from ordinary
inputs, foresight and vehicle-specific capability, without physics bonuses,
rubber banding or stage/car-specific Rust exceptions.

Use a hierarchy of decisions with shared capabilities. A repair objective may
replace racing, but continues to use the same path planning, driving and flight
control. Gaining power can be a prerequisite inside either objective. Advanced
racing chooses more ambitious plans through those same capabilities; it does
not need an independent driver implementation.

## What already exists

The starting implementation had ECS Sense/Think/Act stages, typed driving goals,
shared navigation/obstacle handling, immutable terrain queries, and ground and
flight rollouts through production physics. Persistent AI memory participates
in rollback. Keep these foundations where their capability tests hold.

The starting ordered goal/controller selectors had these limitations:

- Advanced racer presets select repair then racing, without the existing
  deliberate power-ramp goal. Opportunistic airborne tricks are not equivalent
  to planning a useful takeoff before power runs low.
- Repair selection admits currently reachable rings or launch approaches. It
  does not represent a repair plan that first earns power or builds speed.
- Predictive scoring-maneuver admission excludes repair goals. This protects a
  ring interception, but cannot express a separate preparatory trick flight.
- The focused-racer preset allows only one scoring maneuver per jump. Advanced
  racers have a larger maneuver budget, but a configured allowance does not
  establish that opportunities are found, admitted, executed and rewarded.
- Existing evaluations show weak stage-7 navigation and survival, and incomplete
  stage-3 repair planning. Adding more goals alone will not solve those failures.

These are structural observations, not proof that any one gate explains every
poor race. Capture the first failed decision/execution before changing it.

## 1. Establish a useful baseline

- Record the current default menu lineup/profile assignment as well as explicit
  profiles. A good test preset is insufficient if normal launches use something else.
- Run the existing real-simulation evaluation on stages 1, 3 and 7, plus a
  jump-rich track and reserved holdout tracks. Include light racers and heavy
  combat cars, multiple lineups/seeds, solo capability runs and six-bot packs.
- Exercise 21 and 120 Hz, with focused checks at other supported rates. Compare
  outcomes at each rate; require exact rollback within a rate, not identical
  paths between rates.
- Extend diagnostics only where they explain an unanswered decision: useful
  launch opportunities found, why they were rejected, predicted/actual landing
  reward, repair preparation versus ring attempts, and plan invalidation reason.
  Reuse observed power/damage and existing goal/pace metrics rather than adding
  redundant events or general telemetry infrastructure.
- Save the state and short input history at the first important navigation,
  stunt or repair failure, so a broad race can become a small regression scenario.

Deliverable: reproducible baseline cases and a short ranked failure list. No
parameter sweep or new universal AI score.

## 2. Make plan ownership explicit

Evolve the existing stages into this data flow:

```text
sense -> objective selection -> task/route planning -> movement control -> inputs
```

- The objective answers why: race, repair, hunt or ambush. Personality affects
  preferences and risk tolerance, rather than selecting a separate movement stack.
- A task answers what to do next: follow a corridor, gain power, build a run-up,
  launch, execute a trick, intercept a ring, or recover.
- Typed transient components carry the selected objective, active task, route or
  flight plan, and control intent between ordered ECS systems. One final system
  writes ordinary player inputs. Pure planning/controller functions remain usable
  by forecasts and Rust tests; they need not each become a separate ECS system.
- Persistent plan identity, execution phase, commitments, timers and fallback
  state live in rollback state. Derived perception and disposable search scratch
  do not. Use stable IDs and deterministic tie-breaking.
- Emergency recovery can suspend execution. Replacement plans explicitly replace
  the relevant task, rather than allowing unrelated systems to overwrite buttons
  or merge incompatible stunt inputs.
- Keep a useful plan until it completes, becomes infeasible, or a meaningful
  higher-priority need interrupts it. Avoid per-tick goal oscillation.

Start with a small typed task state machine and direct, bounded prerequisites.
Do not introduce inheritance, a generic behavior-tree framework, arbitrary task
stacks or an unbounded general-purpose planner. Migrate one vertical slice at a
time and remove the replaced selector/config paths. Update examples, campaign
profiles and tests together; preserve no obsolete configuration compatibility.

Deliverable: ordinary racing uses the explicit pipeline without needing a new
navigation algorithm. Existing movement and rollback contracts remain intact.

## 3. Qualify navigation and vehicle control

This is the foundation for every objective and must precede more elaborate tactics.

- Separate required route gates and stable physical approach points from temporary
  steering targets. Preserve checkpoint order while allowing useful racing lines.
- Plan an attainable corridor through upcoming bends, using available road width,
  obstacles, current momentum and car turning ability. Extend cheap route preview
  beyond the short ground rollout; use full physics to evaluate a bounded set of
  promising input sequences near execution.
- Rejoin smoothly after missed turns or collisions: aim toward forward route
  progress and the next required checkpoint, rather than sharply chasing the
  nearest centerline point behind the car.
- Preserve useful detour commitment and replan when the path actually changes.
  Treat rails as solid obstacles and other cars as moving traffic. Avoid immediate
  threats without making racers abandon their line around every slower car.
- Steer early around traffic and obstacles. Look ahead for a reachable line
  that clears the hazard, stays on usable road and collects the next checkpoint
  at speed. If steering alone cannot create enough room, try lifting off the
  throttle. Use the brakes when the available lines still require slowing.
- Qualify launch alignment and landing corridors using the shared approach and
  flight controllers. Unsupported geometry queries must produce an explicit
  fallback, not an invented reachable path.

Focused scenarios: fast straight, tight bend, hairpin/turnaround, displaced car,
rail corner, blocked route, ramp entry, and landing followed by a turn. Start from
real failures on stage 7 and the existing stage-3 compound-ramp repair approach.
Validate actual gate passage/clearance and progress, not just chosen waypoints.

Deliverable: a capable basic racer that advanced racing, repair and combat reuse.

## 4. Make power maintenance proactive

- Predict useful reserve from current power, remaining full-power time and the
  route ahead. Seek an opportunity before speed and trick capability collapse.
- Share launch-opportunity discovery between racing and repair preparation. Prefer
  opportunities on the route; allow a worthwhile detour when existing power is
  inadequate. A power task must still respect required race checkpoints.
- Select a stunt plan for needed reward and available space, considering actual
  airtime, rotation, forward motion, landing corridor and delayed power award.
- Evaluate front/back flips, rolls, repeated maneuvers and useful combinations.
  Include Down for airtime, Up for forward movement and balanced Up+Down where
  useful. These are choices to forecast, not mandatory additions to every stunt.
- Plan takeoff, scoring and landing together. After a maneuver, decide whether
  another one is useful and feasible rather than enforcing one maneuver globally
  or continuing simply because the configured maneuver count permits it.
- Replan after meaningful interference. Landing control can replace an unsafe
  scoring phase without silently discarding the overall resource objective.

Focused scenarios: enough height for one maneuver, enough for several, short
jump that must either be declined or create enough airtime through forecasted
inputs, low-power lift-assisted trick, displaced landing, and repeated laps with ordinary power consumption. Require actual landing awards.

Deliverable: default racers demonstrably maintain power more effectively, with
lap completion, pace and survival reported alongside power. Near-full power is
an objective, not an unconditional reason to take an unprofitable dangerous jump.

## 5. Give repairs a preparation plan

Represent the necessary sequence explicitly:

```text
repair objective
  -> acquire power if needed
  -> build approach speed / align with launch
  -> intercept ring
  -> verify repair or choose a fallback
```

- Estimate ring feasibility for the selected route, car, speed and power. Use a
  bounded capability search where necessary; do not require full power for every
  ring or assume that power alone makes an inaccessible approach feasible.
- Retain repair intent while executing preparatory tasks. A scoring flight before
  the repair approach is distinct from an airborne ring interception; the latter
  can still prioritize precise flight over scoring.
- Permit an immediately reachable repair at low power, especially with critical
  damage. Otherwise compare feasible preparation, another station, and continued
  racing/survival. Do not circle under a ring or retry an unchanged failed approach.
- Reassess after a power award, collision, missed launch or changed ring availability.
  Failure memory records what actually failed; absence of a plan is not an attempt.

Focused scenarios: immediate low-power repair, elevated ring requiring speed,
low-power car needing a successful trick first, multiple candidate stations,
interrupted approach, unavailable ring, and no feasible repair. Require actual
repairs through normal race rules and exact replay through the complete sequence.

Deliverable: damaged low-power cars complete preparation and repair, including
representative real-track cases, rather than merely selecting a repair goal.

## 6. Build stronger racing and combat on the shared foundation

- Advanced racing chooses faster attainable lines and more productive stunt plans.
  Risk tolerance, opportunity preferences and commitment distinguish profiles;
  avoid a second navigation/controller implementation for a special racer role.
- Hunters use interception routes; ambushers use track-authored opportunities.
  Both share power maintenance, approach execution, repair and recovery.
- Aggression can influence racing choices and collision tolerance without always
  replacing racing. Dedicated attacks remain explicit objectives with a return
  to route progress when the opportunity ends.
- Keep car role preferences and track/campaign encounter metadata. Vehicle ability
  and track opportunities influence feasibility; names do not select code paths.

Deliverable: roles differ in decisions while using the same qualified driving
and flight capabilities. Evaluate combat against real moving opponents separately
from racing-only packs.

## Validation, cost and rollout

Each implementation slice needs three levels of evidence:

1. Small decision/control tests for ownership, feasibility, completion and fallback.
2. Short real-solver scenarios proving useful motion and resource outcomes.
3. Repeated complete races, including holdouts, with the same seeds and lineups
   before/after. Inspect nonfinishers, mortality and failed repairs alongside pace.

Keep the existing evaluation tool and extend its reports rather than building
another runner. Use ordinary inputs and production physics; do not mock the
navigation's vehicle dynamics. Forecast limitations, including excluded car-to-car
collisions and future shared RNG consumption, remain explicit.

Bound candidate counts, search horizons and planning cadence. Use cheap route
analysis to narrow full-physics searches. Track per-car forecast work and whole
six-bot simulation mean/p99/max cost, including several bots replanning together.
Preserve enough frame/tick headroom at 120 Hz; no wall-clock-dependent decisions
or flaky machine-speed assertions enter deterministic tests. Cache only with
clear invalidation rules. Do not increase rollout length everywhere by default.

For each behavior change, update canonical state/digest/config agreement as
needed, verify rollback and client/server/headless parity, and remove superseded
branches. Keep physics unchanged. Review defaults through the actual menu launch
path. Record mixed results honestly: a capability improvement can be retained
while investigating its other consequences, rather than reverted solely because
one broad lap metric worsens. Player playtesting remains the final feel check.

Implementation order: baseline -> explicit ownership -> navigation -> proactive
power -> repair prerequisites -> richer racing/combat. Finish and review each
slice before adding another competing behavior.

## Implemented decisions and qualification

The runtime now uses Sense → Think → Control → Act, with one final input writer.
A `TaskPlan` separates objective, movement and power prerequisite. Route guidance
is derived each tick from current position and checkpoint progress. Power memory
belongs to the car and survives objective changes. Stable approach
origins and physical launch-lane bounds prevent per-tick path invalidation and
point-target run-up stalls. All persistent state rolls back.

Advanced racing enables corridor-constrained power approaches, reward-oriented
stunt admission and a small explicit landing-damage budget. Repair owns power
preparation when necessary, waits for convenient route opportunities unless
urgent, and considers final-lap distance, leads and the cost of a detour. These
policies use the same capabilities as survival/combat profiles.

Primary evaluation measures active seconds/fraction below 80% and 90% of maximum
power, request-to-repair latency (including waiting/preparation), and unresolved
requests. Pace, lap completion and survival accompany them. Focused contracts
prove actual resource awards, emergency repair selection and replay; broad packs
remain quality observations. See [AI testing](ai-testing.md) for results and
remaining weaknesses. Further navigation/corridor work and broader combat
qualification remain useful; avoid declaring success from higher power alone.
