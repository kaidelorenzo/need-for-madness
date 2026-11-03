# Shared AI navigation geometry

`TrackIndex` owns a derived `NavigationMap` alongside circuit projection and
terrain queries. It is built when the immutable track changes, shared by all
cars, and rebuilt from the same content after loading a simulation. It is not
rollback state and never changes the physics geometry.

## Static facts

The map contains:

- The source indices of finite, cardinal collision walls.
- Finite supporting polygons from actual collision trackers.
- Connections where supporting polygons meet or overlap at the same height.
  Each connection retains its actual seam/overlap polygon.
- Connected inclined surfaces with compatible uphill directions. Opposite
  approaches remain distinct ascent features even when their surfaces meet.

Tracker support polygons are clipped to all their finite bounds, including Y.
Overlapping horizontal footprints at different heights do not establish a
connection. A single shared corner supplies no usable passage. Spatial buckets
limit surface-pair discovery; large surfaces use an explicit broad-phase fallback.
All iteration and feature ordering are deterministic. Decorative rough-road
polygons do not establish physical support: their old generated triangle list
and height queries have been removed. The original artwork is retained.

Connections allow one centimetre of height disagreement, reflecting the integer
centimetre coordinates of source content. This is a navigation classification
precision, not a collision tolerance or a physics adjustment. Footprint width,
wall clearance and actual motion are checked separately.

A ramp feature's ID is its lowest source tracker index. Its constituent tracker
indices still identify individual physical faces. These IDs refer to this
loaded track, not built-in model names, stage numbers or an authored jump type.
Custom content uses exactly the same derivation.

## Car-specific queries

`TrackView::ground_route` returns the full geometric corner sequence and its
length, including a one-point result for a clear direct route. It uses the
cached wall classification and `petgraph` A* over directed visibility edges.
The source walls' one-sided behavior and the car's requested clearance determine
which edges exist. Edge construction remains query-dependent: different cars,
clearances and heights cannot blindly share an identical route graph.

The existing local budget explores at most eight blockers. Invalid requests,
exhausted search budgets and unreachable explored geometry have distinct
`RouteError` results. A budget failure does not prove that no global route exists.
Driving retains the active route segment for steering/corner preview; nearby
repair opportunities use the same route query. The former `wall_detour` API and
handwritten shortest-path routine have been removed.

Launch queries fit a footprint-wide lane through a ramp feature. Connected,
rising faces extend that lane through their shared passages to its final crest.
Approach clearance follows the piecewise support path; a chord through a
compound ramp is not substituted for that path. The narrowest support sections
bound lateral freedom. A face too narrow for the footprint cannot extend a run.
The terminal slope supplies the launch direction/grade estimate. Ordinary power
run-ups, repair launches and wall-jump estimates share this construction. A car
already on a ramp uses its current support for the remaining approach.

Power tasks remember ascent-feature identity rather than treating each face of
a compound ramp as an unrelated power opportunity. Selecting a lane, estimating
its landing and forecasting ordinary controls remain car-specific operations.

Power maintenance has two thresholds, using existing configuration. On-route
launches aim for the stunt controller's `power_below` (98 in advanced presets),
while `Power.below` permits deliberate detours (85 in advanced presets). A top-up
lane must contain the authored route at its entry and exit, within the actual
footprint-inset ramp boundaries. Checkpoint, landing-time, corridor and strategic
investment constraints still apply. This avoids waiting for a large deficit
before using a natural jump, without chasing off-line ramps for a tiny reward.
Ground and airborne power decisions share the same deficit/protection predicate.
A full bar without protection, or with an expiring countdown, still warrants a
useful on-route stunt. Zero protection alone does not justify leaving the racing
line; configured detour thresholds retain that separate decision.
Advanced combat/ambush presets prioritize feasible power opportunities after
repairs, before attacks. Protected full-power drivers remain free to attack.
Airborne control still selects and validates real stunt inputs and landing rewards;
there is no resource bonus or instruction to stunt on an unsafe hop.

Visibility is evaluated lazily through `petgraph::visit::EdgeFiltered`: A* asks
for the edges of the nodes it expands, rather than testing every possible edge
before the search. Distances are also evaluated on demand. Directed neighbor
order is unchanged. When no path is found, blocker discovery still scans edges
in its original order before expanding the graph, preserving route/tie choices.

One launch query shares exact visibility results across its ramp alternatives.
The private `GroundRoutes` object borrows one immutable track/navigation map at
one fixed clearance; keys include both directed 3D endpoints, including height.
It is dropped when that query ends. Different conservative broad-phase wall
subsets can reuse a result because each includes every wall intersecting that
edge. Hash-map iteration never makes decisions. No old car state, cross-tick
route, or partially finished search is reused.

`TrackView::ground_route_in` accepts a convex horizontal goal region, including
a segment or point. It searches for a reachable join point instead of requiring
one exact alignment marker. Launch queries first try the requested alignment
segment, preserving repair-ring aim, then consider the footprint-wide run-up
region. They rebuild the chosen ramp lane and check its remaining support path.
Power launch selection uses the found approach length. Repair selection retains
its interception-distance and entry-proximity ordering. Geometric reachability
is not a vehicle travel-time guarantee.

