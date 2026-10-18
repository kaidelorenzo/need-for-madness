# Networking options and late-input authority

This is a design review with a small executable GGRS feasibility experiment,
not a migration or a performance qualification with this game. The current
production implementation remains GGRS 0.13.0. The application uses Bevy 0.20.0.

## What we need

Every client predicts every interacting car and replays the complete simulation
when another player's actual input differs from its prediction. Collisions, RNG,
damage, deformation, power, repairs, and AI memory must all participate. The server
alone publishes official results. Cooperative clients and direct/relay transport
remain useful requirements.

Late remote input within a bounded history is normal. The unresolved policy is
what happens when input misses that history: wait, keep an agreed substitute,
reschedule current controls, disconnect the peer, or recover from a checkpoint.
That choice determines whether the existing GGRS model is sufficient.

An RTT-sized history is an initial budget, not an exact timing guarantee. Convert
it to ticks with rounding up and account for jitter, clock skew, routing, and
packet loss. Retaining enough history and limiting how far ahead to predict are
related settings, but neither alone decides which input becomes authoritative.

## Two different meanings of late

An input can be late to a predicting client while still on time for the server.
For example, a server at tick 100 receives input for tick 104. Another client
already at tick 108 receives the rebroadcast and replays from tick 104. The
server has not had to rewind: it received the input before simulating tick 104.

This is a standard reason to run clients ahead of the authoritative server.
It changes the interpretation of the earlier "server never rewinds" discussion:
normal remote-input rollback does not require server rollback. Actual arrival
*after the server simulated the intended tick* is a separate case.

If we also want the server to honor that second case at its original tick, the
server must either have delayed simulation or restore and replay its own state.
Keeping the server's already-simulated past unchanged instead requires a
substitute/rescheduling policy. Packet arrival must not become a variable physics
timestep; simulation still advances in fixed ticks.

## Why GGRS behaves differently

GGRS is explicitly a **P2P rollback library**, modeled after GGPO. A player's
machine supplies that player's input stream. Every participant eventually
reproduces the same deterministic simulation using those inputs. In the pinned
release, `confirmed_frame()` takes the minimum received-input frontier of
connected players. `advance_rollback_frame()` replays corrections, then stops
advancing when it reaches the prediction limit. A spectator receives confirmed
inputs; it does not decide which proposed input wins.

The immediate purpose of stopping is to avoid advancing beyond the history the
session can safely reconcile. GGRS does not have a server-authoritative message
that says, "tick 100 is closed; use this substitute for player 2, even if their
actual tick-100 input arrives later." Independently dropping or retimestamping
that input on each peer could produce different collisions and outcomes.

Changing that requires an authority/finalization protocol, not just a smaller
prediction window. Continuing `Simulation::step` outside GGRS when it stalls
would also separate the game's frame counter from GGRS's bookkeeping.

There is no source found in this review where the maintainer rejects our exact
proposed policy. There **are** direct statements about keeping GGRS narrowly
scoped:

