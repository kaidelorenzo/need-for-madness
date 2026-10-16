# Need for Madness — Bevy port

A Rust/Bevy single race with original car and stage loading, legacy movement,
stunts, power, collision damage, repairs, and GGRS input-only UDP rollback.
There are no menus. The game starts on the first original stage.

The runtime is entirely Rust. Bevy owns the loop; a contained `legacy_physics`
module supplies the ported solver through ordinary Rust state and functions.
Java is used only by the development reference checks.

```sh
cargo run --locked -p nfm-game
cargo run --locked -p nfm-game -- --stage 8 --cars formula7,king --laps 2
cargo run --locked -p nfm-game -- --stage 1 --players 1 --cars assets/cars/simple.rad
```

All binaries use `clap` for typed arguments, validation, `--help`, and `--version`.
Run `cargo run --locked -p nfm-game -- --help` (or `nfm-server`, `nfm-tools`)
for the available options.

WASD or arrows drive; Space is handbrake/air stunt control; Escape quits.
A graphical session and Vulkan-capable driver are required for the game.
The HUD shows power, damage, progress, standings, and the race result.
Lighting uses an HDR intermediate render target, AgX tone mapping, fixed outdoor
exposure, and sky-tinted ambient fill. Output is tone mapped for standard displays;
the pinned Bevy version does not support native HDR monitor output.
Offline extra slots use the existing basic practice driver, not original AI.

## Content and selection

The repository bundles all 16 original car models, 68 reusable stage-object
models, 32 original stages, and an example custom car, attributed in [NOTICE.md](NOTICE.md).
Content is embedded in the binaries; installed games do not depend on the working
directory. Use `--assets DIRECTORY` for a replacement tree with `models/` and
`stages/`, or pass a custom stage/car path directly.

| Flag | Meaning |
| --- | --- |
| `--stage NUMBER\|PATH` | Original stage 1–32 or stage text path; `practice` selects the procedural course |
| `--cars NAME[,NAME...]` | One built-in name/custom RAD path repeated, or one car per player |
| `--players COUNT` | Offline roster or coordinator roster, 1–256 |
| `--seed U64` | Shared simulation RNG seed |
| `--tick-hz HZ` | Fixed simulation rate, 30–240 Hz; defaults to 30 |
| `--laps COUNT` | Override the stage's lap count, 1–15 |
| `--repairs COUNT\|unlimited` | Per-car repair limit; unlimited by default |

Built-in names: `2000tornados`, `formula7`, `canyenaro`, `lescrab`, `nimi`,
`maxrevenge`, `leadoxide`, `koolkat`, `drifter`, `policecops`, `mustang`, `king`,
`audir8`, `masheen`, `radicalone`, `drmonster`.

Car geometry and wheel placement come from RAD. Original built-in handling is
separate data from `CarDefine.java`; custom cars use the original `stat()` and
`physics()` conversion. Stages resolve placed object models and their collision
volumes, route markers, checkpoint heights, repair rings, seeded piles, boundaries,
and starting grids. Invalid content fails before simulation starts.

Simulation rate is independent of display refresh. `--tick-hz 60` runs smaller
fixed steps at normal game speed. Motion, acceleration, gravity, grip and air
control use the fixed timestep; legacy counters and discrete controller updates
retain their original simulation-time cadence. GGRS predicts about 250 ms ahead
(8–60 frames, scaled by rate), then waits for
missing inputs while networking continues. Peers and the coordinator must select
the same rate.

30 Hz remains the Java fidelity baseline. Higher-rate handling is experimental:
normal driving is covered by equal-time tests, but jump-heavy recordings can
follow different trajectories and miss checkpoints that the 30 Hz recording
passes. Rendering interpolates between simulation states; camera smoothing uses
elapsed time.

## Multiplayer

Run the coordinator, then each client in another terminal with the same content
options. For example:

