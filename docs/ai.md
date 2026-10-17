# AI behavior composition

AI runs in the deterministic simulation. The legacy physics module only receives
ordinary controls, exactly as it does for a human. Java's
[`Control.preform`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L291)
informs the capabilities; its controller, stage-specific branches, and random
personality state are not ported.

## Playing offline

```sh
cargo run --locked -p nfm-game -- examples/races/solo.toml
cargo run --locked -p nfm-game -- examples/races/offline.toml
```

The first launches one keyboard player alone; the second adds three different
bots. Neither config connects to a coordinator or creates game UDP sockets.
Omitting `client.connect` selects local simulation. Set `race.bots = 0` to drive
alone, or increase it to add opponents. Offline supports one human; online
`server.players` counts human peers. Humans and bots together must fit 256 cars.

## Profiles

`race.ai` is an array of profiles. Omit it for defaults, supply one profile to
repeat across all bots, or supply one per bot slot. Car lists and profiles use
human-first, then bot-slot order. Profiles survive online roster negotiation and
are included in pre-race content agreement.

```toml
[race]
bots = 2

[[race.ai]] # One profile repeats for both bots.
goals = [
    { kind = "repair", damage_percent = 65 },
    { kind = "combat", target = "leader", pursuit_ms = 1500 },
    { kind = "race", waypoint_radius = 900 },
]
controllers = [
    { kind = "recover", stalled_ms = 2000, reverse_ms = 1000 },
    { kind = "stunts", power_below = 70, maneuvers = ["roll_left", "back_flip"] },
    { kind = "drive", cruise_speed = 180, corner_speed = 70 },
]
```

Each list is an ordered selector: the first applicable behavior wins. Put
conditional behaviors before unconditional fallbacks. A race goal before combat
always selects racing; a drive controller before stunts handles every available
goal and prevents the stunt controller from taking control. Omit a behavior to
disable it. Repeating one gives each instance its own settings and memory; for
example, a short nearest-opponent attack can precede a longer weakest-opponent
attack. Empty goal and controller lists make a passive bot.

Omitted profile fields use defaults. Omitted `goals` selects repair seeking then
racing; omitted `controllers` selects recovery, stunts, then driving. Combat is
opt-in, so ordinary racing bots do not continually chase a parked human.
Unknown fields, unknown kinds, invalid ranges, and mismatched profile counts are
errors. Speeds use the physics engine's reference-tick units. Durations use
milliseconds and convert to whole simulation ticks, rounding up.

| Goal | Behavior and settings |
| --- | --- |
| `race` | Follow route markers while holding the next required checkpoint; `waypoint_radius` defaults to 900, range 1–2000. |
| `repair` | Seek a reachable repair ring at `damage_percent` (65). Retain the target until repaired or the detour times out; `max_distance` 12000, `timeout_ms` 6000, `cooldown_ms` 2000. Honor exhausted repair allowances and ring-entry latches. |
| `combat` | Pursue `nearest`, `leader`, or `weakest` opponents. Retain a target for `pursuit_ms` (2000), then yield during `cooldown_ms` (2000). `max_distance` 5000; `lead_ms` 200, at most 1000. Finished and destroyed cars are excluded; equal scores choose the lowest player slot. |

| Controller | Behavior and settings |
| --- | --- |
| `recover` | Reverse after being stationary on the ground for `stalled_ms` (2000), for `reverse_ms` (1000). Retain the goal and invert steering while reversing. Yield when airborne. |
| `stunts` | Below `power_below` (70), cycle through `maneuvers`: `roll_left`, `roll_right`, `front_flip`, `back_flip`. Begin only with sufficient `min_height` (1000) and estimated flight time for `maneuver_ms` (1450, about 30 original updates) plus `landing_margin_ms` (500). Use angular feedback, then level for landing. Airborne leveling also works without starting a maneuver. |
| `drive` | Translate any goal into throttle and steering. `cruise_speed` 180, `corner_speed` 70, `corner_angle` 35 degrees, `slow_distance` 1800, `steering_deadzone` 5 degrees. |

## Ownership and extension

The deterministic tick runs three ordered ECS stages:

1. `AiSystems::Sense` builds one compact, slot-sorted view of cars. Bots see the
   same pre-motion world; query iteration order cannot change target selection.
2. `AiSystems::Think` updates all goal memories and selects a `DriveGoal` containing
   a position and a typed reason (`Race`, `Repair`, or `Combat`). It never changes
   physics or controls.
3. `AiSystems::Act` updates all controller memories and selects controls for the
   goal. Driving, recovery, and stunts are independent of the goal selector.

The implementation lives in `crates/nfm-sim/src/ai/`. Navigation, combat, repair,
recovery, stunts, and driving each have a small module. Immutable `Profile` data
is shared through `Brain` components. Every behavior instance owns separate memory
inside its car's `AiState`; timers observe simulation ticks even while another
behavior has priority. `AiState::goal()` and `controller()` expose current choices
for diagnostics without letting presentation mutate the controller.

To add a capability, implement a module operating on the immutable tick context
and its own memory, then add a typed variant to the goal or controller config
and state enums. Update dispatch, validation, profile fingerprinting, and memory
digests. Exhaustive Rust matches identify the required integration points. Extend
the compact perception pass when the behavior needs new shared observations.
There is no string registry, opaque callback state, or separate networking path
for individual behaviors.

Snapshots include every instance's memory, including inactive instances. The
transient perception and selected drive intent are rebuilt before motion after
any restore. Incompatible behavior layouts are rejected before restoring state.
GGRS transports only human inputs; every peer recomputes bot decisions during
prediction and replay. No behavior reads wall time or consumes the physics RNG.
Profiles use a typed integer-only Postcard encoding before BLAKE3 hashing.
Profile order, settings, and the AI implementation version are fingerprinted;
algorithm changes require updating that version and reviewing regression tests.

## Verification and limits

Rust tests run actual motion, collision damage, repairs, stunt bookkeeping, and
power rewards. They compare complete snapshots during GGRS replay. Coverage
includes a three-lap practice race, original stage 1, repairs followed by resumed
racing, combat collisions, four maneuver types, deterministic target ties,
repeated behaviors, profile validation, and direct/relayed UDP convergence.

This supplies the same broad categories of behavior as Java's driver, rather
than exhaustive Java AI equivalence. Combat uses bounded pursuit and velocity
lead, not obstacle-aware interception. Repair seeking uses direct detours to
nearby rings, not a reachability graph. Stunts use conservative flat-surface and
ballistic estimates, not a future collision simulation. Difficult custom tracks,
complex ramps, and aggressive combinations need playtesting and further policies.
The composition boundaries allow those policies to be added without replacing
the race, rollback, or physics architecture.
