# Need for Madness — Bevy port

A playable single-race prototype: a configurable roster, one original car, a three-lap test
course, ramps, air stunts, collisions, damage, and input-only UDP rollback.
There are no menus. Solo mode includes a practice opponent.

```sh
cargo run --locked -p nfm-game
```

WASD or arrow keys drive; Space applies the handbrake and enables airborne
stunt controls. Escape quits. A graphical session and Vulkan-capable driver
are required. The cloud environment can run the rendered smoke test instead.

For multiplayer, choose the roster size and route on the coordinator, then start
that many clients (four in this example):

```sh
cargo run --locked -p nfm-net --bin server -- 127.0.0.1:3456 --players 4 --route relay
cargo run --locked -p nfm-game -- --connect 127.0.0.1:3456
cargo run --locked -p nfm-game -- --connect 127.0.0.1:3456
```

Use `--route direct` to exchange prediction inputs directly between peers, or
`--route relay` to proxy them through the server. Each cooperative peer owns its tick-indexed inputs. Clients automatically
roll back incorrect predictions when actual inputs arrive, and confirm frames
once all players' inputs are known. The server collects and forwards the same
inputs; it never finalizes guesses or arbitrates inputs. Direct gameplay can
continue without server polling after discovery; initial discovery still needs
the coordinator.
Clients negotiate the configuration automatically. The race starts when the
configured roster is full and keeps that roster for the match.

The supported count is 1–256, bounded by the player ID format. This is a capacity
limit, not a performance guarantee: collisions and direct peer traffic scale
quadratically. Local UDP races are tested with 1, 3, 4, and 8 clients in both modes.
For offline practice, use `--players COUNT`; other slots use practice AI.

For multiple machines, bind the coordinator to a reachable interface and give all
clients its address. Direct mode also needs peer-reachable UDP endpoints.
There is no ICE/STUN/TURN negotiation or automatic switch to relaying peer inputs.
If direct traffic fails, complete input frames forwarded by the server still correct predictions.
Use the same build everywhere. Authentication, matchmaking, disconnect recovery,
state resynchronization, and in-progress joining remain unimplemented.

## Headless simulation testing

The public Rust `Simulation` and `Session` APIs run the same ECS schedule used
by the game, without a window, GPU, sockets, sleeps, or a separate executable.
Rust integration tests own the input timeline and advance exact ticks:

```rust
use nfm_sim::{input::Input, race::Simulation};

let mut simulation = Simulation::default();
let up = Input::from_bits(Input::UP).unwrap();
for _ in 0..120 {
    simulation.step([up, Input::NEUTRAL]);
}
assert_eq!(simulation.frame(), 120);
assert!(simulation.snapshot().cars[0].body.z > 0);
```

Run `just test-sim` (or `cargo test --locked -p nfm-sim`). The tests cover
reference physics fixtures, full-state replay, damage restoration, race completion,
and cooperative rollback under reproducible packet schedules. Tests compare full
snapshots at confirmed ticks; digests provide compact regression fingerprints.
Real UDP routing/loss tests remain in `nfm-net`, separate from simulation tests.
There is no stdin control protocol or headless application to maintain.

## Development

Rust is pinned by `rust-toolchain.toml`; dependency resolutions are in `Cargo.lock`.
A C compiler/linker is required. Linux desktop runtime needs X11, xkbcommon,
Vulkan, and a GPU driver (Mesa lavapipe also works). Sound is not enabled.

`just check` runs formatting, strict Clippy, and workspace tests. Equivalently:

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

For the managed cloud environment:

```sh
sh tools/cloud/install.sh
. tools/cloud/env.sh
sh tools/cloud/smoke.sh
```

The smoke test creates `target/race-smoke.png`, advances at least 180 simulation
frames, and exits. Installation uses user-local directories under `/workspace`.
Java 21 is needed only to regenerate the independent reference fixtures:

```sh
cargo run --locked -p nfm-tools -- oracle
```

That command reads the pinned, ignored upstream checkout in
`reference/multiplayer-java`, compiles the Java oracle, and verifies the checked-in
fixtures. It does not overwrite fixtures unless explicitly given `--write` after
the reference directory argument.

## Documentation

- [Architecture and network protocol](docs/architecture.md)
- [Physics provenance, fidelity, and determinism](docs/physics.md)
- [Original material attribution](NOTICE.md)

The simulation now accepts immutable per-player car definitions with
`Simulation::with_cars`. `CarDefinition::from_rad` decodes the supported RAD
geometry subset and takes handling stats separately; `BUILTIN_SPECS` contains
all 16 original built-in handling records. This API is covered by mixed-car
rollback and Java collision fixtures. The game/network UI still uses the default
Tornado; custom selection, custom handling blocks, stages, and content negotiation
remain to be implemented.

Current playable scope is the 2000 Tornados car on a procedural test course, rather than an
import of every original car and stage. Rendering, audio effects, repair stations,
and original AI are not parity targets for this slice. Linux x86_64 rendering and
replay are tested here. CI includes the canonical headless replay on Linux,
Windows, and macOS; those hosted jobs have not been run from this workspace.
