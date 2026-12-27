# Network sessions with GGRS rollback

The [client concurrency architecture](client-concurrency.md) isolates simulation,
rollback and AI work from rendering, and documents the remaining input-admission
constraints under CPU load.

## Runtime and concurrency boundaries

All game TCP and UDP traffic uses direct nonblocking Tokio sockets. The wire
protocol, input acceptance, GGRS adapters and simulation remain synchronous.

| Crate | Responsibility |
| --- | --- |
| `nfm-io` | Runtime-independent connection/retry policy and the small `Ready` interface for composing native readiness with `futures`. |
| `nfm-runtime` | Thin Tokio socket, timer, executor and signal adapters. Its optional `http` feature serves Axum operational endpoints. No game rules or packet parsing live here. |
| `nfm-net` | Synchronous framing and protocol state machines. Async connection attempts, graceful departure and elections use standard futures. |
| `nfm-server` | Futures-based application lifecycle and one task per room, each exclusively owning its lobby and simulation. |

Tokio schedules rooms and I/O on one shared worker pool, sized by its default CPU
availability policy. There are no per-room threads, socket pump tasks,
thread-local wakers, custom task handles, or extra transport queues. Room commands
and status updates use ordinary bounded `async-channel` channels. Standard
`futures::future::RemoteHandle` values cancel owned tasks when dropped; explicit
best-effort departure deliveries use `forget` to finish independently.

Each room processes a bounded batch of protocol/simulation work, then waits for
native socket readiness, a command, or its next absolute simulation deadline.
It yields between batches so continuously ready traffic or tick catch-up does
not monopolize the executor. Input arrival does not itself advance simulation
time. Heartbeat, retry and room-expiry maintenance has a 100 ms fallback deadline.
Simulation steps are synchronous and non-preemptible; room admission limits and
bounded catch-up protect scheduling, but do not guarantee deadlines under CPU
overload. Content parsing/packing also occupies a worker while it runs.

Readiness registration uses the waiting task's explicit `Context`, with no hidden
owner tracking. TCP accept polling retains one accepted connection for the next
protocol pass. Reads/writes call native `try_read`/`try_write`; protocol framing
retains its existing size, queue and per-pass work limits. A flushed frame means
all bytes were accepted by the native socket, not acknowledged by the peer. UDP
uses native socket buffers; `WouldBlock` on send is packet loss handled by input
redundancy and retransmission. Sends retain the 2048-byte limit, and gameplay
rejects packets over its separate 1200-byte limit.

The graphical client calls the same nonblocking protocol methods from its
background race worker, waking on socket readiness and maintenance timers. The
main world never awaits a socket or simulation result on the frame thread. Timers and network readiness do not
enter deterministic snapshots. Rollback and offline play use the same synchronous
simulation. Dropping a socket releases it directly; dropping a task requests
cancellation and releases its owned sockets when the executor processes it.

Lobbies retain their UDP endpoint reservation across rounds and lend a handle to
the active race. Returning reuses that endpoint and discards queued old-session
arrivals; session identities still reject older packets in flight. This avoids
racing socket teardown against rebinding the same advertised endpoint. Setup TCP
can close after its roster acknowledgment: that is a successful handoff, not a
host disconnect, once the agreed roster is complete.

Real-socket tests explicitly await receipts before advancing an artificial server
clock when testing input deadlines. They use negotiated slots instead of assuming
connection arrival order. No sleeps in production are used to manufacture these
ordering guarantees.

## Tick-rate ownership

Dedicated servers fix every room's simulation rate from the server config's
`[race].tick_hz`. Room owners can edit tracks, bots, laps and capacity, but tick-rate
edits are rejected both before sending and at the server protocol boundary.
A start manifest must still match the room's fixed rate.

Casual P2P hosts initially choose the rate. The agreed room settings and content
are replicated to peers. Ownership transfers and majority-certified crash recovery
preserve that rate, including during an active race; the successor's local config
does not replace it. Between races, the current P2P owner may use the lobby’s
Simulation +/- buttons to adjust the room rate by 1 Hz within 20–240 Hz. This invalidates readiness and
requires fresh agreement. All members see the shared rate in the room summary;
other players have no rate controls. These room edits do not change the owner’s
session-local preferences.

Regional room transfers preserve the agreed rate. A destination configured with a
different rate rejects the import, so provision the same rate on instances that
need to drain rooms between each other. This prevents a maintenance operation
from silently changing gameplay settings.

