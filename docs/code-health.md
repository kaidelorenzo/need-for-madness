# Code health review

This is a source/dependency review, not a performance profile or a claim that
all potential dead code has been proved absent. Review date: 2026-11-03.

## What actually needs simplifying

The workspace has roughly 108,000 lines of Rust, approximately half in tests and
diagnostics (file/module classification, not an exact coverage measure). Raw line
count therefore overstates runtime complexity. The main pressure is mixed
responsibilities in graphical application modules, followed by overlapping menu
and network state transitions. Adding a general-purpose framework would not
remove those domain decisions.

The first cleanup keeps behavior and public formats unchanged:

- `menu::navigation::screens` describes screen contents and resolves the active
  screen/overlay. Widget construction, focus, styling and event dispatch remain
  in `menu::navigation`. Display and dispatch share one resolver instead of two
  copies of overlay priority. The navigation module falls from 1,149 to about
  530 lines; screen descriptions remain ordinary typed Rust values.
- `presentation::model_mesh` owns CPU-side polygon conversion and overlap ordering.
  Scene construction and update systems no longer contain that implementation.
  Existing presentation tests have their own file. The orchestration module
  falls from 2,322 to 948 lines. This is a responsibility split, not a claim that
  moving code deletes complexity or accelerates rendering.
- The unused explicit Bevy `bevy_gizmos_render` feature is removed. There are no
  game gizmo callers; the normal game dependency tree no longer includes the
  gizmo renderer. Optional packages may remain in Cargo.lock. No FPS improvement
  is asserted.
- Architecture documentation now reflects native interactive UI, the main
  Settings tick-rate default, existing recovery support and the current protocol
  constant instead of obsolete numeric protocol history.

No physics, AI policy, race rules, protocol version, saved schema or scheduling
behavior changes in this pass. Existing tests exercise the production systems;
there are no new tests merely asserting file layout.

## Existing libraries are doing useful work

| Concern | Existing library/boundary | Review decision |
|---|---|---|
| UI buttons, focus, text/caret/selection | Bevy UI widgets and input-focus plugins | Keep native widgets; share screen definitions and activation rules. |
| Controller brands and labels | bevy_action_map | Keep the existing naming boundary rather than duplicate vendor tables. |
| Polygon triangulation | earcutr | Keep validation and NFM surface semantics around the triangulator. |
| Scenery ordering/splitting | plane-split / euclid | Keep; do not replace with another handwritten geometry engine. |
| Static navigation graph search | petgraph | Keep physical lane/checkpoint constraints as domain code. |
| Rollback | GGRS | Keep the library adapter and explicit authoritative input policy. |
| Concurrent I/O, tasks and HTTP | futures, Tokio, Axum | Keep sync protocol/domain steps separate from runtime adapters. |
| Serialization, validation and errors | serde, postcard, toml, thiserror | Keep one current schema; avoid compatibility aliases before release. |
| User directories and atomic files | directories, tempfile | Keep the existing platform and persistence boundary. |

A manifest/source-identifier pass found no obvious unused direct dependency;
that is a heuristic, not an unused-dependency proof. Adding a codec, behavior-tree
framework, navigation mesh or UI framework needs a concrete reduction in policy
or maintenance work. Small, bounded adapters are not automatically bloat.

## Review targets and follow-up status

1. **Audio effects — first boundary completed below.** `audio/effects.rs` combines sample policy, continuous voice
   control, confirmed event observation and spatial playback. Separate pure cue
   selection from sink/entity lifetime; preserve the confirmed/speculative sound
   boundary. Measure duplication before adding a mixer abstraction.
2. **Lobby/application transitions — first boundary completed below.** `menu/network.rs` coordinates browsing,
   selection, content preparation and race/session handoff. Review ownership of
   pending connections versus committed lobbies and make invalid combinations
   harder to construct. Keep reliable room protocol policy in nfm-net and visual
   navigation in nfm-game. This requires lifecycle/rejoin tests, not file moves
   alone.
