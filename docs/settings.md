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
appear on the Settings page. The default simulation rate is a validated local
preference; it becomes a shared race rule when a new local race or P2P room starts.

This file stores local preferences and the player nickname. It contains no paint,
browsing history, campaign progress, lobby credentials or cached content.

```toml
nickname = "Road Runner" # Optional; omitted uses an automatic player name.
keep_bluetooth_pairings = false # Windows and Linux. Keep new pairings on this device when hosting or joining.
tick_hz = 120 # Default for menu-created local races / P2P rooms, 20..240.
# ai_planning_interval_ticks = 6 # Optional: 1..240; omitted targets about 20 Hz.
navigation = "checkpoint" # "checkpoint", "opponent", or "off".

[display]
width = 1280
height = 720
fullscreen = true
render_divisor = 1 # 1 (native), 2, 3, or 4
hdr = true
msaa = "2x" # "off", "2x" (default), or "4x".
track_lighting = "full" # "full", "simplified", or "flat".
car_shadows = true # Dynamic shadows in Full, projected shadows in Simplified and Flat.
backdrop = true # Sky scenery. Show clouds, mountains and stars.
theme = "system" # "system", "light", or "dark".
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

Settings includes nickname, fullscreen, render resolution, HDR, MSAA, theme and
music/effects volume. Changes save atomically, including when the program was
launched with a race config. Resolution, HDR and MSAA apply when Settings closes. Fullscreen is
controlled through Settings. Initial window size, camera/navigation defaults and menu
music choices can be edited in the file while the game is closed; the file is
loaded at startup. Runtime camera/navigation switches and mute hotkeys remain
session controls.

Theme applies immediately. System follows the desktop preference. On Linux,
the desktop portal's “no preference” setting uses Light to match GNOME's
default appearance. If the portal is unavailable at startup, the game starts
in Dark. Light mode uses black text on light
panels, including race overlays and driver names. Indicators drawn directly
over the track keep their race colors. Modified settings are marked in the
list. Focus or hover over a setting to see its default value.

**Resolution** divides the physical width and height of the 3D scene by
the selected integer. At 3840×2160, the choices are Native, 1920×1080,
1280×720 and 960×540. Only exact divisions are offered. Windowed mode uses
the window's physical pixel size. If resizing or changing displays makes a
saved choice unavailable, the game temporarily uses Native and restores the
choice when both dimensions divide evenly again.

Each scene pixel expands into a square of identical samples before the game
draws menus, names and HUD at native resolution. The monitor mode and refresh
rate stay unchanged. The scene color, depth, MSAA and HDR tonemapping passes
use the reduced dimensions. At 1/2 they process a quarter of the pixels.
The final upscale, UI and presentation still use the full output resolution.
Simulation work is unchanged.

Track lighting applies immediately. Full shades the track per pixel.
Simplified bakes sunlight and sky fill into the stage colors and ground
texture. Flat uses the original colors without shading. All three keep fog,
road markings and car materials. In Simplified and Flat, car shadows use
soft patches that follow the ground and ramps and shrink during jumps.
Turn off Car shadows to remove them in any mode.

In Full with HDR and MSAA both off, the game uses hardware 2×2 shadow filtering
to reduce the cost of drawing roads and terrain. Car shadows remain visible
with sharper edges. Enabling either HDR or MSAA restores the Gaussian filter.

Launch files contain race/session information: track, cars, player selections,
bots, game rules, content paths and server/P2P connection details. They cannot
contain `[client.display]`, `[client.music]`, `[client.effects]` or
`client.navigation`. Presentation preferences are never sent to other players or written back into a
launch file. The nickname is shared as part of the player roster; it cannot be
overridden in launch `[player]` settings.

Simulation tick rate is a shared rule with a local default. Main Settings has a
**Default tick rate** text editor with normal cursor/selection/clipboard editing.
Saving validates a whole number from 20 to 240 Hz and persists it in `menu.toml`;
canceling leaves the saved value unchanged. There are no track-picker or lobby
rate steppers. The default is 120 Hz.

Open **AI planning interval** to choose how often the AI updates its plans.
**Auto** targets about 20 updates per second and adjusts the tick count when
the simulation rate changes. The Auto button shows the current calculation.
At 120 Hz, for example, Auto plans every 6 ticks.

For a fixed interval, type 1–240 physics ticks or use the + and − buttons.
**Save custom** previews the resulting frequency. Choosing it or pressing Enter
in the field saves the tick count, which stays fixed even if the simulation
rate changes. An interval of 1 plans synchronously on every tick. **Back**
discards edits. Choose **Use Auto** to remove the saved
`ai_planning_interval_ticks` override.

Explicit launch files retain their `race.tick_hz` (including its default when
omitted), and their `race.ai_planning_interval_ticks`. Editing either preference
in a configured session saves it for future launches without a config; it does
not replace that session's configured timing.
Without a launch file, new solo races and P2P rooms use the saved preference.
P2P joiners use the host's agreed room rate. Dedicated rooms use the server's
configured rate. Existing rooms/races and host migration retain their agreed
rate, independent of any participant's preference changes.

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