```sh
cargo run --locked -p nfm-server -- 127.0.0.1:3456 --players 2 --stage 1 --cars formula7,king --seed 42 --route relay
cargo run --locked -p nfm-game -- --connect 127.0.0.1:3456 --stage 1 --cars formula7,king --seed 42
```

Run the client command once per player. One car selection automatically expands
to the roster negotiated by the coordinator. A list must match the full roster.
Peers acknowledge a BLAKE3 fingerprint of the decoded track, models, car roster,
rules, grid, and seed before starting; mismatches stop startup with an error.
Assets are loaded locally, not transferred over UDP. The graphical client loads
RAD cars and stage files asynchronously through Bevy asset loaders and retains
their handles for the race. Simulation starts only after loading and validation
complete. The server and simulation tests use the same parsers synchronously.

Use `--route direct` for peer-to-peer prediction inputs or `--route relay` to
proxy them through the coordinator. Each cooperative peer owns its immutable
tick-indexed inputs. Late inputs automatically roll back incorrect predictions;
complete frames confirm locally. Missing inputs never become permanent guesses.
GGRS owns prediction, retransmission, confirmation, and rollback. The coordinator
handles content agreement, discovery, and optional opaque packet forwarding.
Protocol 9 requires matching client and coordinator builds. See
[GGRS networking](docs/networking.md) for waiting behavior and the transport design.

Use `RUST_LOG=nfm_net=debug,info` to see rollback and connection diagnostics;
both the graphical client and coordinator use tracing.

For multiple machines, bind the coordinator to a reachable interface. Direct
mode also needs peer-reachable UDP endpoints. There is no ICE/STUN/TURN
negotiation or automatic change of routing mode. Choose relay when direct UDP
connectivity is unavailable. After synchronization, direct peers can continue
without the coordinator.

The roster stays fixed for a match. The 256-player limit is a format capacity,
not a performance guarantee; collisions and direct peer traffic scale
quadratically. Authentication, matchmaking, disconnect recovery, state
resynchronization, and in-progress joining are not implemented.

## Testing without graphics

`Simulation` and the GGRS-backed `SyncTest` run in Rust tests without a GPU,
sockets, sleeps, or a separate headless executable:

```sh
just test-sim
cargo test --locked -p nfm-content
cargo test --locked -p nfm-net
cargo test --locked -p nfm-game # asset pipeline and CLI tests; no window
```

Tests cover original content loading, independent Java physics/format fixtures,
race rules, complete-state replay, and repairs and outcomes across GGRS rollback.
UDP tests exercise direct/relay routes, loss/reordering, and prediction
stall/recovery separately. Compare applied snapshots at equal confirmed ticks.
The asset tests compare all 16 cars and 32 stages against synchronous content
loading, check caching and failed loads, and drive the fixed-update simulation.
The recorded stage-1 race checks an expected state fingerprint after every tick
and asserts its final result. CI runs the same suite on Linux, Windows, and macOS
in debug and release builds.

## Development

Rust and dependency versions are pinned. Run `just check` for formatting, strict
workspace Clippy, and all Rust tests. The independent Java reference checks need
Java 21 and the pinned, ignored checkout at `reference/multiplayer-java`:

```sh
cargo run --locked -p nfm-tools -- oracle
```

This reads original source and compiles focused adapters. Fixtures are changed
only with an explicit reference path and `--write`; inspect those changes.

For the managed cloud environment:

```sh
sh tools/cloud/install.sh
. tools/cloud/env.sh
sh tools/cloud/smoke.sh --players 4 --stage 1 --cars formula7,king,radicalone,drmonster
```

The wrapper creates its own X display and Mesa renderer, writes
`target/race-smoke.png`, advances at least 180 simulation frames, and cleans up.
No desktop session needs to remain running.

[Architecture](docs/architecture.md) describes ownership and rollback.
[Physics provenance](docs/physics.md) records source mappings and adaptations.
Original AI, sound, painter/rendering effects, and exhaustive original-game replay
parity are outside the completed single-race foundation. Linux validation does
not establish mixed-platform determinism; the configured hosted CI matrix must
actually pass before that claim can be made.
