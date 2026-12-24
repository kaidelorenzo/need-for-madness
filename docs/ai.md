# AI behavior composition

Shared support geometry, ramp features and route queries are described in
[AI navigation](ai-navigation.md).

The [AI improvement plan](ai-improvement-plan.md) records the implementation and
remaining qualification work. Shared navigation, power preparation and flight
control serve racing, repairs and combat through explicit objective/task plans.

See [motion prediction](ai-prediction.md) for the production-physics rollout and
its current qualification limits. See [AI testing](ai-testing.md) for repeatable evaluations and the latest movement
qualification. The [physics and AI review](physics-ai-review.md) records earlier
pace and trick-selection investigations.

AI runs inside the deterministic simulation and drives through ordinary player
inputs. It gets no extra grip, speed, power, damage or teleportation. Java's
[`Control.preform`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L291)
is a behavioral reference: route tracking, turn anticipation, pursuit, skid
management, repair seeking and flight/landing phases inform the capabilities.
The implementation does not port its controller, stage-specific branches or
random personality state.

## Play and tune

```sh
cargo run --locked -p nfm-game -- examples/races/solo.toml
cargo run --locked -p nfm-game -- examples/races/offline.toml
cargo run --locked -p nfm-game -- examples/races/challenge.toml
cargo run --locked -p nfm-game -- examples/races/hunters.toml
```

`solo` has no bots. `offline` has four different bots on stage 26. `challenge`
sets up a faster racer, an interceptor and a blocker targeting the human on
stage 1. These are starting points for tuning, not a guarantee of expert play
on every track. None opens game UDP sockets. Online hosts distribute exactly
the same AI profiles; clients do not configure their own versions of the bots.
Humans and bots together must fit 256 cars.

When `race.ai` is omitted, menu-launched races use the track sidecar's encounter
roles, assigned to selected bot cars using their role preferences. Tracks without role annotations
request a shared six-slot pattern: three racers, one focused racer and two
opportunistic aggressive racers, repeating for larger fields. Menu assignment is
shuffled; campaign stages share the pattern when no encounter is authored.
These roles share
full-throttle driving, bend anticipation, recovery, repair seeking and stunt
controllers. Aggressors attack reachable threats on their racing line and can
pursue the last remaining rival when behind. A pool that excludes combat can
replace unfillable combat slots with allowed racing roles. Assignments are finalized
once before launch, included in the host's shared configuration, and preserved
on restart. This randomness is outside the deterministic simulation.

Configured menus retain explicitly chosen profiles, including basic/custom ones.
Omitted profiles produce the same mixed defaults even if the config only changes
display settings or tick rate. Direct config-driven races retain their ordinary
defaults. These presets have no physics bonuses and are not yet expert drivers;
full-race route reliability and efficient stunt landings still need improvement.

The advanced racer requests the car's full straight-line speed, keeps throttle
applied at that speed, and uses ordinary left/right steering with slip
countersteering. Automatic ground handbrake turns are disabled for this preset.
It attempts safe stunts whenever
power is below the physics maximum of 98. Full power must still be earned by
landing tricks; it is never granted by the controller. The optional `corners`
planner still supports explicit corner speeds.

When racing with prediction and route lookahead enabled, grounded drivers
check turns of 90 degrees or more. They estimate a safe entry speed from
steering response, surface grip, corridor width and the length of the exit.
Straight markers do not shorten that exit. A required checkpoint limits how
early the driver can cut across a bend. With traffic in turning range, the
driver uses a shorter steering preview to leave room for avoidance. A pending
repair keeps its existing approach guidance so racing speed advice cannot
disrupt the run-up.