An active approach can advance toward the crest once the car is inside its usable
lane, even while heading alignment finishes. A grounded car beyond the crest
retires that attempt rather than circling back toward an exit behind it. Repair
attempts reuse their existing failure/cooldown rules; airborne control remains
responsible for an actual launch.

## Shared race knowledge

All strategies receive the same observed racers through `Context::cars()`:
position, motion, power, damage, active status, cumulative checkpoint progress,
distance to the next checkpoint and projected course position. `standings()`
provides the race order; `route_gap(player)` provides a signed along-course gap
including completed laps, rather than confusing nearby cars on different parts
of the track. Missing projections remain unknown, not a zero gap.

Combat targeting uses these facts for leader selection and engagement gaps.
Strategic repair compares the detour against the remaining race and rivals'
projected arrivals. These are shared observations and policy estimates, not
access to opponents' future inputs or permission to skip checkpoints.

## Maneuver admission from current motion

The full coupled stunt rollout starts with the observed attitude, velocity and
stored actuator channels. It can qualify a moving takeoff without first requiring
a nearly motionless upright pose. Actual predicted landing, damage and corridor
checks provide admission; analytical fallback estimates retain their stability
prerequisites. See the moving-takeoff regression in [AI testing](ai-testing.md).

## What the map establishes

Support connectivity is geometry, not a promise that a car can make a turn,
clear a wall or complete a jump. The production motion forecasts still qualify
approaches and maneuvers. They retain actual speed, power, damage, rotation,
actuator state and copied randomness. Neither the map nor the route finder can
award checkpoint progress, power, repair or an extra jump.

Open-ground routing currently uses bounded visibility search. The support
connections guide compound ramp runs; they do not yet constitute a global route
finder through every ground region, bridge and airborne transition. In
particular, a geometric route edge does not by itself verify continuous support
under the car. Extending those queries should reuse this map and motion
admission rather than add a second per-behavior terrain classifier.

AI agreement is v38. Content agreement adds a physical-navigation-surfaces v1
tag for the removed derived triangle payload; wire schema is 136 and the
movement-model tag remains v86. No physics behavior changed.
See [AI testing](ai-testing.md) for current qualification and limitations.


## Required checkpoint constraints

Forecasts share actual collection rules and an incoming-route passage plane.
`TrackView::checkpoint_approach` supplies the incoming authored direction; it
returns unknown for checkpoint-only fallback guidance. The gate's thin collision
axis is not always its incoming travel direction. Forecasts also distinguish the
final straight from an earlier leg which crosses the same infinite plane.

A predicted uncollected bypass is distinct from not yet reaching the gate within
the search horizon. Ground control may slow down to avoid the former. Power-flight
admission checks the same obligation, owned by the task objective; repair-owned
preparation is not silently reclassified as racing. These constraints do not grant
progress or change the game rules. See [AI testing](ai-testing.md) for the qualified
first-pass cases and the limits of bounded forecasts.

## Checked maneuver continuations

Full-motion racing stunt admission now checks the continuation after the power
award. It uses the shared ground controller and current checkpoint progress to
continue toward the required gate. A predicted bypass or unsafe continuation
rejects the candidate; exhausting the finite horizon remains unknown rather
than proof of a miss. Repair-owned power preparation keeps its own objective.

When a candidate reaches both gate collection and an upright settled landing,
the complete input sequence is retained. Commands have motion/progress
preconditions and are consumed by the same controller in the real simulation.
An external displacement invalidates the remaining commands before the next
input. Immutable command storage is shared by rollback snapshots; cursor and
plan identity participate in the AI digest. The shared random stream is not a
precondition: its physical consequences can invalidate the following command.

A flight without a scoring maneuver can search bounded pitch/roll input pulses
when its ordinary continuation predicts a gate bypass. Durations come from the
existing decision cadence and maneuver budget. Landing feedback and ground
routing complete each pulse candidate; the search never accepts gate capture
alone while leaving the car capsized. Configured roll availability is respected.

These rollouts use the production motion solver and the extracted, unchanged
checkpoint/lap progression function. They do not recursively invoke predictive
steering or scoring searches,
start another scoring maneuver during continuation, predict opponents' inputs,
or grant progress to the live race. Unreachable gates and horizons ending before
the gate are still legitimate planning limits, not a global navigation guarantee.

## Feasible feedback and limited search horizons

Predictive steering refines a shared policy-feedback controller. When no candidate
improves the present racing-path cost, and ordinary steering is predicted to be
safe and avoid a gate bypass, the optimizer yields to that feedback when actual
wheel contact and an uncapsized chassis permit ground steering. This avoids
repeatedly favoring a small retreat over starting a necessary turn. Gate capture
and physical safety still take priority; literal repair/power approach alignment
keeps its existing constraints. Search horizons, car handling and physics are
unchanged.