- In [issue #45](https://github.com/gschup/ggrs/issues/45#issuecomment-1344311335),
  the maintainer explains the separation of game-specific messaging from GGRS:
  "This keeps the library slim and the usecase clear."
- In [issue #23](https://github.com/gschup/ggrs/issues/23#issuecomment-4082290103),
  the maintainer places reconnect coordination at the application/matchmaking
  layer because distributed agreement and state transfer add substantial core
  complexity. That discussion is about reconnects, not a direct decision about
  our input cutoff, but it documents the same scope boundary.
- [Issue #106](https://github.com/gschup/ggrs/issues/106) discusses runtime input
  delay and the need to communicate synthesized gap-filling inputs consistently.
  The pinned release already has `set_input_delay` for local players. It does not
  let an arbitrary receiving server reassign already-sent remote input ticks.

Thus the architectural explanation is that GGRS preserves peer-owned input
agreement rather than implementing a central arbiter. This explanation follows
its documented guarantees and code; it is not a claim to know an undocumented
personal motivation of its authors. The design is normal, and so is GGRS's
choice to implement a different, narrower networking model.

## Options audited

Versions below are published versions checked through crates.io; Git-only
functionality is identified separately. Compatibility is based on manifests,
not on compiling every framework or testing their platform support.

| Option | Whole-world prediction and authority | Late-input behavior and main gap | Bevy fit |
| --- | --- | --- | --- |
| Keep GGRS 0.13.0 and add a result referee | Already predicts all human input streams and restores our whole simulation. A server spectator can reproduce confirmed races and publish official results. | Preserves actual inputs and waits at the prediction horizon. A referee alone cannot finalize substitute inputs or prevent a sufficiently slow peer from stalling others. | Engine-independent; already integrated with our 0.20 application. |
| Restructure around server-owned GGRS streams | Server owns every canonical input stream; clients apply speculative controls through the game adapter. A public-API experiment passes without a fork. | Requires a separate proposal/deadline protocol. An unresolved prediction marker guarantees correction but forces replay even for correctly predicted controls. Finalized inputs cannot subsequently change. | Engine-independent; reuses our GGRS integration. Production performance and routing remain unqualified. |
| Lightyear 0.30.1 | Separate input-based and state-based rollback policies, remote-input rebroadcast, component/resource prediction histories, interpolation, and server authority. Its Avian example predicts all interacting players. Avian is an optional integration, not a replacement requirement for our physics. | Conventional server mode predicts missing controls and continues. A late historical input is not proof that server physics will be replayed. Its deterministic input-only mode also has an explicit prediction-window wait. Very old rollback requests can be rejected by the configured bound; recovery still needs a policy. | Published core/input/prediction crates require Bevy 0.19; current inspected Git also uses 0.19. Not a drop-in 0.20 plugin. |
| bevy_rewind Git | Explicit whole-world client resimulation on authoritative state; server forwards input history to support predicting other players. Inspired by Rocket League, with a toy-car example. | Server queue ignores newly received history before its current tick and uses repeat/default behavior when current input is absent. It is not automatic bounded historical server rollback. | Inspected Git uses Bevy 0.18 and Replicon 0.38. Published 0.0.1 is a placeholder, not the implementation. Needs a port and qualification. |
| Replicon 0.45.2 + bevy_replicon_renet2 1.0.0 | Server-authoritative ECS replication and messaging over an established transport. | No built-in complete prediction/replay policy. We would supply the input timeline and integrate our simulation restore/replay machinery. | Published support for Bevy 0.20. |
| Naia 0.25.0 | Server-authoritative replication, tick-buffered commands, command histories, and examples/guides for application-owned prediction. | The documented server reads commands for its current tick. Whole-world opponent prediction and the finalization policy remain application work; it is not a turnkey replacement for our GGRS adapter. | Published Bevy adapters require 0.18; core networking is engine-independent. |
| Fortress Rollback 0.13.0 / Backroll 0.6.0 | Other GGPO-style P2P rollback implementations. Fortress adds coordinated peer removal, spectator and join features, and identifies itself as alpha. | No inspected API establishes the central per-tick input-finalization policy we need. Peer removal is not permission to discard an individual connected player's late input. Their prediction thresholds are not a solution to the authority mismatch. | Engine-independent; replacing GGRS would still require adapter work. |
| A custom input-authority layer over Renet2 | Can reuse `Simulation::step`, `snapshot`, `restore`, deterministic AI, content agreement, and the existing rendering/audio separation. The server owns final input decisions and results. | Exact bounded correction/finalization policy is ours to implement and test. This is a meaningful protocol, not a trivial socket wrapper. | Renet2's published Bevy integrations support 0.20; our simulation remains independent. |

Renet/Renet2 alone, Aeronet, Quinn, and Matchbox are transport/connection building
blocks rather than whole-world prediction solutions. Aeronet 0.21.0 targets
Bevy 0.19; raw Renet and Matchbox sockets are engine-independent. Matchbox is
relevant to future WebRTC/NAT traversal, but does not define authoritative race
history. Older Replicon prediction extensions such as `bevy_replicon_snap` are
listed as unmaintained by Replicon and are not recommended for this migration.
A published crate called `sabi` is unrelated to the newer Git project of that
name; it is not a verified compatible alternative from this audit.

### Lightyear deserves a closer look, with the right mode

The released `InputConfig::rebroadcast_inputs` explicitly exists so clients can
predict remote players. Released `RollbackPolicy` independently configures
input-driven rollback, state-driven rollback, and maximum rollback depth. These
are real features in 0.30.1, not assumptions from the README.

However, released `PredictionWindowWait` explicitly stops deterministic
input-only simulation at a global confirmed-input horizon. Moving our existing
input-only design into that mode would retain the central GGRS tradeoff.
Conventional server-authoritative state replication is the more relevant mode
if we want the server to continue regardless of missing input.

Its server input code predicts when a current input is missing and diagnoses
corrections for already-simulated ticks; that code does not itself restore the
server's physics world. We must distinguish raw client commands from controls
actually used by an authoritative simulation. Rebroadcasting the former does not
retroactively change the latter.

Lightyear's support is therefore substantially closer than the earlier
conversation suggested, but it is not evidence that every desired late-input
policy is already implemented or that it can plug directly into Bevy 0.20.

### Integration cost specific to this codebase

Our simulation owns a separate Bevy ECS world, and `Snapshot` is currently a
complete **local** rollback value, not a network snapshot format. Physics state
includes deformation, RNG, fractional integration and AI memory, not just
`Transform` and velocity. Existing world-replication frameworks generally expect
registered components/resources in their application world. A framework
integration needs a deliberate adapter or an ECS integration refactor; none of
the libraries can safely reconcile only car transforms for us.

Our present prediction budget is approximately 250 ms, not a measured per-peer
RTT policy. Existing UDP fault tests establish convergence under scripted packet
faults, not calibrated 20–150 ms latency or acceptable correction magnitudes.
A framework change is not justified merely by assuming that normal latency
already exceeds our window.

A result-authoritative server also changes direct-mode availability: prediction
can use peer-to-peer hints, but official results still require that server (or an
explicit authority-migration policy). Today's ability to continue after removing
the direct coordinator does not imply that an absent referee can finalize results.

The current GGRS adapter already handles complete-state restore/replay. Its
simulation facilities are reusable, but GGRS input queues and scheduling are not
an independent general-purpose authoritative rollback service.

## Server-owned GGRS streams: an executable alternative

The narrow prediction hook is not the only place the application participates.
`GgrsRequest::AdvanceFrame` supplies an ordered vector of inputs and their
`InputStatus`. Our adapter knows the simulation tick from the restored state,
and the vector index identifies the player. It can resolve speculative inputs
from a tick-indexed history there, without giving GGRS access to a Bevy world or
using globals.

A feasible topology separates physical control ownership from GGRS stream
ownership:

1. The authority registers every gameplay input stream as `PlayerType::Local`.
   Players send proposed controls to the authority through a separate application
   protocol. Proposals are not submitted to their clients' GGRS local-input queues.
2. The authority chooses immutable controls for each tick: accepted proposals or
   synthetic replacements after its deadline. Only these choices enter its GGRS
   session. Clients are registered as spectator endpoints on this publishing
   session, which broadcasts the full confirmed roster.
3. Each client uses a **P2P session**, not a `SpectatorSession`, with every gameplay
   stream registered as `Remote(authority_address)`. It receives the authority's
   full input stream and can predict ahead. The inspected builder permits zero
   local players and groups multiple remote streams at one address. The
   asymmetric endpoint arrangement successfully handshakes in the experiment;
   it should remain covered when updating GGRS because it is not a documented
   authority recipe.
4. When an `AdvanceFrame` input is predicted, the adapter uses local input history,
   provisional peer hints, or its ordinary missing-input policy. Confirmed inputs
   always use the authority's controls. Save/load/advance requests still execute
   in order, and resolving controls uses each replayed tick, not current keyboard
   state. The adapter retains proposal history outside rollback snapshots until
   it is safe to prune.

**Merely overriding predicted controls is incorrect.** GGRS compares canonical
arrivals with its own internal prediction, not what the adapter simulated. If
GGRS predicted neutral, the adapter simulated acceleration, and the server
finalizes neutral, GGRS would see no mismatch and incorrectly skip rollback.

The experiment solves that conservatively with a fixed-size input envelope:

```rust
struct WireInput {
    canonical: bool,
    buttons: u8,
}
```

All server-supplied values have `canonical = true`; `Default` and
`PredictDefault` produce `canonical = false`. Ordinary derived equality therefore
makes every unresolved prediction differ from every canonical arrival. This
forces GGRS to replay externally resolved predictions when their authoritative
controls arrive, including the first tick before any input has been received.
The marker is internal to the networking adapter and never reaches physics.

This needs **no GGRS fork**, but it deliberately sacrifices the optimization of
skipping replay when a prediction was correct. Even an accepted local proposal
causes replay on confirmation. A contextual speculative-input API could recover
that optimization, but should only be considered after measuring the conservative
adapter. New provisional hints for already simulated ticks also do not themselves
notify GGRS of a mismatch; they take effect on a later replay or require an
explicit invalidation extension.

Keep immutable publication separate from a speculative server head. A simple
authority can simulate only finalized ticks, staying behind the clients' live
timeline by the acceptance budget. It can accept historical client proposals
until their deadline without ever rewriting an input already published to GGRS.
That introduces official-state/result delay, while client prediction remains
immediate. A server that also needs a current provisional world can maintain a
separate predicting simulation; it must not feed mutable decisions into the
canonical publisher. Immediate broadcast of revisable server inputs would need
additional machinery beyond this experiment.

The prediction horizon must cover finalization delay, authoritative delivery,
client lead, and jitter. Missing player proposals need not stop publication once
the authority's deadline expires, but loss of the authority or its canonical
stream can still exhaust a client's history and stall it. Deadlines, clock sync,
proposal redundancy, rejection feedback, security, peer hints, routing, and
checkpoint recovery remain application responsibilities.

The executable experiment is
[`ggrs_authority.rs`](../crates/nfm-net/tests/ggrs_authority.rs). Five tests exercise
the unmodified GGRS 0.13.0 API, including its `sync-send` feature:

- Accepted proposals replay to the canonical state on two predictive clients.
- Rejected proposals are replaced and both clients converge.
- Completely missing inputs can be finalized as synthetic neutral controls.
- Losing the authoritative stream stalls at the history bound; publication
  resumes prediction and corrects history.
- A negative control demonstrates the missed rollback from naïve substitution.

The transport is an in-memory implementation of GGRS's public socket trait, and
the state is a small coupled integer simulation. These tests establish API
feasibility, not race-physics parity, real-network behavior, replay cost, or a
complete authority protocol. The tests passed both in an isolated GGRS/Serde
harness and through the project's pinned toolchain with
`cargo test --locked -p nfm-net --test ggrs_authority`. The full workspace suite
was not run for this experiment.

## A reasonable custom design

If both bounded historical corrections and a server that does not wait for every
input are firm requirements, a small server-owned input timeline is worth a
prototype. Use an established transport for connection handling, unreliable
sequenced traffic, reliable control messages, and packet bounds. Do not fork
GGRS internals or reimplement UDP reliability as a shortcut.

One coherent variant makes the server a predicting simulation too:

1. Each proposed input includes match identity, player, sequence and intended
   tick. The server validates ownership and bounds future/past timestamps.
2. The server predicts missing input and advances normally. Input arriving within
   the open history can revise that tick, causing server and client resimulation.
3. A monotonic `finalized_through` watermark closes old ticks. The server makes
   every input at or before that watermark immutable, including any substitutes.
4. Server-issued input revisions and that watermark are broadcast consistently.
   Reordered messages cannot overwrite a newer revision. A client can finalize a
   local interval only after it has all corresponding authoritative input
   decisions; a watermark alone cannot make missing guesses correct. Inputs, not physics
   snapshots, can remain the normal simulation traffic if all peers reproduce
   the same authoritative input history.
5. Input aimed at a finalized tick cannot change it. The preferred cutoff policy
   is to reject that input and notify its sender, rather than silently changing
   its intended tick. Include the rejected input sequence/tick and the finalized
   frontier in feedback. The sender reconciles against what the server actually
   used; other clients must receive the same authoritative decisions, since they
   may already have predicted or received the rejected input directly. Future
   samples carry the current held controls; do not keep retrying a rejected old
   tick. Continuous controls and one-shot actions need different treatment if we
   add the latter.
6. Only results from finalized simulation ticks become official. Presentations
   may show provisional progress without causing irreversible result side effects.
7. Missing history, late joining and a failed state hash need a checkpoint/resync
   path or an explicit match failure. Bounded history alone cannot repair these.

This variant deliberately permits **bounded server rollback**. If the server
must never rewind, delayed finalization as described above is one alternative.
An authority that must also simulate the live head without rewinding needs a
separately defined applied-input policy and client state reconciliation. These
are different timing policies, not interchangeable configurations of one protocol.

Apply the cutoff to individual input records, not indiscriminately to whole
packets: one datagram may contain redundant old samples and valid newer samples.
Rejecting a logical input is also different from ordinary UDP packet loss, for
which the transport or redundant input batches normally attempt recovery. Sender
feedback and final input decisions need reliable or repeated delivery; one
unacknowledged rejection notification cannot establish agreement.

An RTT-informed bound needs a maximum cap and stable changes. Different peers
must never independently pick which ticks have become final. Larger bounds can
increase official-result delay and replay cost; smaller bounds can discard or
reschedule more late proposals. Even without global stalls, low-ping players
can still receive collision corrections caused by a high-ping player's input.

Suggested conceptual messages are `InputProposal`, `AuthoritativeInputBatch`
(with revisions and `finalized_through`), `FinalizedResult`, and an optional
`Checkpoint` for recovery. They are a reviewable design sketch, not implemented
packet schemas. Authentication, NAT traversal, congestion/bandwidth policy,
time synchronization, history retention, and recovery are still real work even
when a transport supplies basic delivery.

## Prediction follow-up

- TODO: Evaluate continuously decaying predicted controls toward neutral as time
  since the last received input increases, starting with a small reduction on the
  first missing tick. Express decay in simulation time so changing the tick rate
  preserves its duration. Use the same versioned policy on server and clients;
  received inputs remain unchanged. Compare throttle and steering curves against
  repeat-last prediction using sustained acceleration, direction changes, and
  packet-loss scenarios. Smooth decay will require representing predicted control
  strength beyond the current digital input flags.

## Recommendation and evaluation gate

Keep GGRS as the working baseline. **Evaluate the server-owned-stream adapter
with the actual race simulation before choosing a replacement.** The executable
experiment establishes a no-fork route to authoritative input selection and
whole-world rollback, despite the limitations of the prediction hook. Measure
the forced replay cost and qualify the asymmetric endpoint behavior first.

For a framework migration, **Lightyear is the strongest functional candidate**.
First resolve Bevy 0.20 compatibility and adapt a two-car interacting simulation,
not just a locally owned moving cube. `bevy_rewind` is valuable reference material
but has a larger maturity/version gap.

Given our existing isolated deterministic simulation and complete snapshots,
**a narrowly scoped custom authoritative input timeline over Renet2 remains an
alternative** if forced replay or the GGRS endpoint assumptions make the adapter
unsuitable. Replicon is useful if we choose ECS world
state replication; it is not mandatory for an input-message protocol. This
avoids adopting a framework and then replacing its most important timing policy.
It does not justify rebuilding networking primitives already provided by a
transport.

Before choosing, compare the candidates with the same real simulation:

- Deliver changed steering before prediction, late within the open window, and
  after finalization. Verify both input revisions and resulting collision state.
- Use an ordinary peer and a delayed peer, with 20/80/150 ms RTT, independently
  configured jitter, burst loss, duplication and reordering. Distinguish RTT
  from one-way delay in configuration and reports.
- Measure predicted-versus-authoritative position/heading error, replayed ticks,
  replay CPU time, stalls, bandwidth, correction frequency, and final-result lag.
- Verify that results are issued once, only for finalized ticks; that the server
  never revises finalized history; and that clients converge on its accepted
  inputs. Define expected behavior after prolonged loss or disconnection.
- Test direct and relay routing separately. A server's role as authority does not
  require every prediction hint to travel through it, but peer hints cannot
  override authoritative history. Route changes alter the required history budget.

This review performed source/metadata inspection and the five-test GGRS API
experiment above. It did not run a cross-library network benchmark, port a
dependency, or change the game's production protocol.

## Sources and reproducible versions

Published manifests and source:

- [GGRS 0.13.0](https://docs.rs/ggrs/0.13.0/ggrs/) and
  [its P2P session source](https://docs.rs/crate/ggrs/0.13.0/source/src/sessions/p2p_session.rs).
- [Lightyear 0.30.1](https://crates.io/crates/lightyear/0.30.1),
  [input server source](https://docs.rs/crate/lightyear_inputs/0.30.1/source/src/server.rs),
  [rollback policy](https://docs.rs/crate/lightyear_prediction/0.30.1/source/src/manager.rs),
  [input timeline/wait policy](https://docs.rs/crate/lightyear_sync/0.30.1/source/src/timeline/input.rs).
- [Replicon 0.45.2](https://crates.io/crates/bevy_replicon/0.45.2),
  [bevy_replicon_renet2 1.0.0](https://crates.io/crates/bevy_replicon_renet2/1.0.0),
  [bevy_renet2 1.0.0](https://crates.io/crates/bevy_renet2/1.0.0).
- [Naia Bevy client 0.25.0](https://crates.io/crates/naia-bevy-client/0.25.0),
  [Fortress Rollback 0.13.0](https://crates.io/crates/fortress-rollback/0.13.0),
  [Backroll 0.6.0](https://crates.io/crates/backroll/0.6.0).

Inspected upstream Git snapshots, which may differ from published packages:

| Project | Commit | Relevant material |
| --- | --- | --- |
| GGRS | `e97e3d2416cc68af2d2876d41180d950c2939b6e` | [Session design](https://github.com/gschup/ggrs/blob/e97e3d2416cc68af2d2876d41180d950c2939b6e/docs/sessions.md) |
| Lightyear | `8abe00453b5272300db73c4f81999bfc1156e491` | [Whole-world prediction example](https://github.com/cBournhonesque/lightyear/blob/8abe00453b5272300db73c4f81999bfc1156e491/examples/avian_2d/README.md), [Bevy dependency](https://github.com/cBournhonesque/lightyear/blob/8abe00453b5272300db73c4f81999bfc1156e491/Cargo.toml) |
| bevy_rewind | `17a47b618e063862a6235c7a0ac84d8f9e6b42e5` | [Server input queue](https://github.com/NiseVoid/bevy_rewind/blob/17a47b618e063862a6235c7a0ac84d8f9e6b42e5/crates/bevy_rewind_input/src/queue.rs), [manifest](https://github.com/NiseVoid/bevy_rewind/blob/17a47b618e063862a6235c7a0ac84d8f9e6b42e5/Cargo.toml) |
| Replicon | `926dcae1106c7a87a293fd72a92d4f233e8ff183` | [Prediction guidance and extension status](https://github.com/simgine/bevy_replicon/blob/926dcae1106c7a87a293fd72a92d4f233e8ff183/README.md) |
| Renet2 | `9563066d065c7b93bd1323ae07bbf998a71408da` | [Workspace and transports](https://github.com/UkoeHB/renet2/tree/9563066d065c7b93bd1323ae07bbf998a71408da) |
| Naia | `455820bce15c801518dd16537ba5a48055557942` | [Prediction guide](https://github.com/naia-lib/naia/blob/455820bce15c801518dd16537ba5a48055557942/docs/PREDICTION.md) |
