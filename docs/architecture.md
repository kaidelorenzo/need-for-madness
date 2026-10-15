# Architecture

## Contents

- [Ownership](#ownership)
- [Content and mutable state](#content-and-mutable-state)
- [Application plugins](#application-plugins)
- [One tick](#one-tick)
- [Prediction and rollback](#prediction-and-rollback)
- [UDP protocol](#udp-protocol)
- [Validation](#validation)

## Ownership

| Crate | Owns |
| --- | --- |
| `nfm-sim` | Isolated Bevy ECS world, legacy physics, race rules, snapshots, rollback |
| `nfm-content` | Embedded catalog, asset-directory/custom-file I/O, shared selection options |
| `nfm-server` | Coordinator executable and its startup configuration |
| `nfm-net` | Versioned UDP parsing, cooperative input relay, client I/O |
| `nfm-game` | Asynchronous Bevy asset loading, race lifecycle, keyboard sampling, rendering, camera, HUD |
| `nfm-tools` | Java reference fixture generation and comparison |

Simulation entities contain `PlayerId`, `VehicleBody`, `VehiclePhysics`,
`IntegrationState`, and `Progress` components. The first three physics components
are thin ownership wrappers around ordinary Rust values; the random stream and
fixed-step parameters have equivalent resource wrappers in `components.rs`.

`legacy_physics` is the library boundary inside `nfm-sim`. Its implementation
modules are private and contain no Bevy components/resources, ECS queries, clocks,
sockets or game loop. The public state type is `VehicleDynamics`; its private
implementation retains the Java name `Mad` for source comparison. Body, handling,
track collision volumes and seeded randomness are ordinary Rust values as well.
This keeps the Java arithmetic recognizable without making the application
inherit its architecture. A separate crate is not required for this boundary.

ECS systems call the facade at explicit points: `collide`, `advance_motion`,
`finish_stunts`, and `repair_vehicle`. Physics queries run in stable player order.
The runtime owns input collection, checkpoint progression, repair limits,
standings, rollback, and when each solver operation runs. Track data is immutable
after race creation.

`legacy_physics/adaptation.rs` owns fixed-step cadence, fractional integration,
support caching and retained wheel displacements. Its short-lived `MotionStep`
borrows the rollback integration state; it owns no clock and computes no game
inputs. Named angular/coordinate channels replace storage indices in movement
code. The movement port still scales rates at their original expressions: moving
all scaling outside the numerical solver would change operation order. The
adapter separates that policy and bookkeeping without pretending the normalized
solver is an unmodified copy of Java.

The simulation has its own ECS world and schedule so the same implementation can
run without a window, GPU, wall clock, or sockets. Presentation uses separate
entities identified by stable `PlayerId`, never by simulation `Entity` handles.
The relay collects actual inputs; it does not distribute transforms or replacement
physics states.

## Application plugins

`main` parses `clap` arguments and composes plugins. `ContentSourcesPlugin` registers
embedded and explicitly selected filesystem sources before Bevy's `AssetPlugin`.
`ContentPlugin` registers car/stage loaders and labeled stage-object assets.
Cars and stages load asynchronously through `AssetServer`; handles retain their
assets for the race and repeated car paths share a cached asset. Stage loaders
read only the referenced object models, record those source dependencies, and
resolve them through the same pure stage parser used by the synchronous catalog.
Custom files have readers rooted at their selected parent directories, preserving
relative and absolute CLI paths without changing the default asset root.

`RacePlugin` waits for loaded dependencies, applies shared `RaceOptions::assemble`
validation, constructs the immutable definition, then begins the fixed schedule.
Load failures log their cause and exit with an error status. It also owns UDP
polling and conversion of hardware controls into simulation inputs.
`PresentationPlugin` creates the scene once the race is ready and orders mesh
synchronization, interpolation, camera, HUD, and exit handling after loading.
A loaded asset changing later never changes an active physics definition.

Domain errors use `thiserror` with concrete variants; applications decide how to
display or terminate on them. Network diagnostics use `tracing`, sharing Bevy's
subscriber in the game and a standalone subscriber in the coordinator.
`RUST_LOG=nfm_net=debug,info` includes reconciliation and replay counters.

## Content and mutable state

`Model` decodes common RAD geometry, wheel dimensions, and object-local collision
trackers. Car decoding requires four wheels; stage objects may have none.
`CarDefinition` combines that model with immutable handling stats. Built-in stats
come from `CarDefine.java`; custom `stat()`/`physics()` conversion is isolated in
`custom_car.rs` and compared with the original Java routine.

`Track::parse_stage` resolves object IDs through a caller-supplied catalog. It
places reusable models, transforms their collision volumes with original
arithmetic, retains annotated route points for future AI, creates repair rings
and checkpoint heights, and generates seeded procedural piles and boundaries.
It performs no I/O. `nfm-content` supplies embedded or filesystem-backed models.
The shipped text assets preserve their data with normalized whitespace.

`RaceDefinition` freezes the track, per-player car definitions, rules, RNG
seed, and wall-clock tick rate. Its BLAKE3 content fingerprint uses explicit lengths, integer endianness,
and float bits; it never hashes pointers, Debug output, or hash-map iteration.
A single car selection can expand to the negotiated roster; a multi-car
selection must specify every slot. `Simulation::from_definition` is the normal
game/network entry point. Default simulation constructors retain the small
procedural course for focused tests.

The private `CarRoster` resource supplies each car's own stats to driving and
directed collision pairs. An attacker's stats determine its impulse; the
receiver's stats determine its damage response, as in Java. Immutable models
remain in the same simulation world across restoration.

The plain `Body`, `VehicleDynamics`, `Integration`, `Progress`, RNG, and
`RaceState` values contain rollback state. ECS ownership wrappers add no state.
Snapshots include repair-entry latches, remaining repairs, elimination/finish
times, standings, and the declared outcome. Deformed polygon data uses
copy-on-write and cannot alter a car definition or an earlier snapshot.
`Integration` holds fractional position/rotation, retained wheel-constraint
displacements, support state, pair-contact latches and pending wall contacts.
Those values affect future physics and are included in snapshots and digests.
The legacy phase is derived from integer tick count and the immutable rate; it
never depends on a wall clock.

The renderer consumes loaded object models and snapshot car geometry/wheels.
It owns disposable mesh/material caches and never creates physics definitions.
Pointer identity is allowed only as a render-cache key, never a content hash or
simulation decision.

The first seven original starting positions are retained. Additional players use
a stable grid behind them, avoiding the original eighth slot's duplicate start.
Repair entry triggers one reset per visit, with damage and geometry restored
while power, position, orientation, and velocity remain intact. This replaces the
original renderer-dependent repair-effect timing; see the physics provenance.

Keep domain behavior in small systems, not a generic vehicle framework.
AI will consume read-only route, repair, opponent, and car-state observations and
produce ordinary input frames. No AI implementation is required by this layer.

## One tick

The default tick rate is 30 Hz, configurable with `--tick-hz` from 30 to 240.
The fixed delta is represented as `30 / tick_hz` in legacy-frame units. Movement,
forces and continuous controls use this scale. Integer clock boundaries retain
the original cadence for discrete steering/chassis recurrences, stunt counters,
power bookkeeping, destruction delay and rough-surface random impulses. Wheel
constraint displacement persists between short steps until chassis alignment.
Each directed pair can produce one impulse per original-frame interval; contact
can first resolve inside that interval, rather than waiting for its end. This
prevents sustained overlap from multiplying impulses with rate.
The coordinator paces idle rebroadcasts at the selected rate; network retry and
poll timers remain independent wall-clock timers.
The chained schedule runs:

1. All directed car-collision pairs, ordered by `PlayerId`.
2. Each car's original movement logic, ordered by `PlayerId`.
3. Checkpoint/lap progression and finishing.
4. Repair triggers and damage/geometry restoration.
5. Stunt power bookkeeping.
6. Standings and race/elimination/draw outcomes.
7. Frame counter advancement.

Deformation meshes use reference-counted copy-on-write storage: unchanged cars
share immutable geometry across history frames, and an impact clones only when
it must preserve an older snapshot. Snapshots never alias mutable vertices.

The shared seeded simulation random stream is a resource. Sorting is explicit;
query iteration order, entity allocation, parallel execution, and rendering
frequency cannot decide which car consumes a random value first.

## Prediction and rollback

A snapshot is the complete state immediately **before** a frame: car transforms,
all legacy physics fields, mutable deformation vertices, race progress, frame
counter, random generator state, and race/repair state. Restoring a snapshot updates the fixed
roster in place. It never respawns presentation entities.

Local input is recorded once per simulation tick. In cooperative network
sessions each peer owns its immutable inputs; unknown remote values repeat the
latest known input, starting neutral. Late actual inputs automatically restore
the earliest affected snapshot and replay to the prediction frontier. Once
every peer's exact input for a tick is known, the complete frame confirms locally.
Server arbitration is unnecessary. The explicit server-authority Session API
remains available for offline/reference tests, but networking uses cooperative
sessions.

Only a contiguous confirmed prefix can be discarded. History is bounded at eight seconds (240 frames at 30 Hz, 1,920 at 240 Hz). An unresponsive peer eventually exhausts that window and stops prediction
with an explicit error; guesses never become permanent due to a clock deadline.
Clients advance one simulation tick per fixed update. There is no server-clock
catch-up that invents additional local input frames.

Rendering interpolates the two most recent displayed snapshots. It does not
write into simulation components. Corrected deformation meshes are rebuilt only
when their vertices change; replay does not spawn duplicate particles or audio.

The [GGRS evaluation](networking.md) records why its current fixed input queues
prevent adopting it while preserving this recovery window. The executable spike
checks actual simulation restoration and replay using GGRS requests.

## UDP protocol

`NFMR`, protocol version 8, precedes a Serde/Postcard payload. Integer fields use
Postcard's encoding, including variable-width `u32`/`u64` values. Packets are
limited to 1,200 bytes and frame batches to 32 entries. Serialization writes into
a fixed-size buffer; collection deserializers bound both declared lengths and
growth. Input bits and player counts validate during deserialization, and packet
validation rejects invalid slots, inconsistent rosters, empty complete-frame
batches, and trailing bytes. IPv6 flow information and scope IDs are retained
explicitly. Version 7 peers are incompatible. The packet types are:

- `Hello`: client nonce.
- `Welcome`: match identity, echoed nonce, player slot, roster size, routing mode, content fingerprint, and started flag.
- `Ready`: match identity, client nonce, and the acknowledged content fingerprint.
- `Inputs`: match identity, nonce, contiguous-authority acknowledgement, and
  tick-indexed local controls.
- `Authority`: match identity and finalized complete input frames.
- `PeerQuery` / `PeerInfo`: bounded discovery of server-observed peer endpoints.
- `PeerInputs`: peer-owned controls sent directly or forwarded by the coordinator.

The coordinator starts only when all configured slots acknowledge the same
content fingerprint. A client verifies its locally loaded definition before
acknowledging or constructing a running session. Content is not streamed over
UDP. A different seed, track, car order, model, or rule set stops startup.

Control bits are up, down, left, right, and handbrake. Opposing controls remain
valid because their evaluation order is part of the original handling.

The server collects complete input arrays without substituting missing values.
The first immutable input submitted for a player/tick is retained. Clients
periodically retransmit the bounded retained input history in 32-entry batches,
including during a pause in simulation ticks. Duplicate and reordered packets
are safe. The server also retransmits complete frames from each client's
acknowledgement. Cooperative peers must never submit conflicting values for the
same player/tick; Byzantine agreement is outside this model.

The roster is configurable from 1 to 256 and frozen for each match. Player IDs
and directed collision processing retain stable numeric order. Simulation,
rollback histories, collision flags, and presentation all use the negotiated
count. Authority packet capacity decreases with count so complete frames fit
inside the datagram limit; a frame is never split across packets.

Relay mode forwards peer inputs through the server. Direct mode discovers
server-observed UDP endpoints and sends inputs to each peer as well as submitting
them to the collector. Direct packets reconcile and confirm frames without any
server-finalization message. The collector also forwards complete frames, so a
blocked direct path can still reconcile through the server. Missing input never
confirms until the actual value is received.

Clients verify the server endpoint; direct inputs require the advertised peer
endpoint, nonce, and match identity. Nonces are correlation identifiers, not
cryptographic authentication. Queues, discovery replies, and receive work are
bounded. NAT traversal, cryptographic authentication, disconnect recovery, and
state resynchronization are still required for production Internet play.
All clients must use identical simulation code, geometry, seed, and track; bump
the protocol version for an incompatible simulation/configuration change.

## Headless simulation tests

Integration tests call `Simulation::step` and `Session::cooperative` directly,
using tick-indexed inputs and reproducible in-memory delivery schedules. The
tests control delay, retransmission, duplication, and reordering without sockets
or wall-clock timers. Full snapshots are compared with a sequential baseline at
confirmed checkpoints, including across rollback-history pruning. A missing
input must prevent confirmation; repairing the gap must reconcile prediction
and permit stepping to resume after history exhaustion.
The real UDP tests stay in `nfm-net` to verify the transport boundary separately.

## Validation

Tests compare Rust against Java-generated fixtures for acceleration boundaries,
flat/ramp/wall/air movement, seeded randomness, degree lookup tables, multiplayer
collision impulses, deformation/squashing, custom handling conversion, seeded
pile geometry/collisions, object collision transforms, and checkpoint/repair
trigger boundaries. Those fixtures isolate specific
subsystems; they are not a claim of full original-game replay equivalence.

Replay tests compare complete snapshots after late/reordered/duplicate authority,
check bounded-history behavior, finish the default three-lap practice race, and
pin a canonical state fingerprint after 2,000 ticks. Real UDP tests cover 1, 3, 4, and 8 clients in both routing modes, plus
packet drops, duplication, reordering, and short startup stalls. Protocol tests
check maximum packet batches for every supported roster size.

Content tests load all original cars and drive every original stage for 240
ticks. A fixed input recording completes stage 1 and reproduces identical state
with embedded and filesystem assets. Every tick must match a checked-in state
fingerprint, and the final state must declare a one-lap win after 549 ticks.
These expectations are Rust regression baselines, not Java parity fixtures.
Update them only after reviewing an intentional behavior change; tests never
regenerate them. The workspace suite runs in debug and release on Linux, Windows, and macOS,
including renderer-free asset loading and the GGRS compatibility spike. UDP tests also verify original-track,
mixed-car convergence and rejection of mismatched content before startup.

The graphical smoke test validates startup, renders the loaded car/track geometry,
captures a screenshot, advances the simulation, and exits successfully. The
cross-platform CI matrix is configured; mixed-platform determinism remains a
qualification target until those jobs have actually passed.

Fixed-timestep tests compare equal-duration driving, steering, gravity and
braking at 30/60/120/240 Hz, check destruction timing also at 59 Hz, verify that
contacts resolve between legacy boundaries, and restore fractional state through
rollback. Driving regression hashes are fixed independently for each rate and
run in the same platform matrix. These tests do not establish cross-rate
trajectory equivalence on jump-heavy tracks; higher-rate handling remains
experimental. A rate change can alter physical event order, rather than merely
changing rendered frames.