Ground segments inside checked maneuver forecasts call the same feedback entry
point with a real private motion source. Turning off recursive steering search
must not also turn off the motion qualification that distinguishes actual solids
from inflated clearance rays. There is no second obstacle classifier or new
configuration switch. Bounded motion-only clearance checks remain available;
the feedback entry point never starts another predictive steering search.

Candidate feedback owns a rolling clearance-query cache, separate from rollback
AI memory. Reuse requires the current motion signature, complete RNG state,
timing flags and clearance radius to match; all remaining controls are checked
against the current target/limits. The consumed prefix is removed and its new
tail is simulated, preserving the entire configured horizon and the same safety
checks. Failed prefixes are reusable only while the same collision remains ahead.
A mismatch rebuilds the query. Live policy calls use the ordinary uncached path;
there is no shared mutable or cross-car cache.

Clearance forecasts follow the outgoing path leg once they cross the incoming
corner plane. Holding a nearby advisory point for an entire forecast instead
would command a U-turn after passing it, invent a collision with the opposite
rail and brake a valid approach. Point destinations without an outgoing leg keep
their point feedback. Cached and fresh queries use the same path controller;
reuse validates its future inputs, including changes to the outgoing leg. The
full horizon and all collision/damage checks remain in place. Checkpoint capture
is still verified separately by the race-aware maneuver and steering planners.

## Preferred space and physical clearance

Obstacle `clearance` is extra preferred space around the actual car footprint.
Detours first search with that space and the existing waypoint-capture allowance.
When it leaves no geometric route, they retry with the footprint and capture
allowance alone. Each retained segment records the selected extra clearance, so
following and previewing it use the same geometry that admitted it. This avoids
making a physically usable gap between pillars impassable through overlapping
comfort envelopes. No car, object ID or stage is special-cased.

When the current car already overlaps a preferred planning envelope, queries use
physical clearance until it leaves that envelope. The envelope includes the same
waypoint-capture allowance as path creation. A separate static occupancy query is
needed: a zero-length directed ray cannot report an already-overlapping start.
This is derived from the current geometry, without a remembered mode or timeout.
Retained segments use the tighter of their recorded preference and the currently
available space. Physical clearance and production-motion checks remain active.

Predictive-control identity uses the detour's first corner, rather than the
moving start position of a rebuilt path. Recreating a route to the same corner
must not restart a checked braking phase every tick. A changed corner invalidates
the plan immediately; ordinary outgoing-line updates use the existing staggered
replanning cadence. Literal resource approaches retain their anchored identity.

Momentum braking checks the footprint rather than the preferred envelope. Being
inside a comfort envelope is not zero physical stopping distance. Shared motion
qualification also checks a newly selected or retained detour before applying
that conservative momentum limit. Actual wall contact, added damage and unsafe
attitudes still invalidate clearance forecasts; predictive steering retains its
own production-physics checks. Geometry proposes routes, not proof that every
displaced pose can negotiate them quickly.

Candidate-local feedback keeps direct and detour clearance proofs separate, so
alternating queries do not replace each other's rolling trace. A selected-detour
forecast runs only when it can override an actual braking decision; without a
proposed speed limit, its result cannot affect control. Neither cache is live
rollback state or shared across cars.

## Survival requests during repair retries

An ordered survival repair goal remains a safety request when no usable repair
route is found or an attempt is cooling down. Later combat/ambush goals yield to
that request, while power-building and racing goals can continue moving the car.
Healing clears the request. Pursuit/ambush clocks continue advancing normally;
there is no new persisted state, damage threshold or task timer.

This follows configured priority: combat explicitly ordered before repair is
unchanged, and opportunistic `race_position` repair does not become a universal
combat veto. The default aggressor/hunter/ambusher presets put survival repair
first. Deliberately taking damage does not bypass the source physics or guarantee
that another impact will be survivable.


## Reusing an on-route power launch

When an authored racing path already crosses a selected ramp's usable entry and
crest, power maintenance keeps that movement request. The Power objective remains
active; driving and its checkpoint-aware lookahead follow the existing line.
The test uses the finite current/target/next polyline and footprint-inset launch
lane, rejecting a reverse approach, a missed edge, or a car already beyond the
crest. It does not extend a steering ray past its endpoint. A bare checkpoint
target lacks an established approach corridor and retains the explicit run-up.
Off-route opportunities also retain entry alignment and the committed ramp lane.
This avoids installing competing waypoints just because a shorter tabletop makes
a ramp eligible earlier. Repair's own interception approach remains unchanged.


## Steering after backwards landings

The shared ground-feedback controller reverses its steering correction when the
observed driving speed is negative. The source movement solver reverses yaw
response in that case (`movement.rs`, signed `n12`). This applies both to ordinary
reverse motion and to a legitimate backwards touchdown after a flip. Throttle
continues braking the reverse motion while steering brings the chassis toward
the requested heading. Ground and forecast driving use the same correction.
The equivalent upright 180° roll/pitch pose still uses the existing sensed
heading; no pose reset, special car/track branch or physics change is involved.
