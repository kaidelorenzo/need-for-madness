# Local settings and race launches

Every graphical launch reads **`menu.toml` in the per-user game data directory**,
whether the game opens the menu, launches a configured race, or connects to a
server. It sits beside `progress.toml`, outside the repository:

- Linux: `$XDG_DATA_HOME/need-for-madness/menu.toml`, usually
  `~/.local/share/need-for-madness/menu.toml`.
- Windows and macOS: the platform-local application data directory selected by
  `directories::ProjectDirs`; the same directory used for campaign progress.

A missing or blank file uses defaults. Omitted fields also use defaults. If the
saved file is malformed, has unknown fields, invalid values or invalid text
encoding, the game atomically replaces it with an empty file and uses defaults.
No manual repair or confirmation is needed. Filesystem read/reset failures still
appear on the Settings page. Simulation rate belongs to race setup, so an old
saved `tick_hz` field also causes this automatic reset.

This file stores local preferences and the player nickname. It contains no paint,
browsing history, campaign progress, lobby credentials or cached content.

```toml
nickname = "Road Runner" # Optional; omitted uses an automatic player name.
navigation = "checkpoint" # "checkpoint", "opponent", or "off".

[display]
width = 1280
height = 720
fullscreen = true
hdr = true
camera_view = "chase" # "chase", "orbit", or "trackside".

[music]
enabled = true
volume = 1.0
# stage = 8 # Optional local stage soundtrack override, 1–32.
main_menu = "interface"
stage_selection = "nfm2_stages"
car_selection = "nfm2_cars"

[effects]
enabled = true
volume = 1.0
```

The main-menu Settings page edits nickname, fullscreen, HDR and music/effects volume. Changes apply immediately and save atomically,
including when the program was launched with a race config. Fullscreen is
controlled through Settings. Initial window size, camera/navigation defaults and menu
music choices can be edited in the file while the game is closed; the file is
loaded at startup. Runtime camera/navigation switches and mute hotkeys remain
session controls.

Launch files contain race/session information: track, cars, player selections,
bots, game rules, content paths and server/P2P connection details. They cannot
contain `[client.display]`, `[client.music]`, `[client.effects]` or
`client.navigation`. Presentation preferences are never sent to other players or written back into a
launch file. The nickname is shared as part of the player roster; it cannot be
overridden in launch `[player]` settings.

Simulation tick rate is a shared rule. An explicit launch `race.tick_hz` selects
that configured race's rate; dedicated rooms use the server's configured rate,
and P2P rooms agree on their room setting. Singleplayer track selection offers
Simulation +/- controls. P2P hosts use the same controls in the lobby; dedicated
rooms retain the server rate. Rates support 20–240 Hz and default to 120 Hz.
The current menu selection lasts for the session and is never saved in `menu.toml`.
Changing it cannot alter a running race.

Music and effects default to 100% (unity linear gain), without the earlier
arbitrary category reductions. Java plays effects at their authored sample
levels and streams its rendered music without a master gain reduction. Our
tracker renderer differs from Java's per-track rendering, so unity gain is not
a claim of identical measured music loudness. The two category controls remain
independent; existing saved values are respected. Opponent engine balancing
(25% before distance attenuation) and spatial collision attenuation still apply.

Per-file audio gain multiplies the corresponding local category volume. Built-in
and custom audio use the same optional sidecar schema. See [audio metadata](custom-content.md)
and the [Java music gain conversion](../assets/music/README.md).