The same drivers check ramps on the racing line even at full power. If a
neutral flight from the crest would leave the corridor or miss a gate, they
try aiming toward the road at touchdown and reducing entry speed in steps.
An alternative must fit the ramp, allow time to line up and brake, clear
obstacles in flight and preserve the next gate. If no alternative qualifies,
the driver falls back to normal route guidance. Acceleration on the slope and
the landing point are estimates. See the [stage comparison](ai-testing.md#first-lap-comparison).

The advanced presets follow the authored route with planar steering rollouts
and full-physics checks for contact-dependent paths. They use predictive
solid-obstacle planning (`contact_only = false`). They inspect the intended path and current
momentum before a collision. Profiles can still deliberately choose reactive
avoidance with `contact_only = true`.

The shared ground-route query uses `petgraph` A* over a bounded **directed**
visibility graph, including adjoining blockers up to eight solids. It returns
all corners and total length; direct routes are ordinary successful results.
Search-budget exhaustion is distinct from unreachable explored geometry. Wall queries
respect the authored one-sided face: a ramp's back face does not become an
obstruction to driving up it. Empty tracker volumes stay empty after safety
inflation. Sweeps use the height at the crossing, including rising ramp approaches.
Cars remain traffic, rather than static obstacles.

Each obstacle policy saves the active two-point route segment in rollback state,
keeping its chosen side while the leg remains clear and the original path stays
blocked. A finite preview spends its lookahead reaching the incoming corner
first, then may follow a clear outgoing shortcut. A corner already passed onto
a clear outgoing leg can be consumed without hitting its exact point.
Physical arrival waypoints remain separate from temporary steering refinements.
Goal/checkpoint/lap changes and airborne suspension invalidate the cached path.
It replans when the leg is blocked, the corner is reached, or the direct route
clears. Arrival includes one simulation step's travel distance, so a coarse tick
cannot make a fast car continually turn back toward an overrun corner. The path
search reserves that same capture distance in addition to the requested wall
clearance. It must not choose a point-sized gap or corner that the controller
will capture before it has room to turn. This reserve is derived from the car
radius and per-tick travel, not a stage-specific offset. There is
no timed waypoint queue or stage/car-specific detour code. A changed goal with
a clear direct approach releases the old detour.

A rising ramp on the intended line can take precedence over a ground detour
when its current-speed launch predicts a clear arc and supported landing beyond
the wall. The query rejects insufficient range, incompatible entrance height,
blocked ramp approaches and obstructed arcs. It does not grant an extra jump,
acceleration, power or checkpoint progress. This remains a geometric estimate,
not a full contact simulation of the approach.

When no clear path exists, bounded steering probes and distance-based braking
remain available. Current momentum toward a wall can also require braking while
the steering target itself is clear. Limits use the car's ordinary braking
strength and one tick of reaction; they do not stop at the first distant warning.
The last movement pass's wall-contact flag is still available for recovery and
reactive profiles, replaced each tick rather than accumulating stale contacts.
Traffic planning keeps the racing line through stopped, slower and crossing cars.
Only cars moving predominantly against the intended direction (within 45 degrees
of head-on) trigger a dodge, and only when actual relative motion predicts a
collision within the configured horizon. The bounded steering offset does not
reduce throttle. Centered head-on encounters choose each driver’s own right.
Deliberately selected combat targets remain exempt.

`Profile::advanced_aggressor()` uses the same driving, recovery and power-seeking
stunt controllers. Its goals prioritize strategic repairs and power, then an
opportune attack, then racing. `target = "race_threat"` prefers better-placed
rivals on the current checkpoint leg within contact reach of the racing path.
Only when the sole remaining opponent is ahead may it leave the path to pursue
a wasting win. Passing that opponent returns it to racing. These conditions are
rechecked during the engagement without replacing profiles or clearing memory.
It requires at least 85 power and at most 55% damage; its repair strategy remains
race-aware. It deliberately collides with its selected target; traffic avoidance
still dodges other oncoming cars. Blocking remains an optional tactic that can
intentionally stop a car.

`preset = "hunter"` extends these skills with wider acquisition and a longer
interception budget. It hunts while no more than 1500 cm ahead of its target,
then returns to racing between commitments. `preset = "ambusher"` first tries
to set up ahead of an approaching opponent, otherwise using the hunter/racer
stack. Both keep repairs and power-seeking stunts. These personalities work
with any car. Encounter role lists live in track metadata; campaign code does
not choose AI behavior by car model or stage-specific Rust branches.

`preset = "focused_racer"` is a race specialist with the same full-throttle
steering, repair and airborne navigation skills. It replenishes power earlier
(`reserve_below_ms = 3000`) and uses `selection = "ordered"` with
a repertoire starting with `front_flip`, then rolls/backflip and pitch/lateral
tabletop fallbacks. It tries a feasible
forward flip first when power needs replenishing, falling back when that turn
cannot fit. Route-correcting rolls retain priority. It allows up to three scoring
maneuvers per jump when each complete forecast fits, sharing stabilization and
Up/Down/Up+Down navigation assistance. Its landing margin is the ordinary
350 ms rather than the former conservative 500 ms. Full-power flight can glide
without starting a scoring flip. It has no combat/ambush goals or physics bonus.
These actual input/reward/landing sequences replay at 21/120 Hz; improved
whole-race pace remains a separate evaluation. Stage 26 and several other track
sidecars include this role.

All stunt profiles can choose `selection = "cycle"` (default) to rotate through
their maneuver list, `"ordered"` to prefer earlier feasible entries, or `"reward"`
to compare successful full-physics plans by power, protection reserve, damage,
progress and duration. Reward comparison requires predictive admission; without
it the direct controller uses list order. These are shared controller policies,
not special cases for a car or preset name.

Automatic menu and ordinary campaign role assignment both read optional
[car AI preferences](custom-content.md#car-ai-preferences).
It preserves the requested role mix when the selected cars support it and uses
allowed-role fallbacks when they do not. Campaign bosses retain their authored
role, and explicit profiles retain precedence. Car preferences affect setup only; finalized profiles are shared.

Select these skills without repeating their settings:

```toml
[[race.ai]]
preset = "racer"

[[race.ai]]
preset = "aggressive"
```

`preset = "basic"` is the default for explicit profiles. Optional `goals` and
`controllers` each replace that preset's corresponding list; omitted lists keep
the preset's skills. Presets resolve into ordinary profiles before content
agreement, so peers agree on the actual behavior settings.

`race.ai` is an array of profiles. Omit it for defaults, supply one profile to
repeat across all bots, or supply one per bot slot. Car lists and profiles use
human-first, then bot-slot order. Profiles are part of content agreement.

```toml
[race]
bots = 2

[[race.ai]] # One profile repeats for both bots.
goals = [
    { kind = "repair", damage_percent = 60 },
    { kind = "combat", tactic = "intercept", target = "leader", min_power = 40, pursuit_ms = 2500, lead_ms = 1200 },
    { kind = "race", corridor_width = 2000 },
]
controllers = [
    { kind = "recover", stalled_ms = 1500, reverse_ms = 900 },
    { kind = "stunts", power_below = 85, max_maneuvers = 2, maneuvers = ["roll_left", "back_flip"] },
    { kind = "drive", cruise_speed = 250, corner_speed = 90, slow_distance = 1200, policies = [
        { kind = "corners", braking = 4 },
        { kind = "traffic", horizon_ms = 1000 },
        { kind = "stability", countersteer = 35 },
        { kind = "obstacles" },
    ] },
]
```

Difficulty comes from the policy mix, driving settings, tactics and selected
car. Raise cruise speed cautiously: a higher requested speed can make a bot
slower overall through missed turns or collisions. Adjust route lookahead and
steering deadzone for precision, and tune corner speed, braking estimate and
safety horizons for each car/track. Low-power cars still obey their actual
acceleration limits. Use repair thresholds and stunt budgets to trade survival
against aggression. There is no hidden rubber band or difficulty multiplier.

## Exclusive behaviors and composable planners

Goal and controller lists are ordered selectors: the first applicable behavior
wins. Put conditional behaviors before unconditional fallbacks. `race` before
`combat` always selects racing; `drive` before `stunts` prevents stunt control
whenever a goal exists. Empty lists make a passive bot. Repeating tactical behaviors
creates independent memory, allowing short targeted attacks to precede longer
opportunistic attacks. Each profile has at most one `race` and one `power` goal:
these configure the car's shared route and resource planners.

Driving's `policies` list works differently: **every listed planner runs**, in
order, refining one shared steering target and speed cap. A later planner may
lower the speed cap but cannot raise an earlier safety limit. Put `obstacles`
last if its path check should account for passing and slip corrections. Omit a
planner to disable it; `policies = []` provides basic point-to-target driving.
No policy runs a second simulation or changes physics state.

Without a preset, omitted goals default to repair then race. Omitted controllers
default to recovery, stunts, then driving. Driving defaults to corners, traffic, then
obstacles; stability is opt-in. Combat is opt-in, so ordinary racing bots do not
continually chase a parked player. Unknown fields/kinds and invalid ranges are
errors. Speeds and world distances use simulation units, not metres/second;
velocities use the physics engine's authored-update units. Durations use
milliseconds and round up to whole simulation ticks.

## Goals

### Racing

`race` reprojects the car onto the route leading to its next required checkpoint
every tick. Intermediate route markers are advisory; there is no persistent
waypoint cursor or marker capture radius. A displacement or missed turn can
change the useful route immediately. `po` markers and roads outside the current
checkpoint leg do not advance progress. On the initial lap, projection starts
at the authored departure rather than the finish-to-start closure; that closure
may run beside a long point-to-point stage. Later laps can use the returning leg.

`corridor_width` (default 2000, range 1–6000) controls route merging and permitted
stunt/power approaches. The required gate remains pending until the production
crossing predicate collects it. Tracks without route markers use checkpoint
guidance. The obsolete `waypoint_radius` setting has been removed.

`lookahead_ms` (0–2000, default 450 across profiles) previews the route
using current speed and a time horizon. At bends, the driver allows time
for steering and for the tires to redirect momentum on the current surface.
The extra preview for tire grip is capped at half the configured corridor
width to limit corner cutting. It blends the steering target into the
outgoing route, stopping at the required checkpoint. After a wide turn, or a
collision that throws the car off-road, it aims forward along the current leg
with a lateral-distance-sized merge horizon. This avoids snapping sideways
toward the nearest marker. Straight sections use the same preview through
collinear intermediate markers to the next bend or gate. Straight-line guidance
aims ahead of the current road projection, rather than at a distant endpoint:
this keeps lateral errors visible to the steering controller. The target remains on the
road centerline, including ramp approaches. If the direct preview chord crosses
a solid wall, navigation retains the authored approach instead of cutting through
the obstacle; the driving obstacle planner still owns detours. The car can
rejoin the most useful segment on its current checkpoint leg after a wide turn,
without collecting the intermediate bend. The matching corner preview follows
the blended target. Zero keeps direct waypoint aiming.
This is steering geometry, not an increase in grip or simulation speed.

The Lead Oxide straight-line regression starts with lateral and heading offsets
on both sides, at 21, 60, 120 and 240 Hz. It requires the driver to settle without
repeated left/right steering reversals while maintaining racing speed, and
checks identical snapshot hashes through GGRS replay. It runs with:

```sh
cargo test -p nfm-sim --features legacy-oracle lead_oxide_settles
```

### Repairs

Advanced racers use `strategy = "race_position"`; survival-focused profiles use
`"survival"`. Repair demand is recorded when damage crosses the profile threshold,
including while waiting for an opportunity. Below `urgent_damage_percent` (90),
the car follows the race route until an upcoming approach is within
`opportunity_radius` (3000 cm). Waiting does not consume attempt/stall budgets.
When any active racer reaches the final lap, estimated detour time must fit the remaining race and preserve
its projected finish against active opponents. A comfortable lead permits a
repair that a close race would reject; an on-line ring remains worthwhile.
These are distance/current-power speed estimates, not forecasts of opponents'
future collisions or a complete probability model of winning.

An elevated repair can own a preparatory power task. It uses an ordinary scoring
jump, verifies the real landing award, then reassesses the ring; full power is not
a blanket prerequisite. An urgent reachable repair skips optional preparation.
Short coupled-physics input comparisons improve airborne ring interception while
pitch is settling; geometry admission remains approximate.


`repair` seeks a nearby usable ring at `damage_percent` (65). It retains the
station until repaired, unreachable, timed out, or stalled. Settings:
`max_distance` 12000, `timeout_ms` 6000, `cooldown_ms` 2000, `no_progress_ms` 2000.
The attempt clock covers the committed run-up and flight; alignment travel uses
the separate no-progress guard. Crest handoff is spatial, so a final latched wheel
contact does not classify a valid launch as a missed runway.
A failed attempt yields to the remaining goals and cannot retry that station
until power improves by five points or the required checkpoint/lap changes.
This lets ordinary racing and stunt controllers rebuild resources instead of
circling the same failed ring. Failure context and progress timers roll back.

Grounded cars do not chase ring centers above their capture height. Racing
continues to find ramps and earn power; airborne eligibility uses a bounded
3D ballistic approach and the car's available trick translation. Ring control
scores interception in flight, rather than landing near its horizontal position.
It prioritizes leveling over new scoring rolls, and compares short actual input
holds (including balanced Up+Down lift/boost and lateral assistance). Forecasts
assume fixed attitude, stop at predicted landing and never bypass the real
repair-ring envelope or grant power/repairs. Repair allowances and entry latches
remain authoritative. Ground approaches use the ordinary driving planners.

A negative search is distinct from a failed attempt. Ground searches run at a
bounded cadence of at most 10 Hz; an airborne miss does not restart the attempt cooldown on
every tick. Airborne interception still checks opportunities each simulation
tick. New power/checkpoint progress clears the failed-attempt inhibition as before.

Admission compares neutral flight and sustained balanced Up+Down against their
own input-dependent landing times, bounded by the repair timeout. It no longer
uses the neutral landing deadline or a half-second hold for every candidate.
This remains a fixed-pose feasibility estimate, not a guarantee of execution.
A real-input test proves one formerly rejected flight actually reaches its ring
at 21/120 Hz. Launch lanes reserve one vehicle radius at each edge; the previous
two-radius margin rejected usable lanes. Physics and ring capture are unchanged.

The real stage-7 urgently damaged Tornado Shark contract checks that a repair goal starts
within ten seconds, separately from the stage-1 actual-repair contract. Stage-3
admission remains limited by the independent-plane model of compound ramps;
recognizing a goal and executing it are separate qualification steps.

Ramp approaches publish fixed entry/crest waypoints and a stable incoming segment
to the same driving planner used for racing. The repair ring is the continuation
past the crest, so a short forecast does not treat takeoff as an endpoint to stay
near. Power-building run-ups share the waypoint interface. Before choosing
a power ramp, the driver checks the predicted landing against the current
checkpoint leg, including the distance past intermediate bends. Angled exits
also check their own landing points. In flight, the driver uses the same
distance check when deciding whether a boost would overshoot a bend.
Actual landings can change with contact, acceleration or tricks. Steering refinement
belongs to the driver, rather than moving the goal's physical route corner.

The repair start-condition report varies 21/120 Hz, power 20/40/98 and starting
speeds 0/80/160/240 with Tornado Shark on one ordinary ramp/ring. Within ten
seconds, actual repairs increase from 12/24 to 21/24 with this interface correction. This is a bounded
capability matrix, not whole-game qualification. Active contracts cover real
repairs and exact rollback at several entry speeds; the stage-1 damaged Formula 7
check retains repairs at both rates. Thirty-second stage-3 and stage-7 runs still
make no repairs. Ring/ramp selection and flight interception need broader work;
no health, power, collision or repair-envelope bonuses were added.

```sh
cargo test -p nfm-sim report_repair_approach_start_conditions -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_damaged_driver_repair_attempts -- --ignored --nocapture
```

### Combat

Opportunistic and race-threat acquisition compare remaining damage capacity and
car-specific push/momentum/damage coefficients before accepting an exchange.
This is a symmetric risk estimate, not a damage forecast. It can reject a healthy
heavy opponent and accept that same car when sufficiently damaged. Existing
commitments tolerate self-damage up to their configured `max_damage`; they are
not abandoned after every scratch. A repaired target that outmatches even the
attacker's undamaged capacity invalidates that opportunity. Explicit nearest,
leader and weakest-target policies retain their less selective admission.

Cached attacks retain their owning profile slot, so repeated combat behaviors
use their own settings. The fast loop checks current health, power and target
eligibility every physics tick. It can discard unsafe intent without waiting
for a slow route/planning result; frozen older results are checked again when
applied. The owner is rollback state and is included in the deterministic hash.

Traffic guidance passes stronger cars and physical wrecks rather than assuming
they can be pushed. A matched following speed does not end that passing path;
it remains until the lane is clear. Both sides are screened for additional
traffic and walls; when neither has room the driver follows/brakes. This is
bounded by the existing traffic horizon and uses no extra physics rollouts. Ordinary favorable contact remains allowed.
Ambushers use racing-line attacks as fallback while a prepared ambush is
unavailable, instead of immediately turning backward through the starting pack.
These local improvements do not yet qualify dense multi-car pack navigation.

`combat` selects `target = "nearest"`, `"leader"`, `"weakest"`, `"opportunity"`
or `"race_threat"`. Race-threat targeting combines leader preference with
race-position-aware eligibility, including the final-rival pursuit described above.
Leader uses actual race standings, falling back to progress if a rank is unavailable.
Opportunity ranks reachable constant-velocity interceptions by arrival time and
a heading-change penalty. This assumes immediate top speed; it is an optimistic
ranking estimate, not a vehicle rollout. Equal scores choose the
lowest roster slot. Set `target_player` to restrict attacks to a specific slot
(slot 0 is the human in the offline challenge). `target_group = "humans"`
restricts eligibility to local/remote human-controlled slots. `"prefer_humans"`
ranks eligible humans before bots, falling back to bots when no human qualifies;
`"any"` is unrestricted. Ordinary aggressive racers consider all rivals.
Hunters and the ambusher preset's racing-line combat goal prefer humans,
including all human slots in multiplayer. Finished, eliminated and destroyed
targets are excluded, as are opponents on substantially different levels.
Target commitment avoids switching every tick.

| Setting | Default | Meaning |
| --- | --- | --- |
| `tactic` | `pursue` | How to approach the selected opponent; see below. |
| `max_distance` | 5000 | Maximum target acquisition/retention distance. |
| `pursuit_ms` | 2000 | Maximum committed pursuit before yielding. |
| `cooldown_ms` | 2000 | Racing/other goals can run during the cooldown. |
| `lead_ms` | 200 | Prediction horizon, 0–3000 ms. |
| `min_power` | 0 | Do not attack below this power (0–98). |
| `max_damage` | 100 | Abandon attacks above this own damage percentage. |
| `attack_angle` | 180 | Heading cone for starting an attack, 0–180 degrees. |
| `start_gap` | omitted | Optional `{ min, max }` range for target-minus-self route distance in cm; positive means the target is ahead. At least one bound is required. |
| `max_intercept_ms` | omitted | Reject interceptions beyond this time, including geometrically unreachable chases. |
| `no_progress_ms` | 0 | Release a pursuit if separation fails to improve by one chassis radius within this time; zero disables it. |

Gap limits apply when acquiring a target; existing commitments keep their bounded
lease as cars pass each other. Unknown route gaps cannot satisfy a range.
Power/damage, target activity, range and interception limits remain live checks.
Advanced aggressors enable opportunity selection and a 1500 ms progress timeout;
cooldowns let the next ordered goal resume racing. Repair-first profiles still
preempt combat without a separate strategy framework or repair-event history.

Tactics share the target selector, timers, risk limits and driving planners:

- `pursue` aims at the target's position plus fixed velocity lead.
- `intercept` solves constant-velocity interception using the bot car's maximum
  speed, bounded by the configured prediction horizon. It does not assume the
  target's future inputs are known.
- `rear_attack` approaches behind the predicted target along its heading. This
  is an approach tactic, not a guaranteed ram or a full flanking planner.
- `block` aims ahead of the predicted target, then brakes when near that point.
  Explicit stop goals hold the handbrake at rest and suspend stuck recovery.

Traffic avoidance excludes the selected combat target so it does not evade the
opponent it is trying to hit. Other oncoming cars still count as traffic. Safety
planners can override an attack when a wall blocks the local path.

### Ambushes

`ambush` has approach, wait and attack phases with snapshotted memory. Its nested
`attack` table is an ordinary `combat` configuration: admission, ranking,
interception, commitment, progress timeout and cooldown use the same modules.
It requires a reachable setup opportunity before taking priority over racing.

The default site is `{ kind = "track" }`: select a feasible track-authored ambush
spot, considering the chosen victim's approach. On an unannotated track, start
with a point 60 metres ahead of the victim and 5 metres to the right. If that
point would leave the ambusher less than its estimated braking distance plus
10 metres, look ahead from the ambusher's route position to leave room to pull
over. Both lookaheads respect the respective car's next checkpoint.
`{ kind = "route_ahead", distance = 6000, offset = 500 }` uses a fixed lookahead
from the victim in canonical centimetres. `{ kind = "position", position = [x, y, z] }`
selects a fixed world position. Support queries resolve the local road height;
spots behind a direct wall or on a substantially different level are rejected.
Route projections retain their segment index, so other-car lookahead needs no
invented progress state and cannot skip a required gate.

Defaults are `setup_ms = 5000`, `wait_ms = 4000`, `trigger_ms = 1200`,
`radius = 300`. The default attack admits targets at least 2000 cm behind.
The bot brakes into its site and launches when the victim's short linear forecast
enters estimated interception reach. Reach includes the bot's throttle distance,
using its existing acceleration tiers and current power over at most three
seconds. This excludes turning, traction and future inputs, so it is an estimate.
Timeouts, lost targets and resource limits release the ambush into cooldown.

Track sidecars can also define `ambush_traps`. A trap opens when an eligible rival
has cleared `setup_after` required checkpoints, and stays active through
`launch_after`. The counts include completed laps. The bot can set up with the
rival outside combat range and hold until the window closes. At `launch_after`,
an opponent must enter `launch_radius` of `launch_near` and pass the configured
combat checks before the bot attacks. The bot ranks rivals using
`attack.target` and `attack.target_group` both when choosing a reachable
waiting position and when launching. It prefers the first authored trap for
equally ranked setups. Positions use world centimetres. On Four Dimensional
Vertigo, these windows are adapted from Java's Masheen encounter.

The ambusher preset uses `attack.target = "leader"` to prioritize the
highest-placed eligible rival. Automatic campaign lineups set
`attack.target_group = "humans"`. Freeplay, including campaign encounters
opened in Freeplay, uses `"any"` so a leading bot can be the target.
Custom profiles can set these fields or use `attack.target_player` to pin
an ambush to a roster slot.

Bundled and custom sidecars use the same schema:

```toml
music = 26
[ai]
roles = ["ambusher", "focused_racer", "racer", "hunter"]
ambusher_car = "masheen"
ambush_traps = [
    { position = [-14000, 0, -48000], setup_after = 1, launch_after = 3, launch_near = [-5600, -47600], launch_radius = 29665 },
]
```

If an encounter requests an ambusher, `ambusher_car` reserves that role for the
named model when it appears as an eligible automatic opponent.
Roles repeat to fill the configured bot count; campaign presets retain encounter
order, while random/menu lobbies shuffle assignments. Explicit `race.ai` overrides
the role list. Spots describe road elevation in canonical centimetres and are
shared by all ambushers, independent of their models. At most 16 roles and 64
locations across spots and traps are accepted. Locations are part of content
agreement. Finalized profiles and sidecars
travel through the existing lobby content transfer.

## Controllers

### Recovery

`recover` detects an immobilized chassis from actual displacement, not indicated
speed or wheel spin. A moving car taking a wide corner must not be put into
reverse merely for failing to approach its target; navigation owns that failure.
The reverse steering target uses the active local path waypoint, so escaping a
wall does not demand a direct turn toward a checkpoint behind it.
Brief airborne intervals pause ground-time stall history rather than erasing it;
they still cancel reverse control so air controllers can act.
Settings: `stalled_ms` 2000, `reverse_ms` 1000, `progress_distance` 150.
After a stall, it reverses with steering for a bounded interval. Repeated failed
attempts alternate steering; progress resets the retry history. It yields when
airborne or without a goal. It never teleports or directly rights a car.

AI and player guidance use `Track::racing_route()`: the circuit wraps before a
trailing `po` marker after the last required gate. Ordinary points beyond that
boundary belong to auxiliary roads and remain in the original `Track::route`.
Earlier off-route markers cannot truncate required gates, including stage 26.
See [stage-3 diagnosis and qualification](ai-stage3.md) for the repair-road detour
bug, repeated-lap measurements and remaining traffic/repair planning work.

Route guidance is derived from current position and authoritative checkpoint
progress. It holds no additional traversal history in rollback state.

### Air control and stunts

Advanced presets use lightweight angular and ballistic estimates, followed by
live feedback. They compare the distinct configured maneuvers against the power
and protection target. The award estimate calls the same pure scoring calculation
as physics; pending reward affects stunt choice, never grants power or completes
a repair prerequisite. Once enough reward is pending, the driver prepares to land
instead of performing opposite loops that erase it.

The bounded angular estimate tracks the two opposing actuator channels, onset,
growth, caps and release for one axis. It does not run vehicle movement, contacts,
RNG or hypothetical race ticks. A complete stunt is preferred when feasible;
when none fits, a short flight can admit a partial rotation only if its expected
reward meets the resource target, then yield to landing feedback. The
ballistic window accounts for Down's direct lift. Rolls can combine Up+Down with
lateral input to gain airtime without repeatedly unbalancing pitch channels;
preparatory lift is reassessed against the current pose and a bounded hold.
Small banking corrections adjust the landing line without another full roll.
These are local estimates, not a proof of collision-free landing.

`Stunts.predict_maneuvers = true` explicitly enables the more expensive reference
mode: it compares full coupled-solver flights and checks checkpoint, corridor,
damage and upright landing. It is retained for diagnostics and custom profiles,
not enabled by default. See [motion prediction](ai-prediction.md).

`stunts` levels the car in flight even at full power. Below `power_below` (70),
it can choose `roll_left`, `roll_right`, `front_flip`, `back_flip`, or partial-turn
`tabletop_left`, `tabletop_right`, `front_tabletop`, `back_tabletop`. It requires
`min_height` (1000), respects `max_maneuver_ms` (2200), and begins landing feedback
when only `landing_margin_ms` (500) remains. A new trick also requires being within
45 degrees of upright with low angular motion; a tumbling car recovers first.

Maneuvers end at the next upright orientation rather than one revolution from
the launch tilt. Pitch control accounts for bank angle: it reverses when rolled
over and yields to bank correction when it would mostly change yaw. The landing
controller remembers the launch upright pose for a scoring maneuver, or chooses
the nearer equivalent upright pose when no stunt was started, including
pitch/roll of 180 degrees. Its damping horizon and angular tolerance tighten as
estimated contact approaches, and it keeps correcting a disturbed car near the
ground. Stable shallow hops still yield to ordinary driving. These controls live
in `ai/stunts/attitude.rs`; physics and resources remain exclusively solver-owned.

`reserve_below_ms` (default 0, disabled) also requests a stunt while power is
still full but its decay-protection reserve has less than the configured time
remaining. This uses simulation time, including the solver's fractional reserve
counter. Airborne power does not decay, so checking only `power_below` misses
opportunities to replenish a nearly empty reserve. The advanced racer enables
this at 2000 ms, uses `min_height = 300`, `max_maneuver_ms = 2200`, and
`landing_margin_ms = 350` to use ordinary jumps. Height remains in legacy world
units (100 units per rendered metre). A short jump still yields to landing
stabilization; the reserve threshold never overrides the flight-time budget.

`max_maneuvers` (default 1, range 1–4) allows chaining. A new maneuver requires
returning upright with low angular motion and having another feasible flight
window; the landing margin is never spent to squeeze in another stunt. These
use the terrain forecast described below. Landing stabilization aligns to the
estimated support normal rather than assuming every landing is level.

Bots can also choose a permitted left/right roll to bring their predicted
landing closer to the checkpoint-bounded route, or toward a combat/repair
target. This works at full power: navigation is a separate reason to maneuver.
It uses the original trick inputs' lateral chassis movement, with the same
height, orientation, maneuver-count and landing-time budgets as power tricks.
The advanced presets permit both roll directions, backflips and front/back/left/right
tabletops. Focused racers retain their forward-flip preference. Reward profiles
compare racing/power navigation proposals with reward-sized scoring styles. Full
solver safety checks apply in reference mode; normal feedback does not promise
the same proof. Explicit repair navigation uses ballistic point interception
without replaying seven short full-physics candidates per tick. A single full roll may not close a
large power deficit even when a tabletop can. Short flights prioritize landing;
this is local correction, not global airborne pathfinding.

During stable flight, the controller compares **Up**, **Down**, and **Up+Down**
in trick mode. Up supplies forward chassis translation; Down supplies lift.
Together their pitch effects balance; individual directions also rotate pitch,
so their fixed-pose navigation forecasts are limited to 100 ms and reassessed
each tick. Attitude and landing corrections retain priority. A short input-aware
forecast compares each hold against the current control and enables it only when it improves projected route
progress (without materially worsening lateral error), or approaches a repair/
combat target. It never replaces a pitch, roll or landing correction, and stops
reserving this boost when only the landing margin remains. It is independent of
power rewards. The source solver lets Left/Right overwrite Up's horizontal
translation, so rolls do not secretly receive an additive forward boost.

Before a new scoring maneuver, a near-upright, slowly rotating car checks its
whole predicted flight for wall collisions. If neutral flight is blocked, the
controller tests balanced Up+Down lift/forward boost over a quarter, half or all
of the remaining hold budget, then individual Up and Down holds if needed.
Individual holds are capped at 100 ms because pitch evolution is not modeled.
The budget comes from `max_maneuver_ms` and the landing margin. Only a candidate with a supported landing forecast and a clear arc is
accepted. It applies one ordinary input and forecasts again next tick; no
persistent force or scripted takeoff is added. Cars already tumbling continue
through attitude recovery instead of trusting a fixed-pose estimate.

Individual-direction coverage checks that repair interception selects Up alone
or Down alone when the combined movement misses the target. Real simulation
steps at 21/120 Hz verify each input's translation direction and accompanying
pitch rotation in both heading frames and equivalent upright poses. These
checks do not qualify the fixed-pose forecast as an angular rollout.

Landing, interception and wall-flight queries share one ballistic trajectory
implementation. Wall checks analytically intersect horizontal crossing intervals
with the complete vertical parabola, including its apex and input release.
They cannot miss a thin wall merely because sample endpoints are clear. Future
car collisions, changing attitude and actual ramp contact remain outside this
estimate; whole-race reliability still requires playtesting.

Tabletops reverse after the actual source award threshold, then return to the
original upright orientation. The controller remembers awarded axes so it does
not overwrite a tabletop with a less valuable same-axis full turn merely to
score again. Navigation can still justify that turn. This one-axis rollout is
not a full coupled attitude/contact predictor.

AI and the HUD share `AerialControl`, a read-only query of the source solver's
input gates. Recovery cannot use normal trick translation. It releases latched
directions before attempting rotation and omits the trick button, which would
brake the drivetrain in that state. No player input or physics rule changes.

### Resource approaches

Repair goals can commit to an ordinary ramp run-up for an elevated ring, then
yield to airborne interception. A shared finite approach segment preserves the
arrival direction. The plan has bounded time/progress and failure memory; it
cannot grant a jump or repair. Launch/landing forecasts still approximate the
actual ramp-contact trajectory.

A `{ kind = "power" }` goal uses the shared ramp approach and flight controller.
Advanced racers prioritize repair, power, then racing; deliberate power searches
begin below 85, or when a positive full-power reserve is about to expire. A zero
reserve at healthy power does not force a detour. Ramp entry and exit must lie in
the racing corridor and advance the current checkpoint leg. Each launch is tried
at most once per leg, with bounded search and cooldown. A useful approach survives
an objective change: repair preparation reuses the same power memory.

Power approaches also check the road beyond the ramp. A natural or boosted
overflight keeps its line when the estimated arc clears the obstacle. If
the straight jump falls short, the planner checks diagonal run-ups on both
sides of the ramp. The selected line must have a supported climb, a clear
flight and a clear continuation along its takeoff direction past the wall.
The stunt controller uses the side line as its landing target. An obstructed
opportunity with no qualifying line is skipped.


### Driving

`drive` synthesizes one ordinary input after planning. It steers toward the
refined target, brakes above the final speed limit plus a small tolerance, and
otherwise holds throttle. It yields in flight, allowing independent
air control. Settings: `cruise_speed` 180 (1–500), `corner_speed` 70 (at most
cruise speed), `corner_angle` 35 degrees, `slow_distance` 1800,
`steering_deadzone` 5 degrees. The requested speed is capped by the car's maximum.
Nearby repair rings and sharply misaligned targets use corner speed.

| Planner | Settings and behavior |
| --- | --- |
| `corners` | `braking` 4, `preview_angle` 25°. Looks beyond the immediate route target and computes a braking envelope before bends; `slow_distance` reserves approach room. The braking value is an estimate, not a change to the car's brakes. |
| `traffic` | `horizon_ms` 750 (1–3000), `clearance` 240, `pass_offset` 600. Predicts closest approach from actual relative motion for oncoming cars only, chooses the nearest conflict and creates a bounded steering dodge without reducing speed. Centered encounters choose the driver’s own right. |
| `obstacles` | `contact_only` false, including advanced presets; `horizon_ms` 1000 (1–3000), `clearance` 180, `avoidance_angle` 35°. Sweeps a footprint-expanded segment against finite one-sided walls. A directed visibility graph commits to a local detour, or retains a viable ramp launch. If unavailable, tries turns of the configured angle and twice that angle (capped at 80°); stops when neither side is locally clear. Allows escape from an inflated safety skin. Ramps are not treated as walls. |
| `stability` | `countersteer` 35% (0–100), `handbrake_turns` true (false in the advanced racer), `handbrake_angle` 75°, `handbrake_min_speed` 80. Optional sideways-velocity compensation and handbrake turns. Place before obstacles to check the corrected path. |

## Ownership and extension

Four ordered ECS stages run once per deterministic simulation tick:

1. `AiSystems::Sense` builds a compact, slot-sorted immutable view. Every bot
   sees the same pre-motion world; ECS query order cannot affect target ties.
2. `AiSystems::Think` installs plans only at agreed application ticks, then refreshes
   live route guidance. Shared slower-clock jobs select `TaskPlan` objectives,
   resource routes and expensive controller advice.
3. `AiSystems::Control` updates controller memories, chooses an exclusive
   controller and produces `ControlIntent` through shared movement capabilities.
4. `AiSystems::Act` is the sole AI writer of ordinary player inputs.

Modules under `crates/nfm-sim/src/ai/` own navigation, combat, repair, recovery
and stunts. `planning/` owns independent driving refinements. Profiles are
immutable data shared through `Brain`. Tactical behavior instances own memory
inside `AiState`, including preempted behaviors' timers. Route guidance is derived once per car/tick, and power planning is shared per
car rather than copied into each objective. `AiState::goal()` and
`controller()` expose choices without letting presentation mutate decisions.
`AiState::objective()` distinguishes why the car is acting from its movement
`goal()`. Route projection stays current even while a detour owns movement. All
persistent commitments and timers participate in canonical rollback state;
the active plan and pending frozen planning source are also saved. Control intent
is derived. See [planning clocks](ai-prediction.md#planning-and-control-clocks). Perception converts legacy physics
into canonical right-handed coordinates.

### Shared observations and queries

`ai::Perception::cars()` and `Simulation::ai_observations()` expose the most
recent slot-sorted observations, sampled before movement in the AI tick.
Policies share a read-only `Context`: car observations, race standings/outcome,
remaining laps, signed along-route gaps and `geometry()` queries. Leader pursuit
uses actual race standings. No policy mutates the world or physics through these views.

Observations expose power/reserve/damage, immutable car handling coefficients,
angular motion and independent solver contact facts. Wheel support and the
settling/traction latch remain separate; neither claims to count touching wheels.
Wall contact describes the last completed solver pass. Ground-throttle estimates
call the existing speed rule at the observed power/speed, before traction and
collisions. Positions use canonical centimetres, velocities centimetres per
authored update, and angular rates degrees per authored update; use
`TrackView::velocity_per_second` for time-based planning.

The immutable track index provides checkpoint-bounded route projections,
distance/lookahead, raw route hints, terrain height/normal/skid metadata and the
same swept wall-clearance query used by obstacle avoidance. Authored route
elevations can be placeholders; projections use horizontal distance and terrain
queries supply physical support. No road width or mesh friction is invented.
Unknown mesh skid class is `None`. Bridge queries choose support below the
query point, rather than treating an overhead deck as ground.

The ballistic landing estimate samples future horizontal positions against
support geometry at 40 Hz, for at most eight seconds, independently of simulation
frequency. Its `sampling_seconds` is the numerical search interval, **not** an
error guarantee. It uses current velocity, gravity and nominal wheel offset;
it excludes future control inputs, other cars, side/roof impacts and the rotating
four-wheel footprint. Stunt timing falls back to the local ballistic estimate
when no landing is found. Real contacts remain entirely solver-owned.

`TrackView::landing_with_air_input` additionally estimates the source-ordered
chassis translation from a specified input held briefly, followed by neutral
flight. It assumes active trick mode and fixed attitude/heading; it does not
simulate angular evolution. AI compares holds of at most 250 ms only near a
stable upright pose. A whole-roll prediction requires a richer angular model.
The returned velocity remains the wheel velocity, excluding the direct chassis
translation. These estimates use no simulation mutation or physics RNG.
Existing traffic/interception policies forecast other cars' linear motion;
future collision-aware or multi-input forecasts can share the query layer.

Indexes rebuild when the track changes. Tick-local views rebuild during replay;
only behavior memories belong in rollback snapshots. Repair policies read damage
and repair availability directly. There is no duplicate repair-event stream or
generic mutable history store.

### Java reference and scope

Java's [route and ramp choices](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1233),
[wall-contact memory](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1889)
and [stunt phases](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1984)
motivate shared route/terrain/contact information and separate maneuver/landing
phases. [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409)
defines the trick inputs' actual movement. Stage-number conditionals, wall-hold
heuristics and ambush scripts are not copied wholesale: policies can consume
these observations when a demonstrated behavior needs them. The physics port
is unchanged by this AI work.

Ordinary race guidance follows turn and ramp hints. Half-pipe hints remain in
the authored route for optional maneuvers. Four Dimensional Vertigo marks the
upper loop off-route after checkpoint 12 so the race line and checkpoint
arrow guide drivers onto the lower southbound lane. Both checkpoint openings
still govern progress. The heuristic airborne controller keeps the current
input when a proposed lateral correction would turn a valid gate crossing
into a miss.

To add a goal/controller, add its typed config and state variant, module,
dispatch, validation, and canonical memory digest. To add a driving planner,
add a `DrivingPolicy` variant and its refinement module. `DrivingMemory` holds
one typed `PolicyMemory` per ordered policy; obstacle blockages are saved there,
while stateless policies store no decision history. Extend that explicit memory
and its digest for stateful planners, keeping perception read-only.
Keep safety speed caps monotonic. There is no string registry, opaque callback
state, physics mutation, or extra networking path per behavior.

Snapshots include all behavior memory: route acquisition, recovery anchors and
attempts, target/cooldown timers, stunt sequence counts and the chosen landing pose. Perception and intents
are rebuilt after restores. GGRS transports only human inputs; peers recompute
bot decisions on prediction and replay. AI reads no wall clock and consumes no
physics RNG. Integer-only typed Postcard configuration is BLAKE3-fingerprinted;
profile order, planner order/settings and implementation version are agreed
before racing. That earlier qualification used AI driver v14 / network protocol 53.

## Verification and remaining work

Tests execute real vehicle motion and race rules, including:

- Practice race completion, faster versus conservative profile finish times,
  stage-1 first laps within 28 seconds at 21, 60 and 120 Hz, with rollback equality.
- Six mixed-model racers (with the inactive human off-track) on stage 1 at
  21 and 120 Hz: at least four finish their first lap within 35 seconds for each
  of three fixed seeds.
- Displaced racers merge forward, clear their next checkpoint, and replay
  exactly at 21/120 Hz; required gates remain mandatory after wide turns.
- Contact-activated racers escape solid blockers with exact rollback replay.
- Less collision damage with wall avoidance and oncoming-car dodging than
  with those planners disabled, while still passing the obstacle.
- Better closest approach with interception than direct pursuit in a crossing
  scenario; actual collision damage with combat pursuit.
- Reachable opportunity selection with stable ties, gap/resource admission,
  and early abandonment of blocked chases.
- Authored and computed ambush sites, intentional waiting without creep or stuck
  recovery, actual attack damage and timeout release, with exact replay at 21/120 Hz.
- Multiple-human target preferences with AI fallback/strict filtering, shared
  spots used with Tornado Shark/La Vita Crab/M A S H E E N geometry and handling,
  and custom encounter metadata preserved through content transfer.
- Stunts, multi-maneuver rotation, upright landings and power rewards.
- Full-power left/right airborne route correction at 21/120 Hz, reduced actual
  first-contact lateral error, upright landing and exact rollback equality.
- Paired Up/Down lift and increased landing range at 21/120 Hz with exact replay,
  wrong-way rejection, and combined-input translation checked against the solver
  in normal/inverted heading frames.
- Gate-bounded route queries, bridge/mesh/ramp support, rough-road metadata,
  wall clearance, and slope-aligned landing feedback.
- Seven disturbed/equivalent upright landing poses at 21/60/120/240 Hz, requiring
  an upright first full contact and at least 95% of launch speed, with rollback.
- Rejoining an outgoing road after a simulated wide-corner impact, checkpoint
  preservation, wrong-way rejection and rollback at 21/120 Hz.
- Repair detours followed by resumed racing, stable target ties, behavior order
  and independent repeated instances.
- Full-state GGRS equality for tactics, chained stunts and the existing driving,
  repair and maneuver scenarios; direct/relayed networking convergence.

A controlled stage-1 Tornado Shark run (one bot, neutral human, seed 0, no start
countdown) measured these first-lap times before and after bend anticipation and
chassis-based recovery:

| Simulation rate | Before | After |
| --- | ---: | ---: |
| 21 Hz | 32.0 s | 25.9 s |
| 60 Hz | 34.0 s | 24.5 s |
| 120 Hz | 37.0 s | 23.5 s |

This improves pace without physics bonuses, but does not reach a skilled human's
reported 20-second lap. Mixed-car traffic and other tracks still need playtesting.
The heading correction described below also restores the existing stage-26
completion test at both 30 and 120 Hz.

Default-pack qualification also covers the full opponent pool rather than only
the first seven catalog models. Historical qualification in 90 fixed stage-1 races at 120 Hz (six bots,
three seeds and 15 lineups in each of two independently chosen lineup sets),
removing generic wall detours from the racing preset changed these totals:

| First-lap result, out of 540 bot entries | With wall detours | Racing preset |
| --- | ---: | ---: |
| Completed within 25 seconds | 190 | 240 |
| Completed within 35 seconds | 436 | 442 |

An 18-race regression samples both sets and checks front-pack pace and overall
completion. The improvement is uneven: some individual lineups get worse, some
cars are destroyed, and this is not a guarantee of 20-second laps or expert play
across all stages. Better racing lines and landing/power management remain work.
That historical comparison changed only preset composition. Current advanced
presets use contact-activated detours, and retain the same 18-race pace regression.

AI perception now accounts for Java's pitch-inverted heading representation.
A car with pitch and roll both at 180 degrees can be upright while facing
opposite its stored yaw. Java sends `zyinv` from `Mad.drive` to
[`Control.preform`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1861)
and offsets the steering heading by 180 degrees. Our AI previously used raw yaw,
so a successful stunt could leave a bot steering away from its route and becoming
trapped. Perception now supplies the effective heading to driving, recovery,
combat and stability policies. The solver and rendered pose are unchanged.

A separate qualification runs each of the 16 models alone against a neutral
human on stage 1 (seed 0, four laps, 140-second budget):

| Rate | Models completing before | After heading correction |
| --- | ---: | ---: |
| 21 Hz | 15/16 | 16/16 |
| 120 Hz | 6/16 | 14/16 |

This measures completion reliability, not competitive pace or traffic behavior.
At 21 Hz the mean first lap stays 22.75 seconds: avoiding the post-stunt failure
does not solve the remaining pace gap. King and DR Monstaa still fail the
120 Hz full-race budget. A focused motion/rollback test covers equivalent
upright poses after tumbling, including multiple accumulated revolutions, at
21/60/120/240 Hz. Real-stage regression tests require Drifter, Lead Oxide and
Formula 7 to complete four laps at 21 and 120 Hz.

The subsequent landing/route changes were also evaluated against AI v6 with the
same deterministic inputs. Six-model packs use seeds 0–2 at 21/120 Hz; model slots
are `1 + (seed*4 + slot*7) % 15` in catalog order, excluding the human's catalog-0
car. All six bots use the racing preset so combat detours do not obscure driving.
Each row below contains 36 bot entries. An unfinished lap counts as 90 seconds
in the bounded mean; these are reproducible scenarios, not a statistical claim
about all lineups.

| Stage | First-lap completions before / after | Bounded mean lap before / after |
| --- | ---: | ---: |
| 1 | 34 / 35 | 30.6 / 26.8 s |
| 3 | 33 / 31 | 53.5 / 54.9 s |
| 17 | 33 / 33 | 60.3 / 60.7 s |

In the separate four-lap solo-model test, all 16 models now finish within 140
seconds at both rates (previously 14/16 at 120 Hz). The bounded mean race time
at 120 Hz improves from 103.9 to 98.2 seconds; at 21 Hz it changes from 99.6 to
100.5 seconds. This improves landing/route reliability, but stage 3 still regresses
in this sample and consistent expert pace is unqualified. Broader steering
prediction and racing-line replacements were not retained because their gains
on stage 1 did not survive the other track and focused tracking checks.

These scenarios qualify those capabilities, not every combination or track.
The local obstacle graph is not a global navmesh. Passing considers
the nearest predicted conflict rather than globally optimizing a crowded pack.
Interception assumes constant target velocity and reachable maximum speed;
sharp turns or low power can invalidate that estimate. Repair detours do not
plan a global path. Landing estimates do not sample future terrain. Better racing
lines, learned track-specific speed profiles, pack tactics and terrain-aware
landing prediction can build on these boundaries after representative playtests.


## Proactive obstacle qualification

```sh
cargo test -p nfm-sim obstacle_tests
cargo test -p nfm-sim --all-features perception
cargo test -p nfm-sim --all-features default_racer_routes_around
cargo test -p nfm-content --test loading nimi_clears
cargo test -p nfm-content --test loading report_stretch_obstacle_navigation -- --ignored --nocapture
```

The headless scenarios use ordinary race ticks and inputs. Racers and aggressors
steer around a tall wall before contact, with exact detour-memory replay in both
physics modes. Natural ramp jumps and balanced airborne lift clear real walls at
20, 21, 59, 120, 144 and 240 Hz. The lift scenario isolates obstacle decisions
from route-progress rewards, checks a subsequent upright landing, and compares
every GGRS snapshot. Query tests reject tall walls, low-speed/incorrect-level
launches and an overhead obstruction on the approach. Geometry tests cover thin
walls, apex collisions, release timing, directed front/back visibility, changing
height and degenerate trackers.

The basic driver can carry a physics-checked clearance prefix to the next
planning update. Each command still needs matching motion, checkpoint
progress, and live control inputs. The Stage 26 regression checks that Nimi
crosses the small opening ramp in the full starting grid at 120 Hz.

The earlier full Stretch Nimi qualification passed at 21/120 Hz in both physics
modes. V22 route replanning regressed three full-stage timing checks; v23's
physics-validated obstacle feasibility restores them while retaining the focused
ramp/wall replay matrix. One mixed-pack stage-1 pace regression remains; see
[AI testing](ai-testing.md). The old
default-racer test required a collision before avoidance; it now requires passing
without contact, retaining its solid-clearance and replay assertions. The corridor
fixture's left wall was also oriented toward the interior, matching its intended
closed-corridor geometry under one-sided queries.

The broad run has 166 passing, 23 failing and 32 ignored simulation-library tests.
Content retains three baseline landing, two race/AI and one baseline continuity
failure. Existing experimental landing/ramp/recovery and Java source checks pass;
this work changes AI decisions and estimates, not the physics rules. Race-content
fingerprint v36 and wire protocol 82 prevent mixing the changed decisions with
older builds. No new dependencies or AI-specific physics bonuses are introduced.

### Compound bumper rails

Obstacle perception uses the authored collision boxes, not the appearance or
name of a model. Inside an inflated safety volume, a horizontal steering probe
chooses a horizontal escape face rather than demanding vertical movement through
the top of a low barrier. Changing-height probes retain their vertical checks.
Component tests cover both source rail/post models in all cardinal placements;
ordinary racing-input tests steer around the compound bumper posts at 21/120 Hz.
This does not qualify expert pace on every track. The optional
`report_bumper_rail_pack` content diagnostic runs a six-bot stage-7 pack without
a stage-specific runtime exception or a tuned lap-time acceptance threshold.

Visibility-graph edge checks reuse a per-search list of solid faces overlapping
the complete origin/end height range. This avoids rescanning floors and unrelated
scenery for every edge. The exact one-sided geometry and source tracker ordering
remain unchanged; differential tests compare hit indices and distances against
the complete scan, including sloping query segments.


The NFM 2 El King tracks (17/18 in the combined catalog) explicitly retain one
hunter slot alongside racers and opportunistic attackers. Existing M A S H E E N
and other authored specialist encounters keep their metadata. These are encounter
roles available to any compatible car, not runtime model/stage branches.


[Granular repair investigation](ai-repair-investigation.md) describes the
current real-track phase regressions and remaining ground-alignment failures.