## Simulation timing diagnostics

Dedicated rooms collect `simulation timing` summaries every ten seconds while
the simulation clock is running, under `nfm_server::performance`. Healthy windows
log at DEBUG and are silent with the default INFO filter. A window logs at WARN
if a tick takes at least its full time budget, a poll executes three or more
ticks before yielding, or due work remains after polling. Occasional two-tick
batches and sub-tick timer jitter alone do not trigger warnings. Detailed healthy
summaries can be enabled with `RUST_LOG=info,nfm_server::performance=debug`.
Fields include room ID, configured tick rate, actual interval and tick count.
The default simulation rate is 120 Hz for dedicated servers and clients; explicit
race settings and saved menu defaults can select another supported rate.

- `max_lateness_ms` measures the worst tick start delay against its authoritative
  finalization deadline. The intentional input acceptance window is included in
  that deadline, so it is not reported as scheduler lag.
- `overdue_ticks` counts starts at least a full tick period late. Small timer
  jitter contributes to lateness, but does not count as a whole overdue tick.
- `backlog_ticks` is the remaining due work at the latest observation;
  `max_backlog_ticks` captures the interval's worst queued work. Backlog does not
  mean dropped ticks. Catch-up continues using the existing bounded batches.
- `catch_up_batches` counts individual authority passes that began with more
  than one due tick; it describes queued demand, not actual executed work.
- `single_tick_batches`, `double_tick_batches` and `larger_tick_batches` count
  nonempty room/server polls that actually executed 1, 2 or 3+ ticks before
  returning to async orchestration. Both authority passes are combined.
  `max_ticks_per_batch` records the largest such batch (currently capped at 16).
  Healthy operation should mostly produce single-tick batches, with occasional
  doubles. Sustained larger batches suggest the room is falling behind. I/O-only
  polls with zero ticks are normal and excluded. Divide `ticks` by the sum of
  these three counts for mean ticks per nonempty batch.
- `max_tick_work_ms` and `tick_work_ms_total` measure synchronous canonical
  publication/simulation work. `tick_work_percent` is that work divided by the
  reporting interval; it includes OS preemption and is not CPU utilization. It
  excludes room I/O, content loading and spectator encoding. Divide totals by `ticks` for interval means;
  `lateness_ms_total` is provided for the same purpose.

A rising backlog with high tick work indicates expensive simulation; high
lateness with low tick work suggests scheduling delays or other room work.
These are interval diagnostics, not percentile distributions or a CPU profiler.
Timing observations never enter snapshots, hashes, input deadlines or tick-rate
adaptation. Interval counters reset for each reporting interval and each new race; the
backlog gauge retains its last observation within a race.

## Application connection lifecycle

`connection::Connection` is the common application adapter for authoritative and
casual play. `Agreement` distinguishes connecting, receiving settings, a complete
borrowed manifest with its human count, and agreed content. The application loads
and validates assets, then consumes the joining connection with `accept_content`.
Already accepted connections cannot acknowledge different content again. Hosts
first collect player choices, load the finalized content, publish the shared
settings, and accept the same immutable definition through this lifecycle.

The same connection subsequently polls synchronization and gameplay, advances
inputs, and exposes `SessionView` plus mode-specific diagnostics. Casual setup
hands off to a gameplay peer internally; the application does not branch on TCP
setup versus UDP play. The underlying server authority and full-mesh prediction
policies retain their separate implementations.

`identity::new_nonce` uses OS entropy through `getrandom`. Connection/session
identities never consume the simulation's seeded RNG or depend on wall-clock
timestamps. Low-level constructors still accept explicit identities for tests.
Discovery, setup and gameplay share an endpoint record containing its address
and process nonce, so casual rosters do not maintain parallel identity arrays.
Nonces correlate cooperative participants; they are not authentication.

## Player choices and content publication

The production authority collects retried `Join` datagrams before sending a
`Welcome`. Each nonce/address receives one stable slot and immutable player
choices; retries do not replace that slot or its choices. Once the expected
human count joins, the server application applies `RaceOptions::with_players`,
loads the resulting cars, and publishes a manifest and content fingerprint.
`Server` binds in `Collecting`, enters `Loading` once the roster is complete,
then owns either verified `Ready` content or a `Running` authority. It loads no
default race and constructs its timeline/clock only when all humans acknowledge.
Transport never performs asset I/O. `race.cars` and `race.paint` remain bot
settings and defaults for omitted player choices. Names, selected models and
resolved paint are agreed before any gameplay input is accepted.