3. **Rendering sub-boundaries.** The extracted model geometry still combines
   reusable polygon conversion with stage-wide overlay ordering. Split those only
   when their dependencies or changes diverge. Keep surface-material policy
   separate from scene lifetime; avoid a generic scene-builder framework.
4. **AI search/execution — exact duplicates removed below.** Preserve the existing goal/controller/forecast split
   and deterministic planning clocks. Review duplicate forecast work with work
   counters and saved scenarios before replacing policy with another framework.
   Sharing code is useful only when the computations have the same contract.
5. **Test and documentation navigation.** The main menu test file remains large;
   group additional lifecycle cases by behavior as those tests change, reusing
   the production harness. Keep Java reproduction and simulation evidence.
   Old progress notes are history, not the current architecture contract.

These are review targets, not evidence of redundant functionality that can be
safely deleted. Multiplayer migration, custom content, campaigns and legacy
physics account for genuine product requirements. The Java-shaped solver and
small runtime-neutral I/O crate retain deliberate comparison/runtime boundaries.

Validation: all 285 active game tests pass in a serial headless run; eight
optional rendering tests remain ignored. This includes real local TCP/UDP lobby
flows, native focus/buttons/text editing, scene initialization and mesh checks.
Strict all-target/all-feature game Clippy, formatting and diff whitespace checks
pass. The moved polygon-conversion implementation is unchanged after visibility
and formatting normalization. No rendered-frame/FPS improvement is claimed.


## Follow-up: cue policy, connection ownership and duplicate forecasts

`audio::effects::cues` selects engine/surface recordings, computes positional cue
values and observes confirmed event counters. It has no sink/entity/I/O operations.
The effects adapter owns snapshot selection (predicted loops versus confirmed
one-shots), budgets, fades, spawning and pause/mute behavior. Cue values no longer
carry a playback `retained` flag; the adapter consumes matching cues as it retains
voices. Event history stores only player ID, progress, repair/trick/tire counters,
destruction and damage. It no longer clones geometry, integration and AI state
inside an entire previous CarSnapshot. Category gain, attenuation and source cue
rules are unchanged.

`menu::network::connection` owns a single Idle/Pending/Ready state. This replaces
independent pending-task and connected-stream options. The original input and
connection mode identify the attempt; edits/navigation cancel it, and a successful
stream can be handed off only once. Literal endpoints retain their existing
immediate setup path. `network::session` owns the reliable lobby retained during
racing and its transfer back to the menu. It keeps graceful departure in Drop;
taking its lobby for transfer prevents Drop from leaving the transferred room.
Room protocol policy remains in nfm-net; no new protocol or async job layer exists.

AI candidate generation preserves first-occurrence order while removing only
exact duplicate ground ControlPlans and repeated maneuver proposals within one
stunt search. A navigation suggestion already in the repertoire cannot trigger
four identical failed preparation trials again. Short pulse durations can coincide
with each other or an ordinary steering candidate. Their repeats need no rollout.
Different controls, horizons, motion/random states and clearance proof contracts
remain separate. Existing candidate-local direct/detour caches retain their keys,
validity checks and lifetime; no broader cache or scheduling change was justified.

A solver-based comparison counts ground rollout calls and checks the winning
control and complete score against the unfiltered list at 21/120 Hz. One-tick
search phases use 12 evaluations instead of 16; two-tick phases use 14 instead of
16. This is a bounded work reduction, not an FPS claim. A second real-input test
compares motion, physics, integration, progress, actual full-power rewards and
per-tick rollback when a stunt repertoire repeats choices. Physics, ranking,
profile formats and agreement versions remain unchanged.

Follow-up validation: 411 simulation unit and 31 integration tests pass (82
optional reports ignored), including the new exact solver-selection and real
stunt/RNG/rules/replay contracts. All 285 active game tests pass in serial, with
eight optional rendering tests ignored. Seven content navigation/replay and four
resource/traffic tests pass. Strict all-target/all-feature simulation/game Clippy,
formatting and diff whitespace checks pass. No graphical/FPS claim is made.
