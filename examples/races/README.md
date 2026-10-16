# Race launch examples

These are optional TOML launch configurations, not application internals or a
second configuration layer. A launch with no arguments uses built-in defaults
and does not read any configuration file. Copy a preset outside the checkout for
personal settings, or use a preset directly.
Pass one file to the game or coordinator to choose a preset:

```sh
cargo run --locked -p nfm-game -- examples/races/solo.toml
```

| File | Purpose |
| --- | --- |
| `solo.toml` | One local player, no bots or networking. |
| `offline.toml` | One local player against three bots with different AI profiles. |
| `multiplayer.toml` | Two human peers and two bots; use the same file for coordinator and clients. |
| `smoke.toml` | Drive automatically, save a screenshot, and exit after six simulated seconds. |

Paths in a launch configuration resolve relative to that file. Bundled stage/car
names do not need filesystem paths. See [the README](../../README.md) for settings
and multiplayer startup.
