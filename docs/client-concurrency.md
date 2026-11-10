# Client frame isolation

This is a proposed ownership change, not a description of an implemented
background simulation. The current client advances simulation and rollback from
Bevy's `FixedUpdate`. These calls must return before that frame can finish.

## Existing parallelism and its limits

Asset loading and menu previews already use background jobs. AI lookahead also
evaluates independent candidates on a scoped task pool, then sorts the results
into a stable order. Scoped jobs still block their caller until completion.
Putting another `async` wrapper around that call would not isolate rendering.

The simulation deliberately uses an ordered ECS schedule. Physics, collisions,
shared random draws and rollback must retain deterministic ordering. Bevy's
multithreaded default plugins already enable pipelined rendering on our native
targets. That overlaps main/render work but still synchronizes extraction with
the main world; it does not make gameplay advance independently of the frame.

The dedicated server already runs one asynchronous task per room on a shared
Tokio pool. That is separate from the graphical client's frame problem; it does
not need a new thread per room.

## Proposed boundaries

| Owner | Work | Published data |
| --- | --- | --- |
| Main Bevy world | Window events, input capture, UI, camera, audio presentation, render extraction | Tick-addressed controls and lifecycle commands |
| I/O/admission | Receive/send packets, timestamp receipt, accept/reject proposals, retransmit and finalize canonical input records | Ordered network records and diagnostics |
| Simulation | Physics, AI, snapshot history, prediction and rollback | Immutable completed views and presentation events |

Keep one owner of each mutable simulation/session. Do not share a `World` behind
a mutex that rendering has to acquire. Move the backend, including GGRS rollback
and its snapshot history, rather than spawning separate tasks that compete to
mutate it. Protocol/session ownership will need to be split explicitly before
I/O and simulation can run independently; they currently live together.

Use the existing Bevy compute-task facilities for bounded CPU jobs and ordinary
`futures` for orchestration. Keep Tokio-specific socket/timer/executor adapters
in `nfm-runtime`. A CPU simulation call does not become cooperative merely by
being inside a future. Start with one bounded step/replay batch per scheduled
compute job, keeping backend ownership between jobs, and measure scheduling
overhead before selecting its granularity. Avoid nested executors waiting on
the same exhausted pool.

Independent bot calculations can share an immutable perception snapshot and
write disjoint results. Commit those results by stable player ID before advancing
physics. Completion order must never decide which controls get used, advance a
shared random stream, or trigger a different fallback. Any random prediction
state must be isolated just as it is in the existing lookahead candidates.

## Rendering and input timing

A published view needs the previous/current predicted snapshots, tick/round,
publication time, canonical result, diagnostics and a generation/revision. All
presentation systems in a frame must read the same view. Acquire it without
waiting for unfinished work, before presentation consumers run. Interpolation
must use the published simulation times; the main world's fixed-time overstep
alone will no longer describe the simulation clock.

Sample controls on the main thread and assign them to simulation ticks
independently of worker completion. Preserve restart edges and their round.
Transmit proposals promptly even during a replay. Do not wait for expensive AI
work before sending human inputs. Background execution can add snapshot latency;
measure input-to-publication-to-render latency rather than judging this change
only by FPS.

Coalesce obsolete *presentation views*, not input ticks or authoritative history.
Use bounded channels, retain unconsumed tick-addressed inputs, and report overload
instead of silently losing controls. Audio, checkpoint, trick and waste events
need stable identities and reconciliation rules so skipping a rendered snapshot
does not lose an event or play it twice during rollback.

Returning to the menu, reconnecting and restarting must invalidate the previous
generation. An old job must never publish into a new race. Offline pause freezes
the simulation clock; opening a multiplayer menu leaves the session running.
Countdowns, confirmed results and spectating retain their existing semantics.

## Input deadlines under load

Authoritative sessions already close ticks on a fixed server clock and fill
missing inputs synthetically. An old input cannot reopen a finalized tick or
extend another player's window. The default acceptance allowance is 150 ms,
rounded up to whole ticks; the deadline includes the tick being completed.
Rejected proposals receive explicit receipts. Relay mode forwards only accepted
samples. Direct prediction hints remain speculative and cannot change the
canonical history. Casual P2P has no trusted authority and does not offer this
anti-late-input guarantee.

Today the server checks application poll time, not a separately recorded packet
arrival time. CPU stalls can therefore cause an on-time datagram waiting in the
socket to be rejected. Independent receive/admission work should timestamp at
first receive and order proposal/deadline records together. A deadline must not
overtake already received inputs. Kernel-arrival timestamps would be a further
platform-specific refinement; first-receive timestamps alone cannot eliminate
socket-buffer delay.

The lightweight input ledger should accept/reject and relay promptly even if
the finalized simulation is behind. Canonical records can queue for simulation;
the server must never publish a state digest before computing that state. Do not
widen deadlines to hide overload. This policy limits lag-switch advantages; it
is not general protection against a client fabricating controls.

## Implementation order and checks

1. Separate an owned, immutable race view from access to the live session.
   Preserve current synchronous execution while updating presentation consumers.
2. Move the whole simulation/rollback backend behind that view. Compare identical
   input streams and canonical histories between synchronous and background runs;
   vary job completion order without changing state hashes. Test pause, restart,
   result confirmation and cancellation, including menu/rejoin transitions.
3. Separate transport/admission from replay execution. Exercise timely and late
   packets while deliberately stalling simulation. Verify prompt relay, unchanged
   deadlines, no lost tick records and bounded memory under overload.
4. Parallelize additional per-bot work only where profiling justifies it. Check
   identical decisions and replay hashes across worker counts.

Record render-frame duration, simulation-view age, input queue depth, tick work,
replayed ticks per batch, I/O-to-relay delay and input-to-render latency. Report
degradation using existing performance logging conventions. Keeping rendering
independent of a simulation spike is the goal; making all CPU cores busy is not
a useful success criterion by itself. GPU or memory-bandwidth limits still need
separate profiling.
