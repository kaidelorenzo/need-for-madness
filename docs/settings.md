# Local settings and race launches

Every graphical launch reads **`menu.toml` in the per-user game data directory**,
whether the game opens the menu, launches a configured race, or connects to a
server. It sits beside `progress.toml`, outside the repository:

- Linux: `$XDG_DATA_HOME/need-for-madness/menu.toml`, usually
  `~/.local/share/need-for-madness/menu.toml`.
- Windows and macOS: the platform-local application data directory selected by
  `directories::ProjectDirs`; the same directory used for campaign progress.

A missing file uses defaults. Omitted fields also use defaults. Unknown fields,
invalid sizes/volumes and tick rates outside 20–240 are rejected; the game falls
back to defaults and shows the error on the Settings page. Loading never rewrites
a bad file. An explicit settings edit can replace it with the current format.

This is a preferences file. It contains no player identity, paint, browsing
history, campaign progress, lobby credentials or cached content.

```toml
tick_hz = 120 # Default for races started from the menu.
navigation = "checkpoint" # "checkpoint", "opponent", or "off".

[display]
width = 1280
height = 720
fullscreen = true
hdr = true
camera_view = "chase" # "chase", "orbit", or "trackside".

[music]
enabled = true
volume = 0.6
# stage = 8 # Optional local stage soundtrack override, 1–32.
main_menu = "interface"
stage_selection = "nfm2_stages"
car_selection = "nfm2_cars"

[effects]
enabled = true
volume = 0.7
```

The main-menu Settings page edits fullscreen, HDR, music/effects volume and the
default simulation tick rate. Changes apply immediately and save atomically,
including when the program was launched with a race config. F11 also persists
fullscreen changes. Initial window size, camera/navigation defaults and menu
music choices can be edited in the file while the game is closed; the file is
loaded at startup. Runtime camera/navigation switches and mute hotkeys remain
session controls.

Launch files contain race/session information: track, cars, player selections,
bots, game rules, content paths and server/P2P connection details. They cannot
contain `[client.display]`, `[client.music]`, `[client.effects]` or
`client.navigation`. Local preferences are never sent to other players or written
back into a launch file.

Simulation tick rate is a shared rule. An explicit launch `race.tick_hz` selects
that configured race's rate; dedicated rooms use the server's configured rate,
and P2P rooms agree on their room setting. The saved `tick_hz` supplies the default
for new menu races and P2P rooms you host. Returning from a configured race to the
menu uses the saved default for subsequent races, preserving the current race's
rate until it ends.
