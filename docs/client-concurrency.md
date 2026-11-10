# Client frame isolation

The graphical client owns an asynchronous simulation/session worker on Bevy's
`AsyncComputeTaskPool`. The main world submits controls and installs completed
views without awaiting simulation, rollback, AI searches or damage-mesh jobs.
Calculations run to completion; they are not divided into a per-frame work budget.

## Ownership

| Owner | Work |
| --- | --- |
| Main Bevy world | Window events, hardware input, menus, camera, audio presentation, asset/entity commits and render extraction |
| Race worker | Ordered simulation, navigation indexes, GGRS prediction/rollback, gameplay protocol processing and immutable view publication |
| Bevy compute pool | Parallel presentation particle updates |
| Background asset/geometry jobs | File parsing, previews, track/ground/backdrop preparation and damaged car mesh rebuilding |
| Shared background AI pool | Slower per-car planning and full-physics candidate forecasts, reduced in stable candidate order |
| Tokio runtime adapters | Socket readiness, I/O and timer wakeups; no physics or AI rules |

AI uses two deterministic loops. Perception, live route guidance, steering,
recovery and airborne feedback run every physics tick. Goal selection, route
searches and candidate forecasts run as one concurrent planning batch on a shared
slower clock. Cars are not staggered across ticks.

`race.ai_planning_interval_ticks` is an integer number of physics ticks (1–240).
When omitted, it targets approximately 20 Hz: 120 Hz physics plans every six
ticks. Interval 1 runs planning synchronously each tick. For longer intervals,
the initial plan is prepared before the first driving tick; thereafter a source
at T is planned for application at T + interval. Physics follows its
existing plan during that interval. Short single-car forecasts follow the cheap
controller to predict the application pose; these use the production movement
and checkpoint rules. Collision/progress checks reject obsolete command tapes.
Delayed results do not replace a whole live AI state. They update goal memories,
terrain proofs and steering proposals. A steering proposal requires matching
application motion; a mismatched proposal preserves the live steering phase.
Fast feedback checks its current demand and program validity each physics tick.
Recovery and in-progress maneuver state stay live. New aerial admissions also
require matching application motion.

All peers use the same source and application ticks, independent of task readiness.
An early result waits; a late result stalls that local simulation at its application
tick. Rendering stays independent. This provides lead time and parallelism, not a
guarantee that slow hardware can sustain the selected rate. Pending frozen inputs
and the clock are canonical rollback state; task handles are disposable. Restoring
reuses an identical task or rebuilds it from the saved source. Stable player and
candidate ordering preserve deterministic reduction. Shared physics randomness
and collision order are unchanged. Servers and tests use the same implementation.

The worker uses ordinary `futures` and bounded `async-channel` channels. It awaits
commands, native socket readiness or maintenance timers. A synchronous tick runs
on its background executor thread; it never runs directly in a Tokio task. It
yields between complete iterations so other background jobs can run. The existing
forecast pool also runs the owned planning batches. Heavy AI jobs never
queue in the frame-critical ECS pool. Nested forecast scopes use the same
background pool; candidate reductions retain their stable ordering.

## Views, events and lifetime

There is one pending presentation view. `force_send` replaces an obsolete view
without waiting for rendering. Each view contains the previous/current predicted
states, their publication time, readiness, diagnostics, canonical result and
bounded completed history. History uses shared immutable snapshots and retains
256 boundaries, matching presentation's existing bounded event-consumption model.
Audio and announcements consume those boundaries in order, including offline
play, rather than assuming every tick gets its own rendered frame.

The main world reads at most one view per receive pass. Snapshot interpolation
uses publication time and the simulation frequency. Network-only polls do not
restart interpolation. Coalescing presentation views never drops input commands
or rewrites canonical history.

Input/control commands have a bounded 256-entry queue. Queue exhaustion becomes
a visible race error rather than unlimited memory growth or silent loss of human
controls. This capacity is not an AI work budget. A persistently overloaded
machine cannot sustain the selected simulation rate merely by rendering more
frames; it must catch up or leave the session. Repeated departed-peer notices
are submitted only once per player, keeping lifecycle traffic out of the tick queue.

Dropping a race cancels its owned task and channels. A completed old job has no
route into a replacement race. Offline pause stops tick submission; a network
pause menu keeps the session running. An already submitted tick can finish after
opening the offline pause menu. Restart votes retain their round identity.

Only one damage-mesh job is outstanding per visual car. It owns immutable source
polygons and returns ordinary Bevy meshes. Further visual damage coalesces to the
newest geometry after completion. Main-world commits update mesh assets and
visibility; repairs restore collapsed groups without uploading zero-vertex
meshes. Removing the car drops its task.

Race loading assembles the definition, simulation state and track,
ground and backdrop geometry in background jobs. Preview preparation uses the
same geometry path. Main-world entity/material creation and GPU upload still
happen through Bevy's normal asset/render pipeline. Bevy also already enables
native pipelined rendering; this worker removes gameplay dependencies that
pipelined rendering alone could not remove.

## Networking constraints

Authoritative input deadlines remain fixed server-clock deadlines. Rejected
proposals receive receipts, relay mode forwards only accepted samples, and
canonical history overrides speculative hints. Casual P2P remains cooperative.

Gameplay I/O wakes independently of the main frame, but a race worker still
finishes its current synchronous simulation/replay batch before handling another
packet or input command. Transport admission and simulation are not yet separate
owners. A larger split would need arrival timestamps and ordered input/deadline
records so CPU backlog cannot turn a timely buffered packet into a late one.
Dedicated-server rooms retain their existing futures-based orchestration.

## Verification and profiling

Background-worker tests compare every completed boundary with the synchronous
simulation, including three AI cars and a restart. Additional checks cover idle
polls, interpolation timestamps and task cancellation. Menu, networking, rollback
and damage/repair tests exercise the same runtime paths.

Measure render-frame time separately from simulation publication age, queue
depth, tick work and replay work. Background execution isolates frame scheduling;
it does not guarantee a faster simulation or fix GPU/memory-bandwidth limits. Frame-drop logs include queued commands, recent
worker work time and snapshot age.

For an explicit planning cadence in a race launch file:

```toml
[race]
tick_hz = 120
ai_planning_interval_ticks = 6
```

The host distributes this setting with the race definition; dedicated-server
rooms use the server's value. All peers must use the current protocol. The
integer interval always divides the physics timeline into whole steps, even when
the resulting planning frequency is not an integer number of Hz.

Clock/rollback qualification and navigation regressions are recorded
in [AI testing](ai-testing.md#planning-clock-tests). The new cadence is not a claim
of improved race pace or guaranteed CPU deadlines on every machine.
