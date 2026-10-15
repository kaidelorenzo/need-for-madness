# Architecture

## Contents

- [Ownership](#ownership)
- [Car definitions and mutable state](#car-definitions-and-mutable-state)
- [One tick](#one-tick)
- [Prediction and rollback](#prediction-and-rollback)
- [UDP protocol](#udp-protocol)
- [Validation](#validation)

## Ownership

| Crate | Owns |
| --- | --- |
| `nfm-sim` | Isolated Bevy ECS world, legacy physics, race rules, snapshots, rollback |
| `nfm-net` | Versioned UDP parsing, cooperative input relay, client I/O |
| `nfm-game` | Keyboard sampling, Bevy rendering, chase camera, HUD |
| `nfm-tools` | Java reference fixture generation and comparison |

Simulation entities contain `PlayerId`, `Body`, `Mad`, and `Progress` components.
The original `Mad` state remains recognizable; it is not replaced by a generic
rigid body or a different collision solver. Race progress and input orchestration
are separate systems. Track data is immutable after race creation.

The simulation has its own ECS world and schedule so the same implementation can
run without a window, GPU, wall clock, or sockets. Presentation uses separate
entities identified by stable `PlayerId`, never by simulation `Entity` handles.
The relay collects actual inputs; it does not distribute transforms or replacement
physics states.

## Car definitions and mutable state

`CarDefinition` combines validated handling stats and a decoded `CarModel`.
These definitions are immutable, reference-counted content, loaded before race
creation. The application owns file I/O; parsing takes source text and returns
line-numbered errors. Keep format decoding out of physics ticks and avoid a
second model parser in the renderer.

`Simulation::with_cars` takes definitions in player-slot order. Its private
`CarRoster` resource supplies each car's own stats to driving and each directed
collision pair. In a collision the attacker's stats determine its impulse,
while the receiving car's stats determine its damage response, as in Java.
The default constructors remain conveniences for identical Tornados.

`Body`, `Mad`, and `Progress` contain rollback state. A body's polygon data
initially shares the definition's immutable model; deformation uses copy-on-write
and cannot modify the definition or an earlier snapshot. Definitions remain in
the same simulation world across restoration. The renderer consumes the body's
polygons and wheel anchors from snapshots; it does not construct a separate
Tornado model.

Do not add an inheritance hierarchy or a generic vehicle/physics framework.
Add fields and small systems when actual track or race behavior needs them.
Loaded track definitions should follow the same content/state boundary when
stage loading is implemented.

Current loading limits: only one model is bundled; all 16 built-in handling
specs are available separately. The RAD decoder supports body geometry, color
and glass state, scale directives, four wheel anchors, ground offset, and radius.
Wheel meshes remain presentation approximations. Custom `stat`/`physics`
blocks and object collision-tracker blocks are rejected pending dedicated
decoders. This is not complete arbitrary-car or stage format support.

Online clients still construct the default content. Before exposing custom
online selections, add a shared race manifest and content fingerprints; a
snapshot digest alone does not prove identical immutable car/track definitions.

## One tick

The tick rate is 30 Hz. The legacy constants advance once per tick, without delta
time multiplication. The chained schedule runs:

1. All directed car-collision pairs, ordered by `PlayerId`.
2. Each car's original movement logic, ordered by `PlayerId`.
3. Checkpoint/lap progression and finishing.
4. Frame counter advancement.

Deformation meshes use reference-counted copy-on-write storage: unchanged cars
share immutable geometry across history frames, and an impact clones only when
it must preserve an older snapshot. Snapshots never alias mutable vertices.

The shared seeded simulation random stream is a resource. Sorting is explicit;
query iteration order, entity allocation, parallel execution, and rendering
frequency cannot decide which car consumes a random value first.

## Prediction and rollback

A snapshot is the complete state immediately **before** a frame: car transforms,
all legacy physics fields, mutable deformation vertices, race progress, frame
counter, and random generator state. Restoring a snapshot updates the fixed
roster in place. It never respawns presentation entities.

Local input is recorded once per simulation tick. In cooperative network
sessions each peer owns its immutable inputs; unknown remote values repeat the
latest known input, starting neutral. Late actual inputs automatically restore
the earliest affected snapshot and replay to the prediction frontier. Once
every peer's exact input for a tick is known, the complete frame confirms locally.
Server arbitration is unnecessary. The explicit server-authority Session API
remains available for offline/reference tests, but networking uses cooperative
sessions.

Only a contiguous confirmed prefix can be discarded. History is bounded at 240
frames. An unresponsive peer eventually exhausts that window and stops prediction
with an explicit error; guesses never become permanent due to a clock deadline.
Clients advance one simulation tick per fixed update. There is no server-clock
catch-up that invents additional local input frames.

Rendering interpolates the two most recent displayed snapshots. It does not
write into simulation components. Corrected deformation meshes are rebuilt only
when their vertices change; replay does not spawn duplicate particles or audio.

## UDP protocol

`NFMR`, protocol version 4, precedes every packet. Integers use little endian.
Packets are limited to 1,200 bytes and frame batches to 32 entries. Unknown control
bits, versions, malformed lengths, invalid slots, and trailing bytes are rejected.
The packet types are:

- `Hello`: client nonce.
- `Welcome`: match identity, echoed nonce, player slot, roster size, routing mode, and started flag.
- `Inputs`: match identity, nonce, contiguous-authority acknowledgement, and
  tick-indexed local controls.
- `Authority`: match identity and finalized complete input frames.
- `PeerQuery` / `PeerInfo`: bounded discovery of server-observed peer endpoints.
- `PeerInputs`: peer-owned controls sent directly or forwarded by the authority.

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
collision impulses, and deformation/squashing. Those fixtures isolate specific
subsystems; they are not a claim of full original-game replay equivalence.

Replay tests compare complete snapshots after late/reordered/duplicate authority,
check bounded-history behavior, finish the default three-lap practice race, and
pin a canonical state fingerprint after 2,000 ticks. Real UDP tests cover 1, 3, 4, and 8 clients in both routing modes, plus
packet drops, duplication, reordering, and short startup stalls. Protocol tests
check maximum packet batches for every supported roster size.

The graphical smoke test validates startup, renders the original car geometry,
captures a screenshot, advances the simulation, and exits successfully. The
cross-platform CI matrix is configured; mixed-platform determinism remains a
qualification target until those jobs have actually passed.
