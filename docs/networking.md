# GGRS networking

For the source-level comparison of late-input policies, server authority, and
alternative libraries, see [Networking options](networking-options.md).

GGRS 0.13.0 owns runtime input queues, prediction, acknowledgements,
retransmission, confirmation, and rollback scheduling. The custom rollback
engine and complete-frame authority protocol have been removed.

`nfm-sim::rollback::RaceConfig` supplies tick inputs, complete local snapshots,
and stable player-slot addresses. `RollbackState` fulfils GGRS save/load/advance
requests in order. Snapshots include RNG, deformation, continuous motion,
contact state, progress, power, damage, and repairs. They stay local: GGRS sends
human inputs and protocol/checksum metadata, never physics snapshots. AI cars
are not GGRS players or network peers. Every peer recomputes their inputs during
normal simulation and replay, restoring bot memory from local snapshots.
`server.players` counts humans; the shared `race.bots` count adds AI cars.
Ordered AI profiles and their parameters are fingerprinted before startup. Every
behavior instance’s memory is restored, including inactive behaviors.

`nfm-net::session::Session` runs a GGRS P2P session and retains a submitted input
unchanged while its tick is waiting. Bevy steps the session from its fixed
schedule and polls networking between ticks. Offline races step `Simulation`
directly; there is no second rollback engine.

## Prediction and waiting

The prediction window is `clamp(tick_hz / 4, 8, 60)` frames: about 250 ms across
20–240 Hz. This deliberately replaces the previous eight-second custom history.
GGRS's input and pending-output queues are fixed at 128 frames; increasing the
public prediction setting alone cannot safely enlarge them. The maximum of 60
also leaves room for acknowledgement lag.

When inputs fall behind that window, advancement returns `false`. The game
pauses prediction, continues polling, and resumes when GGRS recovers the missing
inputs. A waiting frame keeps its first local input even if hardware controls
change during retries. A 30-second peer timeout or a checksum desync terminates
the race rather than substituting disconnected-player inputs. Reconnection is
not implemented.

`Session::snapshot()` returns the predicted frontier. Receipt alone does not mean
late corrections have been applied: GGRS applies them on an advance attempt.
`confirmed_snapshot(frame)` returns a retained GGRS save boundary only after its
preceding inputs have been confirmed and corrections applied. Old or not-yet-saved
boundaries return `None`. Inspection references follow GGRS's save-cell reuse.
Final-state tests advance far enough to save the requested boundary, then compare
that exact state.

## Direct and relayed transport

The coordinator checks the immutable content fingerprint, assigns a fixed roster,
and distributes peer identities and UDP endpoints. It has no simulation clock,
input timeline, authority, or rollback implementation.

- **Direct:** GGRS messages go to the addressed peer. After synchronization, the
  coordinator may disappear without interrupting the race.
- **Relay:** the coordinator validates the sending endpoint/session/nonce and
  forwards opaque fragments to their addressed peers. GGRS supplies reliability
  and confirmation; the coordinator never interprets inputs.

Direct mode needs peer-reachable UDP endpoints. There is no ICE/STUN/TURN or
automatic fallback to relay; choose relay when direct connectivity is unavailable.
Peer nonces correlate messages and are not cryptographic authentication.

## Wire protocol 11

An `NFMR`/version envelope precedes a Serde/Postcard packet. Discovery uses
`Hello`, `Welcome`, `Ready`, `PeerQuery`, and `PeerInfo`. `Ggrs` packets contain
source/target slots, match identity, source nonce, and bounded fragments.
Matching builds are required; protocol 8 is incompatible.

A fixed 1,200-byte serialization buffer enforces the datagram budget. GGRS messages
use 1,024-byte fragments with at most 16 fragments per message. Reassembly retains
at most four incomplete messages per peer and tolerates reordering and duplicates.
Incomplete messages may be discarded under pressure; GGRS retransmits its logical
messages. The adapter adds no acknowledgements, retry timer, or reliability layer.
Bounded deserialization rejects excessive fragment lengths before allocation.
IPv6 scope and flow information are preserved.

Rosters support 1–256 slots. This is a format capacity, not a performance
qualification: simulation collision pairs, GGRS endpoints, roster metadata, and
traffic grow with the roster. Fragmentation keeps large metadata within the UDP
budget. Tests cover maximum-size reassembly, 256-car snapshot replay, and live
1/3/4/8-peer direct and relay sessions, plus 40-peer multi-batch discovery.

## Validation

`nfm-sim::rollback::SyncTest` runs GGRS's checksum-checking replay session against
the real simulation without rendering, networking, sleeps, or a custom tick path.
Tests compare full snapshots with uninterrupted execution, including deformation,
repairs, fractional motion, original handling, and seeded control changes.

UDP tests separately exercise both routes, removal of the direct coordinator,
loss/duplication/reordering, and prediction stalls followed by recovery. They
compare applied, confirmed snapshots at fixed ticks. Recorded-race fingerprints
and independent Java fixtures remain unchanged.
