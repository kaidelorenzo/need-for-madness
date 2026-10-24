# Race launch examples

These are optional TOML launch configurations, not application internals or a
second configuration layer. A launch with no arguments opens the main menu,
using built-in race defaults and local preferences from the per-user `menu.toml`
settings file. Passing a race preset starts its race directly using those same
local preferences. Server-directory presets open the server's room list. Copy a preset outside
the checkout for personal settings, or use a preset directly.
Pass one file to the game or server to choose a preset:

```sh
cargo run --locked -p nfm-game -- examples/races/solo.toml
```

| File | Purpose |
| --- | --- |
| `solo.toml` | One local player, no bots or networking. |
| `offline.toml` | One local player against three bots with different AI profiles. |
| `multiplayer.toml` | Authoritative server: two humans and two bots. |
| `client.toml` | Join the server; receive its race settings automatically. |
| `casual-host.toml` | Host a serverless two-human P2P race with two bots. |
| `casual-join.toml` | Join a casual host and receive its settings and roster. |
| `casual-seven.toml` | Host seven humans without bots; guests use the join preset. |

Paths in a launch configuration resolve relative to that file. Bundled stage/car
names do not need filesystem paths. See [the README](../../README.md) for settings
and multiplayer startup.

Use `[player]` in your own preset to choose a nickname, car and paint. Both
casual examples intentionally use the same car with different paint and names.
The host publishes the final roster after collecting every player’s choices.