Both network modes retain these selections across a race restart. They do not
support changing cars or nicknames mid-session. Player IDs and nonces identify
players; duplicate nicknames are display metadata and cannot merge identities.
Lobby custom cars are uploaded before readiness under content-addressed portable
keys. Host content bundles supply custom tracks and cars to receiving clients;
see [custom content](custom-content.md).

## Interactive lobbies

`lobby::Lobby` supplies the pre-race control flow for menu-created casual
peer-to-peer rooms. The host binds TCP and reserves UDP on the same port. Guests enter
only the host's IP/port, connect with a bounded asynchronous attempt, and report their own player
selection and UDP endpoint. The host observes each TCP source IP and distributes
the complete roster, including UDP ports and process nonces, to every participant.
No guest configures the other peers manually. Endpoint sharing does not discover
NAT mappings; casual participants still need mutually reachable UDP endpoints.

The host owns the track, lap policy, bot fill, simulation rate and racer limit.
Each participant owns their nickname, car and paint.
New rooms take the host's launch-file simulation rate, or its saved main Settings
default when launched without a config. Rate is not editable in the lobby;
joiners and replacement hosts retain the agreed value.
Rooms default to a racer limit of seven and fill vacant racing slots with bots.
The limit counts humans and bots together. Humans take slots first. For dedicated
rooms, `[server].capacity` sets the initial racer limit. An explicit server
`[race].bots = 0` starts rooms with bot fill off. Positive values enable fill.
Changing settings or membership increments a generation and clears readiness. Ready updates
for an older generation cannot approve new settings. Changing a player's own
selection clears their readiness. Guests can leave and the host can remove peers
through the lobby API without tearing down an open room. The current menu exposes
leaving; a UI for selecting and removing another participant is still future work.

The host explicitly commits a ready roster of at least two humans and its portable
race manifest. Membership and selections then freeze; guests acknowledge that
same committed roster before handoff. Casual handoff retains every participant's
bound UDP socket and constructs the existing GGRS peer directly. UDP hellos verify
nonces, content and the complete mesh before gameplay starts. This is the same
simulation/runtime used by configured casual sessions, without another setup
connection or a new gameplay transport.

Server-authoritative play uses a separately running, persistent `nfm-server`.
`rooms::Directory` provides bounded TCP discovery: browsers receive room lists and
can create a room, then join its `lobby::Lobby` control channel. Dedicated rooms
have no server-owned car: `View::owner` identifies the creator independently of
transport ownership. Only the current owner can edit settings, commit a start or request
a group return. The server validates the owner's manifest and reserves that
room's UDP socket for its existing `Server` authority. Each room has its own
roster, manifest, socket and authority; one room returning cannot stop another.
Each dedicated room owns a task and sends bounded status snapshots to discovery.
Room tasks share the runtime worker pool; they do not create dedicated threads.
Custom car uploads are shared with the creator for content packaging. Room control
channels remain alive throughout racing. Empty/disconnected rooms release their
resources, while the directory continues serving other rooms. The room browser
uses the configured TCP port (3456 by default); rooms use the next 64 TCP/UDP
ports. Clients joining via `[client].connect` enter the same menu flow. Server
config `capacity` supplies the default maximum roster rather than a fixed count.

Owners may transfer lobby controls to another connected driver before a race.
The control host authenticates the sender and forwards a bounded content bundle
before publishing the new owner. Transfer preserves generation, readiness, member
order, peer endpoints, room key and listing visibility. The recipient validates
and caches the content with the normal manifest path, retaining race options for
later starts. The old owner remains a driver. Casual P2P delegates these same
controls to a guest independently of listener ownership. The first remaining
connected driver in roster order succeeds an owner who leaves or starts spectating.
A room containing only spectators has no owner until someone joins the driver
roster. Transfers and role changes are rejected once a race is committed.

Waiting-room role changes preserve the TCP identity and reconnect credential,
validate driver/spectator capacities, and invalidate readiness. Destination-full
errors leave the current role intact. Dedicated rooms remain open while spectators
are connected. The original casual listener may also spectate: the first driver
publishes confirmed presentation state through it rather than requiring that
listener to simulate a car.

Casual rooms replicate their roster, settings, content and reconnect credential
hashes to peers. Each driver also holds a standby TCP listener on its advertised
UDP port. A failed listener is replaced by an authenticated election over the
last committed driver configuration. A strict majority must agree on a successor;
spectators do not vote. One vote per term and a majority certificate prevent a
minority partition from promoting its own host. A two-player room cannot recover
from a crash with one survivor. It waits for a majority rather than splitting.
Graceful departure contributes the old listener's vote, so a healthy two-player
handoff can complete. The successor endpoint must be reachable from the peers.

The same mechanism works during a running casual race. TCP coordination and
spectator publication move to the elected peer; surviving GGRS simulations and
UDP endpoints stay in place. Original player slots remain fixed until the race
ends. Departed cars coast with neutral inputs, and their restart votes abstain.
Simulation advancement pauses while the room lacks a majority. Spectators follow
the new listener and receive confirmed state from the first surviving driver.
Returning to the lobby removes departed slots and starts a fresh roster next race.
Reconnect tickets follow the new listener without changing participant identities.
This recovers a room from loss of its coordinating peer, not a restarted process's
lost simulation. Live driver resumption and dedicated-server process crash failover
remain unsupported. Elections assume cooperative clients, not Byzantine peers.

Replica updates require acknowledgement by every new driver and a majority of
the previous committed driver configuration. Readiness alone does not retransmit
large content. Graceful delivery retains partial frames in bounded background
tasks; crash elections use already replicated content and verifier hashes.
GGRS is pinned to [upstream disconnect-boundary fix 0cda022](https://github.com/gschup/ggrs/commit/0cda022c7871806b89f81c493d303ee1bb26e70e),
which fixes rollback when disconnecting an already caught-up player.

Every server room has a random 128-bit invitation key. New rooms default to
unlisted. Discovery filters unlisted rooms; key lookup returns an invitation
without exposing it in the public list. The room control handshake also checks
the key. Only the room owner may change listing visibility; doing so preserves
the key, roster, generation and readiness. Keys last until the room closes.

Spectators in both lobby modes have separate identities in `View::spectators`, outside
`members`, capacity, ownership and readiness. They can join before or during a
race. The existing content manifest supplies static assets and race definitions;
the server authority (or the casual roster's first driver's confirmed GGRS state) publishes dynamic
presentation state at up to 20 Hz on the
reliable control channel. Updates coalesce per spectator when its channel is
busy. This state includes transforms, damage geometry, vehicle dynamics, progress
and official results, but excludes AI and simulation internals. Watchers interpolate
between received poses and never step physics or submit inputs. They do not delay
commits or group returns, and resume the same spectator role for the next race.
The spectator limit is 32 per room. P2P spectators connect to the host's TCP
lobby port and never become GGRS participants. Late spectators receive the frozen
manifest and latest confirmed presentation state.

TCP framing lives in `control`, shared with configured casual setup. Lobby and
configured-setup channels have distinct magic tags and the common network version
(57), bounded frames, per-poll I/O budgets and coalesced state updates. Heartbeats
keep waiting rooms alive; an unresponsive established connection times out after
15 seconds. Failed or disconnected guests are removed from open rooms; a host
failure is shown locally so the player can leave and retry.

Lobby handshakes carry a private random 128-bit reconnect credential, independent
of the shared room key and player nonce. The host keeps a bounded reservation for
120 seconds after disconnection, including selection and prior roster position.
Reservations consume driver capacity but do not participate in readiness. A valid
reconnect can also replace its own stale TCP channel before timeout. Other
credentials and role changes are rejected. Returning drivers receive a new UDP
endpoint and must ready up again; a running driver cannot resume a lost simulation.
Spectators can reconnect while racing. A deliberate Leave releases the identity
rather than creating a reservation. The client keeps its last ticket in memory for this process;
server rooms with no connected drivers expire once their reservations expire.
A crashed listener cannot resume its lost simulation; surviving casual peers elect
a replacement as described above.

Interactive sessions retain the TCP lobby during racing and exchange heartbeats.
The host's race-menu action sends a generation-bound `Return` to each connected
guest before returning locally. Race cleanup drops gameplay sockets; then
`Lobby::resume` reacquires UDP, clears readiness, and advances
the lobby generation. Returning guests report their new UDP endpoint with the same
member nonce. Player selections and uploaded cars remain owned by the lobby;
verified preview content remains available locally. The next casual race derives
a fresh match identity from the host nonce and generation, isolating old UDP traffic.
Guests who left during the race are removed from the reopened roster. A failed
control connection is reported in the race menu; gameplay does not depend on TCP
polling succeeding.

This group-return path retains the existing connection. Disconnected guests use
a separate reconnect ticket.
Matchmaking, NAT traversal and relays remain unimplemented.
Config-based direct launches and the headless server's automatic setup remain
supported separately; they do not retain an interactive lobby.

Headless Bevy tests drive two actual game applications from the home menu through
both network modes, including shared track selection, individual car/paint choices,
bots, readiness, real socket handoff, host-only settings edits and agreed race content.
They return to the same lobby and start another race with changed rules, including
custom cars, tracks and music. Three-peer TCP tests
check full roster distribution, settings invalidation, disconnects and explicit
commit acknowledgements.

## Casual serverless sessions

`casual::setup::Setup` coordinates a host-selected match before handing its UDP
socket to `casual::Peer`. Host configs specify the human count, track, rules and
bot choices. Each participant submits a local `PlayerSelection` (nickname, car
and paint); guests also specify an invitation address. The old local player/index/endpoint
list configuration and public explicit-roster constructors have been removed.
Host slot zero and guest slots in connection acceptance order form an immutable
roster. Setup never runs physics or finalizes results.

The host binds TCP and UDP on the same port. TCP reliably carries length-delimited
`Join`, `Settings`, `Loaded`, `Roster` and `Ack` messages. `Join` includes the
guest’s player choices; the host contributes its own choices to slot zero. Only
after all expected humans joined does the application resolve and load the final
car roster. `Settings` then carries that complete selection. Settings reuse the typed
portable manifest in `nfm-content`, including a bounded text asset package when
custom content or directory overrides are selected. Local asset roots are never
transferred. Local content fingerprints must match before the host publishes the
roster. Each guest's UDP endpoint defaults to its observed TCP source IP and bound
UDP port; an explicit `advertise` supports forwarded/multihomed endpoints. All
roster endpoints and nonces must be unique. Source address families must match.

Connection attempts run as cancellable futures with a 250 ms attempt timeout;
relocation retries have a three-second deadline. Setup drains ready messages and
is capped at 64 KiB per direction per connection per poll. Frames have a five-byte
magic/version and a big-endian u32 length, capped at 32 MiB plus 256 KiB of bounded roster metadata.
Serde visitors bound manifest bytes and endpoint lists before allocation.
Connected participants have two minutes to load and acknowledge; partial frames,
unexpected messages, changed identities, invalid rosters and disconnects fail setup.

Guests acknowledge receipt of the complete roster. After their acknowledgement
is flushed, they can hand off; the host waits for every acknowledgement.
Configured direct setup drops its control connections and listener at handoff.
Interactive rooms retain their separate control channel for elections, spectators
and returning to the lobby. Gameplay uses the same UDP port throughout.

`casual::Peer` uses standard GGRS `P2PSession<RaceConfig>`. Each process registers
one local player and every other human as remote; bots are simulation-only. UDP
hello packets check assigned slots, the host-generated match ID, agreed process
nonces and the content fingerprint. Two-phase hello agreement establishes mesh
readiness before GGRS synchronization. Hello retries tolerate packet loss; changing
a nonce stops the match. The setup host remains an ordinary gameplay participant.

The existing bounded socket bridge and fragmentation carry GGRS messages.
There is no input proposal timeline, authority clock, canonical marker or
acceptance deadline. GGRS owns delivery, prediction, save/load/replay, and input
confirmation. Captured local controls remain immutable across prediction stalls;
wait recommendations pace faster peers. The prediction budget is about 500 ms,
as in authoritative clients. A disconnected slot receives neutral controls; GGRS
reconciles its last accepted input boundary. Interactive casual rooms additionally
recover their coordinator through the majority election above. Configured direct
meshes have no persistent room coordinator to migrate. A checksum mismatch still
stops the race.

`session::SessionView` exposes applied history to presentation for both network
modes. A casual official snapshot means all deciding inputs are confirmed and
applied locally; it has no server digest. Periodic GGRS checksums detect divergent
confirmed simulation. Results and input shutdown use confirmed outcomes, while
continuous audio follows prediction and one-shots consume confirmed history.
The complete deterministic simulation, RNG, AI, rules and rollback adapter are
shared with the authoritative path. See the README's casual examples to launch.

## Authoritative sessions

The server owns the canonical input timeline and runs the finalized race.
Clients immediately predict every human driver and the interacting physics world.
GGRS 0.13.0 schedules complete-state save/load/replay; its source is unmodified.
Offline races still call `Simulation::step` directly.

### Server-selected race settings

The server binary reads configuration, collects choices, and loads the finalized
race once before publishing a portable TOML manifest. `Welcome` supplies the
decoded content fingerprint; settings transfer is mandatory. Clients
retrieve missing parts with `ManifestRequest`/`ManifestPart` before loading assets.
The same typed `RaceOptions` schema covers cars, paint, bots, composable AI profiles,
stage, seed, simulation rate, laps and repairs. Local display/audio settings stay
local. `nfm-net` transfers opaque bytes; `nfm-content` validates and decodes them,
and the Bevy adapter requests the selected assets asynchronously.

Settings are immutable for a match, limited to 32 MiB, and transferred in at most
32,768 parts of 1,024 bytes. Requests retry missing parts every 125 ms in batches
of at most 32. Endpoint, session and nonce checks apply; changed part counts or
conflicting duplicate data fail the join. Server replies share the bounded
per-poll discovery budget. No host asset roots are sent: custom paths become
portable keys materialized in the client's own content-addressed cache. Absolute
paths, traversal, invalid hashes, unsupported file types, invalid roster/rules and
unknown fields are rejected before asset I/O. Receiving clients need no matching
local asset installation. Manifests always use one package shape: a `race`
section, a `sources` map (empty for embedded content), and optional bundled audio.
Bare settings manifests and custom selections without bundled sources are rejected;
receivers never resolve host selections against a separate local asset root.

Receiving settings is not readiness. Only after loading the selected content and
matching its fingerprint does the client send `Ready`; all configured humans must
acknowledge before GGRS begins. The same socket remains in use through download,
asset loading and the race. Casual P2P uses the same manifest from its host player over the setup connection.
There is one startup path: every participant submits choices, receives settings,
and supplies its decoded definition for verification. Tests use that same path;
transport tests supply test-owned fixture content at the application boundary.

## Ownership and boundaries

| Component | Responsibility |
| --- | --- |
| `inputs::InputTimeline` | Accept proposals, enforce immutable decisions, substitute missing controls. No sockets or clocks. |
| `inputs::InputHistory` | Resolve speculative controls for a specific player and replay tick. |
| `inputs::ProposalOutbox` | Retry unacknowledged samples and retain recent redundant hints. Receipts do not confirm physics. |
| `clock::AuthorityClock` | Convert elapsed wall time into fixed-tick acceptance deadlines. |
| `authority::Authority` | Publish immutable controls through GGRS and simulate official state. |
| `session::Session` | Receive canonical streams, resolve predictions, fulfil replay requests, verify authoritative state digests. |
| `connection::Connection` | Shared application agreement, handoff and runtime dispatch; no content I/O. |
| `client::Client` / `server::Server` | Discovery, endpoint validation, bounded UDP traffic, polling, and lifecycle. |
| `nfm-sim::rollback::RollbackState` | Execute ordered save/load/advance requests against the isolated simulation world. |

GGRS input ownership is separate from keyboard ownership. The server registers
all human streams as local and each client as a spectator endpoint for publishing.
Each client uses a predictive **P2P session** with every human stream remote at
one authority address. It does not use GGRS's non-predicting spectator session.
No player slot is reserved for the authority, so 1–256 humans remain representable.
Bots are simulation entities, not network endpoints or GGRS players.

## Proposals, deadlines, and finality

Each proposal contains a tick and digital controls. Match identity, player slot,
nonce, and source endpoint are checked at the UDP boundary. The first accepted
proposal for a player/tick wins; identical retries are idempotent, and conflicting
revisions are rejected. Samples are bounded individually, so a batch can contain
both closed old ticks and acceptable new ticks.

`server.input_window_ms` defaults to **150**, accepts 0–250, and is negotiated in
the welcome message. It rounds up to simulation ticks. After gameplay starts,
let `live_frame = floor(elapsed_seconds * tick_hz)` and
`window_ticks = ceil(input_window_ms * tick_hz / 1000)`. Ticks strictly below
`live_frame - window_ticks` close. Current-tick quantization can therefore add up
to one tick to the budget. This setting is fixed for the match, not RTT-adaptive.

The server starts its gameplay clock after GGRS synchronization and the first
accepted proposal, so clients can load and complete the existing countdown before
the deadline clock begins. It then advances independently of missing players.
Finalized controls are never revised. Late proposals receive `Closed`; too-far
future proposals receive `TooEarly`; conflicts receive `Conflict`. Lost receipts
are recovered by retrying the proposal and receiving the decision again. Closed
or conflicting proposals stop retrying. A receipt saying `Accepted` does not
advance a client's GGRS confirmation frontier.

Missing controls repeat the last received sample for up to half a simulation
second, then become neutral. Synthetic samples do not reset that age. Continuous
prediction decay remains a follow-up in [Networking options](networking-options.md).

The official simulation trails the live timeline by the acceptance budget.
Clients remain responsive through prediction. This avoids rewriting published
GGRS inputs or maintaining a second server rollback engine. Official results have
this deliberate finalization delay. Server catch-up is bounded per poll so packet
processing continues between batches.

## Prediction and reconciliation

Clients capture each local tick once, retaining that sample if advancement waits.
Peer hints are provisional and can never replace canonical controls. The game
adapter resolves predicted `AdvanceFrame` inputs from tick-indexed history after
restoring snapshots; it never samples current hardware during resimulation.

The GGRS input envelope contains controls and a canonical marker. All published
inputs set that marker; default predictions clear it. Consequently every canonical
arrival differs from GGRS's unresolved prediction and triggers any necessary
replay, even when the guessed controls were correct. This extra replay is
intentional: silently substituting controls without the marker could cause GGRS
to miss a correction. The marker never reaches the physics engine.

Snapshots include RNG, deformation, fractional motion, contacts, power, damage,
repairs, progress, outcomes, and all AI memory. Bot decisions are recomputed on
replay. Presentation/audio remain outside simulation snapshots.

Prediction history is bounded to about **500 ms** (`ceil(tick_hz / 2)`, clamped to
8–120 frames). GGRS's fixed 128-frame input/output queues still impose limits.
Losing authoritative traffic can exhaust history and return `false` from an
advance attempt; polling continues. A slow player's missing proposals alone do
not stall publication. Prolonged transport failure requires relaunching the match;
checkpoint recovery, active-driver reconnection, live authority migration, and late driver
joining are not implemented. Lobby reconnection and read-only spectator joins use
the separate reliable control channel.

Clock reports help a delayed client catch up a bounded number of ticks per
advance call. Fresh controls target the live timeline rather than being repeatedly
submitted to already closed ticks. Simulation always advances with the configured
fixed timestep, independently of display refresh.

`Session::snapshot()` is predicted state. `confirmed_snapshot(frame)` exposes a
retained GGRS boundary only after its corrections have been applied. Periodic
server clock reports also carry a **state digest**, not a physics snapshot.
`official_snapshot()` advances only when a local confirmed boundary matches that
digest; mismatches stop the race. Online result overlays use this verified state,
so speculative wins and eliminations do not become official results.

Wins by racing or elimination, and draws, neutralize every human and AI driving
input while physics, RNG, damage, power, and race progress continue advancing.
Online clients stop capturing driving controls and submitting proposals only once
the terminal result is server-verified; a predicted finish can still be rolled
back. The server closes new driving proposals but still accepts restart commands,
while acknowledgements and canonical replay keep working. The result overlay
remains visible, engine/surface loops stop, and Escape and fullscreen controls
remain available.

## Restart agreement and diagnostics

Each input carries its original driving bits and an optional round-tagged restart
vote. Its Serde wire form uses a fixed-width flag and round number: GGRS's Bincode
input grouping requires equal encoded sizes for commands and ordinary controls.
Prediction holds driving controls and clears the command. Server substitutions
never invent votes, and provisional authoritative hints cannot commit a vote.

`RaceState::restart` stores the current round, agreed human slots, and countdown
ticks. It is part of snapshots and state digests. Once all human streams vote for
that round, the simulation restores its immutable initial snapshot, increments
the round, and holds gameplay for the countdown. Network frame numbers continue;
neither GGRS nor the UDP sockets are recreated. Commands from old rounds are
ignored, and ordinary driving proposals reopen after an authoritative restart.
Votes work while terminal physics continues under neutral controls. Bots never vote.

`SessionView::diagnostics` exposes GGRS RTT estimates, connection interruptions,
prediction stalls, applied confirmation lag and replay counters. These are local
presentation data, never rollback state. Unavailable RTT measurements remain
unknown rather than displaying zero. The HUD shows ping and waiting status;
F3 toggles the extra race telemetry, confirmation lag and replay details.
`Client::diagnostics` also includes its cumulative server-rejected input tick
count, shown in the F3 details. Repeated receipts do not count a proposal twice;
race restarts retain the counter. Casual sessions wait rather than reject inputs
and leave the counter absent; the HUD hides it in that mode. Dropped ticks are
distinct from UDP packet loss and replay work.

## Routing and wire format

All clients send proposals to the authority and receive its canonical GGRS stream.
The routing choice controls prediction hints:

- `direct`: clients additionally exchange proposal batches with peers.
- `relay`: the server forwards proposal batches to other clients.

Both modes require the authority for finalization. Direct hints cannot keep a
match authoritative after the server disappears. Direct endpoints must be
reachable; ICE/STUN/TURN and automatic relay fallback are not implemented.
Nonces correlate cooperative peers; they are not cryptographic authentication.

Protocol **59** uses an `NFMR`/version envelope and Serde/Postcard packets.
Discovery uses `Hello`, `Welcome`, `Ready`, `PeerQuery`, and `PeerInfo`;
`ManifestRequest` and `ManifestPart` transfer server settings before readiness.
`Inputs` carries at most 32 samples; `Receipt` acknowledges an individual record;
`Clock` carries timeline/digest metadata. `CasualHello` handles serverless content
agreement. `Ggrs` carries bounded GGRS fragments between authority endpoints or
casual peers. Matching builds are required.

Datagrams have a 1,200-byte limit; GGRS messages use up to sixteen 1,024-byte
fragments. Reassembly keeps at most four incomplete messages per endpoint.
GGRS supplies canonical-stream retransmission and acknowledgements; proposals
use bounded redundant batches and receipts. No physics snapshots travel over the
network. IPv6 scope/flow information is preserved. The roster capacity is a
format limit, not a performance qualification.

## Verification without a GUI

`Simulation` and `SyncTest` run the real physics without graphics. Network tests
use real localhost UDP sockets and full race snapshots, including original
tracks, mixed cars, deterministic bots, both routing modes, and packet faults.
Casual tests cover two-, three-, seven- and eight-peer meshes, prediction stalls with immutable
local controls, rollback after delayed inputs, content mismatches, and confirmed
race-end freezing. A headless Bevy test launches casual clients through the
application's network polling, countdown and fixed-step driving schedules.
`Server::poll(now)`, `Client::poll_at(now)`, and `Client::advance_at(input, now)`
let a Rust test control deadlines explicitly instead of depending on CPU speed.
Ordinary clients use the convenience methods backed by `Instant::now()`.

Tests cover accepted late controls, rejected local predictions, synthetic final
controls, receipts, prediction stalls/recovery, authority loss, and immutable
finality. They compare full state at equal confirmed ticks. These tests do not
establish a particular real-world latency tolerance or mixed-platform determinism;
the same simulation suite can be run on each target platform.

Regional discovery and planned dedicated-room migration are described in
[regional servers](regions.md). Dedicated process crash failover remains outside
that planned handoff protocol.

## Local persistence and received content

Campaign progress is saved separately from local preferences in `menu.toml`.
Every graphical launch reads that settings file, including config launches.
Display/audio/navigation preferences stay local. The saved nickname is shared in
the player roster. Tick rate is configured per race/room and is never saved as a
local preference. Dedicated rooms use the server rate.
Menu choices, paint and reconnect credentials are session-only. Old `settings.toml`
and `rejoin.bin` files are ignored; launch files remain read-only inputs.

Received assets remain in the content-addressed cache. Each package includes a
`hashes.toml` file listing verified per-file BLAKE3 hashes; reuse still validates
actual bytes. Cache directories are not scanned as the local custom catalog.
Shared content is exposed for its active room and removed from browsing when
leaving that room. Files explicitly installed in the user's custom directory
remain available normally. Campaign progress and user-authored assets are never
removed by this cleanup.
