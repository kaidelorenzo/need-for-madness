# Need for Madness — Bevy port

A Rust/Bevy single race with original car and stage loading, legacy movement,
stunts, power, collision damage, repairs, and GGRS input-only UDP rollback.
Launching without a config opens a keyboard/controller menu for single player,
normal multiplayer lobbies, and casual P2P lobbies.

The runtime is entirely Rust. Bevy owns the loop; a contained `legacy_physics`
module supplies the ported solver through ordinary Rust state and functions.
Java is used only by the development reference checks.

```sh
cargo run --locked -p nfm-game # main menu; no config file needed
cargo run --locked -p nfm-game -- examples/races/solo.toml # Offline, by yourself
cargo run --locked -p nfm-game -- examples/races/offline.toml # Offline, four different bots
```

On Windows, double-clicking a release build of `nfm-game.exe` opens the game
without a console window. Use a debug build for terminal diagnostics or
redirect release output to a file with `.\nfm-game.exe > game.log 2>&1`.

The game and server accept only an optional TOML config path, plus clap's
`--help` and `--version`. With no path, they use built-in defaults and read no
configuration files. The game opens its main menu; the server starts
with its built-in settings. An explicit config starts the selected race directly.
Copy a preset from [examples/races](examples/races/) to a
personal location, edit it, and pass its path to override settings. An explicit
missing or invalid file is an error; it does not silently fall back to defaults.
Both binaries accept the same file format: `[race]` contains simulation settings,
`[player]` chooses your car and paint, `[client]` selects offline play
or an online connection, and `[server]` configures
the authority. In server-authoritative play, the room creator chooses the race and the server
validates and runs it; in casual P2P, the host player chooses it. Joining players receive the settings
automatically after submitting their own player choices, and keep their local
display, audio, and asset-directory preferences.
Offline play and casual hosts use local race settings. Omitted settings use defaults; unknown fields are errors. Online clients
omit `client.players` because the roster comes from the server or host.
The runtime uses a typed launch plan and separate local preferences; see
[application ownership](docs/architecture.md#application-plugins).

Choose **Singleplayer** for **NFM 1 campaign**, **NFM 2 campaign**, or **Freeplay**.
Under **Multiplayer**, choose **Peer-to-peer** to host or join by address,
**Server** to connect to a separately running `nfm-server`, or **Nearby**
to discover or host local games. Use Up/Down and
Enter (D-pad and bottom face button on a controller). The address field accepts
an IP and optional port; **Connect** is enabled only for valid addresses.
Peer-to-peer defaults to port 7000; **Host** opens the lobby directly on that port.
Server connections default to port 3456. After connecting, choose **Host a room** or **Join room**. The room creator chooses
the track, bots, rules and start; every player chooses their car, paint and nickname.
New rooms are private (unlisted) by default. Every room has a key: use **Copy room key**
in the lobby to share it, then **Enter room key** in the server browser to join.
**Show in public list** controls visibility without changing that key.
The separate server runs each room's authority. The graphical game never starts a server.
See [Multiplayer](#multiplayer) for the separate server command.

Race setup follows **Track → Choose car → Start race**. The track screen never
starts a race. Back from car selection zooms out to the track preview again.
Multiplayer participants choose their car and ready up there; once everyone is
ready, the host starts from that same car screen.

Lobbies reuse the existing track preview and animated car-selection camera.
Use **Left/Right** or controller **LB/RB** to browse the previous/next track or car,
including held-key repeat. Track titles update immediately from a lightweight
content index; the preview stays blank while the selected track loads.
The category button shows the current category; activate it to cycle through
NFM 1, NFM 2, Multiplayer and Custom tracks, or NFM and Custom cars. Car selection shows six labeled rating bars. The last
track, car, paint and category choices are remembered only within the current session.
Confirming Freeplay results returns to its track picker with the player selection,
race settings and bot pool retained. Starting again draws fresh opponents and a
fresh seed; campaign wins still advance to the next stage's car picker.

Selecting a server room opens Join race / Spectate choices; full or running rooms
remain available to spectators. Entering a private room key opens the same choices.
Address entry accepts hostnames, IPv4 and IPv6: `race.example.org`,
`192.168.1.10:3456`, `::1`, or `[::1]:3456`. Omitted ports default to 3456
for dedicated servers and 7000 for P2P. Tokio resolves hostnames and tries their addresses after Connect without blocking
the menu; editing the address or going Back cancels the connection attempt.
The native text fields support mouse selection, Left/Right, Home/End,
word navigation, Shift-selection, Delete/Backspace, and standard system
copy/cut/paste shortcuts (Ctrl on Windows/Linux, Cmd on macOS).

Menu actions use buttons, with text fields for addresses and nicknames. Arrows,
D-pad or left stick move focus; Enter,
Space or the bottom face button activates; mouse clicks also work. Escape or
the right face button activates the current Back, Cancel or Leave button;
Escape quits from the main menu. Lobby buttons change bots, laps, capacity,
readiness, car and paint. Nickname and default tick-rate editing live in Settings.
New P2P rooms use the host's launch-file rate or main Settings preference.
The shared rate is displayed to all room members. The racer limit defaults to seven.
The host starts once at least two humans are ready. Track, rules and membership changes clear
readiness. Switching tracks also restores the new track's default lap count.

P2P hosting defaults to `0.0.0.0:7000` (all IPv4 interfaces). An explicit host
bind address overrides this. Other players connect to the host computer’s actual
LAN/public address, not `0.0.0.0`.

Peer-to-peer hosts need a reachable TCP/UDP port, with UDP connectivity
between every pair of players. Dedicated server mode requires reaching the server
on its directory TCP port and the room's TCP/UDP port. Sharing peer IPs does not provide automatic NAT
traversal or a relay.

Choose **Multiplayer → Nearby** to browse all supported
connection types together. Each listing shows how to connect. Choose **Join**
or **Spectate**, or select **Host a public nearby game** and pick one mode.

| Hosting mode | Platforms | How players connect |
| --- | --- | --- |
| On this network (LAN) | Windows, Linux, macOS | Discover the game on an existing network with mDNS. |
| Bluetooth | Windows, Linux, macOS | Each guest pairs with the original host, who relays race inputs and must stay connected. |
| Wi-Fi hotspot | Windows and Linux hosts. All three desktops can join. | Discover the game over Bluetooth and join the host’s temporary Wi-Fi network. |
| Wi-Fi Direct | Windows or Linux | Windows joins Windows. Linux joins Linux with the [optional Fedora helper](packaging/fedora/README.md). |
| Apple nearby | macOS | Connect through Apple Multipeer Connectivity. |

Only LAN games appear in LAN discovery. Hotspot and Wi-Fi Direct games listen
only on the address of the network they create. Entering the host’s ordinary
LAN address won’t join those games. Public rooms advertise through the selected
mode for the lifetime of the room. Ordinary **Host** rooms stay unlisted.

Direct address entry works on LANs, routed networks and VPNs. LAN discovery
requires multicast UDP 5353 and the game’s TCP/UDP ports. See
[offline wireless implementation status](docs/local-casual-networking.md) for
native build/permission requirements and transport limits.

Windows and Linux hosts can choose **Host a public nearby game → Wi-Fi hotspot**.
On Windows, leave the system Mobile Hotspot off. The game uses Wi-Fi Direct
hardware to create a temporary network. On Windows, macOS or Linux, enable
Bluetooth and Wi-Fi, open **Nearby games**, select **Wi-Fi via Bluetooth** and
choose **Join** or **Spectate**. Allow any requested network permissions. Joining
can interrupt your current Wi-Fi connection. All three desktops also offer
Bluetooth-only games. Cross-platform radio testing is still pending.

For Bluetooth joins, compare codes on both devices if prompted. Choose **Back**
if they differ. On Windows and Linux, enable **Settings → Keep Bluetooth
pairings** to keep bonds the game creates. macOS manages its own pairings.

Config-based launches remain available; existing configured headless servers use
their direct race-joining path rather than the interactive lobby protocol.

In a menu-created peer-to-peer race, the host can choose **Return group to lobby**
from the Escape menu, during or after the race. Connected players return together
with their nicknames, cars, colors and shared content retained. Readiness clears;
the host can change the track/rules and start another race after everyone readies
again. **Return to main menu** leaves the group individually. This uses the existing
connection. Disconnected clients can rejoin the lobby as described below; migrating
the host or resuming a disconnected driver in an active race is not supported.

Choose **Settings** on the main menu. Buttons adjust
fullscreen, HDR rendering, music volume and effects volume. **Default tick rate**
opens a native text field accepting 20–240 Hz, with cursor editing and clipboard
support. In **AI planning interval**, choose **Auto** or set a fixed interval
of 1–240 physics ticks by typing or using the + and − buttons. The editor
previews the resulting update rate before you save. Display/audio
changes apply immediately and stay local. Both timing defaults apply to new solo
races and P2P rooms you host without a launch file.
Dedicated rooms receive their initial rate from the server. Existing rooms retain
their agreed rules. Physics remains independent of VSync.
HDR here controls the rendering pipeline, rather than the monitor's HDR mode.

Local preferences live in the per-user `menu.toml` settings file, beside
`progress.toml`. Every launch loads it, including config-file launches. Settings
page edits save nickname, default tick rate, AI planning interval and display/audio
preferences atomically.
Advanced preferences such as window size,
initial camera/navigation modes and menu songs can be edited in that same file.
See [Settings](docs/settings.md) for the format and locations.

Launch configs describe races, players, content and connections; they cannot
contain display, audio or navigation preferences. An explicit `race.tick_hz` is a
rule for that configured session and overrides the saved default, as does
`race.ai_planning_interval_ticks`. Track selection
and lobbies display/use their race rules without tick-rate editing controls.
Supplied launch files are never rewritten. Campaign progress remains separate;
menu selections, paint and reconnect tickets remain session-only. Old
`settings.toml` and `rejoin.bin` files are ignored. Downloaded custom content
remains in the verified cache with a `hashes.toml` index per package, without
being added to the user's own catalog.

Car selection has independent Primary and Secondary paint controls. Each starts
as **Original**. Enter any `#RRGGBB` color or adjust the RGB components; the car
preview updates without replacing the stage. Each channel can be restored alone,
or **Restore original colors** clears both overrides. These choices are shared
with multiplayer peers for the current session.

WASD or arrows drive; Space is handbrake/air stunt control; M mutes/unmutes
the soundtrack; N mutes/unmutes effects. Escape opens the race menu: Resume,
Request restart, Controls, or Return to main menu (plus Return group to
lobby for hosts). Arrows, D-pad or left stick select buttons; Enter, Space,
the bottom face button or a mouse click confirms;
After the race finishes, Enter or the bottom face button returns directly to
the main menu. Escape backs out or resumes. Offline races pause simulation, countdown and sound
effects; online races continue with your driving input released. Escape cancels race
startup; Escape on the main menu quits. `V` cycles camera views;
hold `Z` / `X` to look left / right toward the rear in chase view.
Native controllers work alongside the keyboard, with hot-plug support. Any
connected controller drives the single local player using digital controls,
preserving the existing physics and network input format. Use the right bumper
to enter trick mode in the air. During airborne tricks, D-pad Up/Down replace the
bottom/right face buttons. Each face button alone is ignored during tricks;
holding both together sends Up + Down for the flying mechanic.
Ground handbraking retains normal acceleration/braking.

| Controller | Action |
| --- | --- |
| D-pad left/right | Steer; move menu focus |
| D-pad up/down | Up/Down during airborne tricks; move menu focus |
| Left stick | Move menu focus |
| Bottom face button (A/Cross) | Accelerate outside airborne trick mode; confirm in menus |
| Right face button (B/Circle) | Brake-reverse outside airborne trick mode; back in menus |
| Bottom + right face buttons | Up + Down together during tricks |
| Left face button (X/Square) | Cycle navigation while alive; cycle cars after being wasted |
| Top face button | Cycle camera view in races |
| Create/View/Select | Toggle race and network details |
| Menu/Start | Open/resume race menu |
| Right bumper (RB/R1) | Handbrake / trick mode; next track or car in menus |
| Left bumper (LB/L1) | Request restart in races; previous track or car in menus |
| Left / right trigger (LT/RT, L2/R2) | Hold to look left/right in races |
| Left / right stick click | Toggle music / effects mute in races |

The current song and mute status sit at the bottom right. The FPS counter sits
above them and can be turned off in Settings or with `display.show_fps = false`
in `menu.toml`. During a race, a low FPS warning appears even with the
counter hidden if the game runs below 80% of the display refresh rate for
three consecutive one-second windows. It clears after two windows at 90% or
better. Opening the pause menu or switching away resets the warning.
Original modules use their embedded song titles; other custom recordings use
their filenames.

Button labels and controls hints follow the last-used input: keyboard/mouse or
controller. Xbox, PlayStation, and Nintendo controllers use their own glyphs,
including Nintendo's physical face-button arrangement. Unknown controllers get
neutral button names. Idle stick drift does not switch hints, and disconnecting
the active controller restores keyboard hints. Both devices remain available.
The mouse cursor hides during keyboard/controller navigation and while racing.
Move or click the mouse to reveal it in menus, including the pause menu; small
mouse movements accumulate past a jitter threshold. The cursor is never grabbed.

Input hints use named actions shared with hardware sampling, `bevy_action_map`
for controller-brand resolution and fallback labels, and bundled Kenney Input
Prompts 1.4 vector fonts (CC0). Bevy renders the symbols as ordinary text with
font fallback, so they follow system scaling and need no external asset folder.
Artwork follows Xbox Series, DualSense, and Switch conventions. Physical keyboard
labels use the library's US-layout fallback names; automatic keyboard-layout
translation and user rebinding are not implemented.

The game requires a graphical session and a driver for the platform's graphics backend.
The race HUD shows power, damage, and full-power duration bars, navigation,
position and lap. The top-center navigation arrow is filled and perspective
projected, with a receding head for targets ahead and a near-facing head for
targets behind. Gold follows race guidance; blue targets another car.
Cleared checkpoints show a brief “Checkpoint!” announcement
(except the race finish). Landed stunts show their trick names, and brief
announcements identify wasted opponents, using “You wasted {name}!” for your
credited collisions. A shared recent-contact window follows Java’s attribution
rule; repairs clear the credit. Below 45 power, a grounded car receives
a reminder to perform a stunt. A small aerial-control label shows “Airborne”
when airborne trick entry is available, and “Recovery” when a recovery bounce
is high enough and the held directions are not release-latched. It indicates
input permission, not guaranteed rotation; passive wheel motion can oppose
recovery controls in Java too. See [recovery controls](docs/recovery-controls.md). Active trick mode
has no extra status label. It stays hidden on the ground
and while trick entry is latched awaiting button release. FPS remains visible, with a **WASTED x / opponents**
counter below it (confirmed results online). Music and effects on/off status
appears below the soundtrack title; paused music is labeled separately. The count excludes your own car and
remains tied to your opponents while spectating; a spectator-only client counts
all cars. Solo races hide the counter. Race results and final standings appear
when appropriate. F3 (controller Create/View/Select button) toggles speed, checkpoint
progress, restart votes, network information and camera mode. Online
race details show server RTT or per-peer RTT in casual mode, plus dropped input
ticks. Amber notices stack at the lower right above the counter and audio
status, even when the details overlay is closed. **Simulation falling behind**
appears when at least 100 ms of physics ticks remain queued for half a second.
**High latency** appears when a server or peer round trip stays at or above
150 ms for three seconds. Both clear after two seconds of recovery.
The **Inputs dropped** notice takes priority over high latency
when the server rejects new local inputs.
It remains visible for three seconds after the latest rejection, with a shortcut
to network details. It stays hidden for offline races, casual P2P, and spectators.
This cumulative connection total counts server-rejected local proposals
(late or conflicting) and persists across race restarts. The counter is hidden
in casual mode, which waits for inputs. It does not count dropped UDP packets or render
frames. RTT measurements initially
read `measuring…`; a stalled prediction window shows `Waiting for network inputs…`.
The details also include confirmation lag, rollback count, and replayed ticks. RTT measures a
network round trip; confirmation lag measures how far predicted simulation leads
confirmed inputs, so the two values have different meanings.
An emissive world-space guide marks the local player's next required checkpoint
and follows authoritative progress without becoming simulation state.
Lighting uses an HDR intermediate render target, Tony McMapface tone mapping,
fixed outdoor exposure, and sky-tinted ambient fill. Output is tone mapped for standard displays;
the pinned Bevy version does not support native HDR monitor output.
The menu browses all 32 original tracks and 16 cars using buttons with keyboard,
mouse and controller navigation. **Left/Right** or the controller bumpers switch tracks
and cars; holding repeats after 350 ms, then every 100 ms. Rapid taps are counted
even within one rendered frame. Track titles update immediately, while the old
track disappears against the sky color until the new preview is ready. Asset
parsing and expensive preview geometry preparation run in background tasks; only
the latest requested preview is installed, with at most one geometry task running.
Track previews and race startup allow 30 seconds without graphics preparation
progress. During startup the menu preview prepares graphics pipelines for the
selected settings, including car shadows, the navigation arrow and dust.
Changing graphics settings or encountering new materials can trigger more work.
Loading hints show how many pipelines are still pending. More can enter the
queue as the scene loads. Each increase in the number of completed pipelines
restarts that timer, so a first launch with uncached shaders can take longer.

Choose a track, then continue to car selection. The camera circles a fixed point
so switching cars keeps the view steady. Start the race from the car screen;
**Escape** activates Back. Nickname, Settings and Controls live on the main menu;
Controls are also available from the race pause menu. Each car's paint choices
are remembered separately for this session, with no preference save file.

In multiplayer, the lobby preview shows the players' selected cars and colors in
shared roster order at their starting positions. Joining appends a player to that
order; choosing a different car or paint does not change their slot. The launch
preview uses the same grid as the race. Single-player starting finalizes and
displays the full lineup while descending to the driving camera before countdown.
Track selection includes stage-specific racing and wasting advice adapted from
Java. The menu keeps its background cover over the track until the renderer is
ready to draw the complete preview. Walls, backdrops, and decorative scenery
remain visible throughout the camera descent. Previews follow system scaling and
the minimum-window size policy without advancing physics. Car assets are
prefetched while browsing.

Clouds and mountains use the original generated polygon scenery with distant
parallax through the existing Bevy camera; see [scenery rendering](docs/scenery.md)
for stage parameters and fidelity boundaries.

Single-player menu races use one human and six randomly selected, distinct AI
cars with their original colors. The no-config menu defaults to 120 Hz until
changed on track selection. Config-file launches use their explicit `race.tick_hz`.
Menu races use a random mix of advanced racers and aggressive wasters when
`race.ai` is omitted.
Track roles and car preferences determine the mix. Explicit profiles override
that choice. Both roles share repair seeking, full-throttle
driving, bend anticipation, traffic planning,
ordinary steering with slip countersteering, wide-corner route recovery, bank-aware
landing control, and chained stunts when
power is below 98 or its protection reserve has less than two seconds remaining.
Tricks require enough estimated flight time to finish and prepare for landing.
Wasters pursue nearby opponents, then return to racing between attacks or when
no suitable target is available. Traffic only dodges impending oncoming collisions;
ordinary contact keeps full throttle. The host finalizes roles before distributing the race configuration. The lineup persists on
race restart. Dedicated
[solo](examples/races/solo.toml) and [AI race](examples/races/offline.toml) configs also run locally;
no server is needed. Offline play supports one local player using keyboard and/or controller.

AI profiles compose route following, corner braking, traffic/wall avoidance,
repair seeking, pursuit/interception/blocking, recovery,
and planned stunts with terrain-aware landing and airborne route correction.
Stable flights can combine Up/Down trick inputs for lift and forward movement.
Shared read-only observations expose route gaps, support geometry and handling
for extending policies. Use `preset = "racer"` or
`preset = "aggressive"` in a `[[race.ai]]` table for the advanced skills; the latter
prioritizes attacking opponents while retaining the same driving and stunt
controllers. Profiles can differ per bot; see
[AI configuration and extension](docs/ai.md). Try
[the challenge setup](examples/races/challenge.toml) for a faster racer, interceptor
and player-focused blocker. AI uses ordinary inputs; the physics port is unchanged.
`preset = "hunter"` and `preset = "ambusher"` add opportunity-based pursuit and
approach/wait/intercept tactics; try [the hunters setup](examples/races/hunters.toml).
Track sidecars assign roles independently of car models and share ambush spots.
`preset = "focused_racer"` prioritizes racing, power and clean landings.
Aggressive drivers favor reachable, heavily damaged opponents. Ambushers
choose their next trap around the leading rival, whether human or bot.

## Content and selection

Single-player now offers NFM1 and NFM2 campaigns with separate saves, stage/car
unlocks and original boss/rival placements, plus unrestricted freeplay. The
**Reset campaign progress** button resets that campaign after confirmation. In
freeplay, **Race preset** cycles random lineups and campaign presets, allowing any boss
race without progress. Random Freeplay also has an **Opponent cars** screen
for toggling the bot model pool, including installed custom cars. An empty pool
starts a solo race. Car selection shows six handling-derived ratings.
Both built-in campaigns and custom campaigns use TOML manifests and per-stage
files for tracks, cars, unlocks, music, messages and AI. Install custom packs in
`content/campaigns/`; see [campaign authoring](docs/campaigns.md#creating-a-campaign)
and the [example pack](examples/content/campaigns/weekend).

Custom tracks and cars are discoverable in the menu and shared with joining
clients through lobby setup, including guest-owned cars. Every custom track
requires a neighboring `.toml` file selecting its music (`music = 1` through `32`,
or a custom file such as `music = "music/my-song.ogg"`);
bundled tracks use the same metadata format in `assets/stages/`. See
[custom content and transfer limits](docs/custom-content.md).

The repository bundles all 16 original car models, 68 reusable stage-object
models, 32 original stages, and an example custom car, attributed in [NOTICE.md](NOTICE.md).
Content is embedded in the binaries; installed games do not depend on the working
directory. Set `race.assets` for an override tree with `models/` and
`stages/`, or use custom stage/car paths. Missing bundled files fall back to the
embedded library. Race file paths are relative to the
config file, including when launched from another directory. Player car keys
are relative to the local asset root, as described below.

```toml
[race]
stage = "8" # Original number, custom stage path, or "practice".
cars = ["formula7", "king"] # One repeats, or list every human then AI car.
bots = 1 # Added after human slots; explicit configs default to zero.
seed = 42
tick_hz = 60 # 20..240
laps = 2 # 1..15; omit for the stage default.
repairs = "unlimited" # Or an integer 0..255.

[client]
players = 1 # Offline has one local player; use bots for opponents.
```

Built-in names: `2000tornados`, `formula7`, `canyenaro`, `lescrab`, `nimi`,
`maxrevenge`, `leadoxide`, `koolkat`, `drifter`, `policecops`, `mustang`, `king`,
`audir8`, `masheen`, `radicalone`, `drmonster`.

Car geometry, wheel placement, semantic `1stColor`/`2ndColor` paint channels,
and rim styling come from RAD. Cars keep their original colors unless configured
otherwise. Paint overrides replace only those channels, preserving glass, rims,
and fixed detail colors. The renderer uses the rim declaration
to build modern tire, spoke, hub, and cap assemblies, and separates opaque,
transparent glass, front-light, and rear-light surfaces into modern materials.
Light surfaces use distinct HDR emissive colors. Handling is separate data from
`CarDefine.java`; custom cars use the original `stat()` and `physics()`
conversion. Stages resolve placed object models and their collision volumes,
route markers, checkpoint heights, repair rings, seeded piles, boundaries, and
starting grids. Invalid content fails before simulation starts.

Choose your own car and paint in `[player]` (offline, authoritative, and casual
P2P all use the same choices):

```toml
[player]
car = "king"

[player.paint]
primary = [40, 100, 240]
secondary = [240, 80, 40]
```

Set the nickname in Settings or the top-level `nickname` field of `menu.toml`.
Nicknames are 1–24 characters, without surrounding whitespace or control
characters. Missing nicknames become “Player N”; bots get distinct “Bot N” names.
Duplicate nicknames receive stable player-number suffixes in the HUD. Car keys
are built-in names or portable relative paths under each machine’s `race.assets`
root; custom assets must be installed on every participant’s machine. Selections
are fixed for the session and retained across restarts.

The server or casual host collects all human choices before publishing one final
roster. The host still owns track/rules and bot selections. Unspecified car or
paint choices use the corresponding host defaults from `[race]`. An explicit
`[player.paint]` replaces that player’s scheme; omitted channels keep the car’s
authored color.

`race.paint` configures bot paint and defaults for unspecified human choices. Colors are sRGB triples of integers
from 0 to 255. Omitted channels retain each car's original color. Supply one
scheme to repeat across all cars, or one per roster slot (humans first, then bots):

```toml
[race]
cars = ["2000tornados", "king", "nimi"]
bots = 2
paint = [
    { primary = [237, 86, 75], secondary = [255, 205, 86] },
    { primary = [76, 190, 119] },
    {}, # Both original colors.
]
```

All participants receive the finalized nicknames, cars and paint with the shared
race settings. Joiners' local `[race]` selections are ignored; their `[player]`
choices are submitted to the host. Names and resolved colors participate in the
pre-race content hash. Display and audio settings stay local. Paint stays outside
physics and rollback snapshots; damage wear and repairs retain the selected scheme.

Simulation rate is independent of display refresh. Any configured rate from 20
through 240 Hz, including non-multiples such as 59 or 144 Hz, runs at normal game
speed. Motion, acceleration, gravity, grip, steering and air control use elapsed
simulation time; collision responses remain complete discrete events, while
authored random probabilities are adjusted to the configured tick duration.
GGRS predicts about 500 ms ahead (8–120 frames, scaled by rate). The server
finalizes accepted or synthetic controls after a configurable acceptance window
(default 150 ms), so a missing player does not stall everyone. Clients and the
server must select the same rate.

The game holds cars and AI on the grid for a three-second local start sequence,
then displays and voices `GO!` while simulation begins. Network races wait until
the rollback session is running before starting that countdown.

A winner or draw disables human and AI driving controls while physics continues,
letting cars coast and settle naturally under neutral input. Engine/surface loops
stop while the result remains visible. Online races disable driving only after the
result is confirmed (and server-verified in authoritative mode); network delivery
continues so all clients can finish reconciling. The end screen
shows the confirmed final standings, including human nicknames and finish/waste
status. Unique bot models use their car name; bots sharing a model keep their
distinct labels. The standings grow to show the complete roster. Human opponents have fading
nameplates with paint-color accents; bots only show them when another bot uses
the same car model. Navigation, spectating and winner messages use the
same shared names. After your car
is confirmed wasted, the camera stays with your car. **Tab** then cycles through
all cars in player-slot order, including wrecks and back to your own. The selected
car stays selected as standings change. Each wreck and restart resets to your
car; spectating has no config setting. Escape and fullscreen remain available.

Starting a new race from the menu chooses a fresh seed, including campaigns
and multiplayer lobbies. The host distributes the agreed seed to every peer.
Launching a config directly keeps its configured seed for reproducible runs.

Press `R` to request a restart during a race or after its result. Offline play
restarts immediately; online, **every human player must agree** using R or
Request restart in the race menu. Bots do not vote. F3 details show how many have
agreed while the current race continues. Votes remain active until the restart. Agreement restores the original grid, cars,
power, damage, repairs, AI and random seed, then runs a fresh three-second
countdown. Connections, player slots, track, car selection, and paint stay the
same. Old votes cannot restart the next race.

Wasted cars fall behind surviving cars in the placings. Among wasted cars, those
eliminated later place higher. Same-tick finishes and eliminations use a seeded
random draw to break ties, including choosing a winner when the last cars are
wasted together. Every client and rollback replay reproduces the same draw.

Race snapshots also drive disposable modern effects: impact sparks and debris,
wheel dust/tire smoke, scraping sparks, cyan repair flashes and destruction
flashes followed by fire and smoke. Night stages have twinkling stars; stage 26
has its pulsing sky. See the [Java visual-effects baseline](docs/visual-effects.md).
Car body panels also retain their [authored polygon borders](docs/car-outlines.md)
in previews and races, with DPI-aware antialiasing and no triangle diagonals.
Their directions are deterministically seeded presentation data and never consume
simulation RNG or enter rollback state. Authored repair stations carry continuous
emissive rings and visual-only lightning; their time-based rotation retains the
original ring speed without coupling the animation to simulation ticks.

Snapshot damage also drives progressive paint wear. The renderer combines the
authoritative deformed geometry with local darkening and desaturation while
leaving working lamp surfaces readable. Ordinary wear uses net panel deformation
as an approximation of Java's accumulated per-panel damage history. Wasted cars
use Java's settled burnt palette, including panels that were not deformed;
their emissive lamps and dynamic light beams turn off. Repairs/restarts restore
geometry, selected paint and working lamps. Pending background mesh work cannot
restore an obsolete wreck appearance after that transition. The burnt palette
is applied on destruction; Java's frame-by-frame destruction animation is not
reproduced. These effects are presentation-only and do not alter collision or
damage calculations.

Original stage color snapping, ground texture palette, mountain seed, fog,
visibility distance, density, and cloud settings are decoded as immutable
environment metadata. A small provenance-linked compatibility module preserves
the original Java RNG, ground-color math, and mountain silhouettes. Bevy turns
that output into vertex-colored terrain, a modern 3D horizon, distance fog, and
a camera-following cloud layer suitable for the large original courses.

The original racing loop's nominal cadence (11 updates per 530 ms) defines the
Java solver's authored time units. Server and client fixed clocks default to
120 Hz and adapt those units by elapsed time. Higher-rate handling is experimental: normal
driving is covered by equal-time tests, but jump-heavy recordings can follow
different trajectories and miss checkpoints that the 30 Hz recording
passes. Rendering interpolates the car and the original movement-heading camera
between simulation states; it adds no independent chase lag.

## Desktop platforms

Initial targets are **Windows**, **Linux Wayland**, and **macOS**. Bevy/winit
provides native windowing, input, fullscreen, and display scaling; rendering uses
wgpu's native backends (Direct3D 12, Vulkan, and Metal). Linux windowing uses
native Wayland; an X11-only session is not supported. Web/mobile targets are not
currently configured.

Windows defaults to Direct3D 12. Cargo temporarily pins wgpu to the
[official v30 fix](https://github.com/gfx-rs/wgpu/pull/10985) for a Vulkan startup crash on
Intel graphics. To test Vulkan, set `$env:WGPU_BACKEND = "vulkan"` in PowerShell
before launching the game. To select Direct3D 12 explicitly on older builds
that crash during Vulkan startup, use the following commands.

```powershell
$env:WGPU_BACKEND = "dx12"
cargo run --release --locked -p nfm-game
```

The x64 MSVC build uses the Bevy `statically-linked-dxc` feature. Players need
no separate shader compiler installation. Developers building from source need
the C++ ATL component for your x64/x86 MSVC toolset in Visual Studio Installer
for `atls.lib`. Cargo downloads the prebuilt static DXC library during
the build. The [Windows SDK](https://github.com/microsoft/DirectXShaderCompiler/wiki/Releases)
also ships `dxc.exe` and `dxcompiler.dll`. These are separate from the static
library. Choosing a different compiler at runtime still requires ATL to link
this build.

For DX12 performance comparisons in a development build, set
`$env:WGPU_DEBUG = "0"` to allow shader optimization while retaining validation.
Use `WGPU_DX12_COMPILER=StaticDxc` for the bundled compiler, `Dxc` for a
discoverable `dxcompiler.dll`, or `Fxc` for the legacy compiler. Keep the
compiler and debug settings constant when comparing scene changes.

Ground and roads use the standard material shader, including during race previews.

See the [Intel UHD 620 measurements](docs/measurements/windows-dx12-uhd620.md)
for frame timings and the Vulkan descriptor pool crash investigation.

On Debian/Ubuntu, building needs `libasound2-dev libwayland-dev libxkbcommon-dev libudev-dev`
and a suitable graphics driver. Windows/macOS use their native platform libraries.
The test suite and application can be built locally on each target. Automated CI
workflows are currently disabled. Interactive Windows/macOS display, audio, and
monitor switching still need native verification.

## Display sizes

The resizable window defaults to **1280×720 logical pixels**, with no aspect-ratio
lock or letterboxing. The perspective camera adapts to the current window size.
A single persistent 3D camera renders the menu, race, and UI, sharing the final
output pass. It survives track changes and race startup. In undersized windows,
its render layers hide world geometry while its UI pass shows the size warning.
**Settings → Resolution** defaults to Native. Choose 1/2, 1/3 or 1/4 to
reduce the width and height of the 3D scene on Windows, Linux and macOS.
The menu shows the resulting pixel dimensions and skips choices that do
not divide both physical dimensions evenly. Resizing to an incompatible
size temporarily restores Native. The HUD and menus retain their full
resolution. This works in both windowed and fullscreen modes.

The scene defaults to 2x MSAA. Settings supports Off,
2x and 4x MSAA; Off can reduce rendering bandwidth on high-resolution displays.
Floating-point HDR
lighting with Tony McMapface tonemapping is enabled by default; set
`display.hdr = false` in `menu.toml` to use the faster LDR target while retaining PBR,
shadows, fog, MSAA, and the same tone mapping (applied in material shaders instead of a separate
HDR postprocess pass). This controls the internal render target independently
of whether the monitor supports HDR output.
Wheel geometry and car materials are shared across cars and previews; lamp
emission follows the stage's night flag.
Each wheel uses a tire mesh and a combined cap/spoke mesh; enclosed hub geometry
is omitted. A shared tread texture wraps around the tires, with plain rubber on
the sidewalls. Body meshes remain per car so damage and repair stay independent.
Wheel spin follows each solver wheel's velocity along its steered rolling
direction, divided by tire radius, with interpolation between simulation ticks.
Airborne or overturned wheels retain their last spin rate. This is visual only;
the physics does not model tire RPM or throttle-driven wheelspin.
Opaque static track geometry is baked into 64-meter material chunks, reducing
render-item preparation while retaining useful frustum culling. Transparent and
animated surfaces stay separate for correct sorting and visibility changes.
Only cars submit useful directional-shadow caster draws. Static track geometry,
synthetic ground, effects, and the distant mountain backdrop still receive
lighting and shadows without being redrawn into the two nearby car-shadow
cascades.
The client uses strict FIFO presentation for tear-free VSync and swapchain
backpressure, avoiding work on frames that the display cannot show.
HUD components are updated only when their displayed values change, avoiding
unnecessary text layout and visibility updates.
A persistent bottom-right counter shows smoothed render FPS and frame time in
milliseconds, refreshed ten times per second in the menu and during races.
The soundtrack and audio status appear directly below it.
Rendering uses FIFO VSync with Bevy/wgpu's maximum frame latency
of two, allowing CPU and GPU work to overlap. Physics retains its
independently configured tick rate. FreeSync/variable refresh depends on monitor,
driver, and desktop support and settings.
Settings shows resolution, HDR and MSAA selections immediately and applies the
final choices on Back. Keeping HDR and MSAA at their original values closes
Settings without rebuilding the scene targets. On Linux, a loading cover
keeps drawing while the game prepares replacement targets on a worker.
The menu or race returns once the new view has rendered behind the cover.
Menus and race overlays follow the desktop color scheme by default.
Choose System, Light or Dark under Theme. Modified settings are marked in the
list, and the focused setting shows its default value.
For an initial 2× or 4× HDR view on Linux, the renderer reserves the other
sample count's attachments at startup, up to the measured 2880×1920 pixel
budget. At that resolution, starting at 2× uses about 256 MiB more graphics
memory. Changing HDR, leaving the 2×/4× pair, or resizing releases the
reservation for that session.
On Linux, the first presentation waits for the initial preview meshes to upload.
The Settings page controls fullscreen on the current monitor and saves the
preference in `menu.toml`.
Windows and Wayland use borderless fullscreen at the desktop resolution
and refresh rate. On Windows, Alt+Tab switches apps during menus, lobbies
and races. Select your preferred refresh rate in Windows display settings.
Other supported platforms request exclusive fullscreen at native resolution
and the highest advertised refresh rate. Initial fullscreen uses the primary
monitor. Windows renders the first fullscreen frame before showing the window.
Display preferences go in `menu.toml`, not in a race launch config:

```toml
[display]
width = 1280
height = 720
fullscreen = true
render_divisor = 1 # 1 (native), 2, 3, or 4
hdr = true # Set false for the faster LDR target.
show_fps = true
camera_view = "chase" # "chase", "orbit", or "trackside"; V cycles at runtime.
```

Below **960×540 logical pixels**, only a “Window too small” message appears;
the 3D scene and race HUD are hidden. Resize to restore the game view.
The simulation and networking continue while this message is visible. The HUD
wraps within the available width. Window dimensions are not clamped, so even a
small initial window can display the message.

Bevy/winit reads the operating system's display scale factor, including changes
when moving between monitors. UI pixels are logical pixels: at 200% scaling,
960×540 logical pixels require 1920×1080 physical pixels. There is no forced
scale override or second application zoom multiplier. Larger resolutions and
arbitrary aspect ratios depend on the display/GPU and rendering cost. VSync
targets the display refresh rate; `race.tick_hz` remains independent.
The renderer retains Bevy/wgpu's default maximum frame latency of two so CPU and
GPU work can overlap. Projected HUD elements update
after the camera's new dimensions and before UI layout in the same frame.

To investigate fullscreen or resize delays on a particular desktop, enable
window/camera timing and render-surface logs:

```sh
RUST_LOG=info,nfm_game::display=debug,bevy_render::view::window=debug cargo run --release -p nfm-game -- examples/races/offline.toml
```

The logs distinguish the mode request, native resize, native/effective scale-factor
changes, updated camera dimensions/FOV, and render-surface reconfiguration.
The frame time reported at resize is the
previous frame's interval, not a measurement of GPU presentation or compositor
animation. Visual confirmation on the affected desktop is still needed.

Enable the CPU and GPU timing targets to see where slow frames spend time.
Either target can also run on its own.

```sh
RUST_LOG=warn,nfm_game::display::performance::cpu=debug,nfm_game::display::performance::gpu=debug \
  cargo run --release -p nfm-game
```

The laptop regression replay records the graphics adapter, physical window size,
display scale and reported refresh rate. It uses isolated preferences
and exercises live MSAA and HDR changes, race launch, driving, pause,
resume, and return to the menu. Keep the game focused and run one replay
at a time.

```sh
cargo build --locked --release -p nfm-game --features performance-replay
python3 tools/laptop_performance.py --output target/laptop-baseline
python3 tools/laptop_performance.py --output target/laptop-check \
  --baseline target/laptop-baseline/report.json
```

The [recorded laptop baseline](docs/measurements/laptop-120hz-baseline.json)
used a Radeon 780M at 2880×1920, 120 Hz and 100% scale on AC power.
Use a matching adapter and display configuration for baseline comparisons.

The two commands reuse a shader cache in the output parent directory.
Use `--cold` for separate cold-cache comparisons and `--stage 26` for a
focused replay. The report includes CPU work, render readiness, surface
waits, GPU time, and idle pause work. GPU samples are associated with
phases by collection time. The timing budget is one refresh interval. A short
phase may have too few samples for p99.9 to differ from its peak.
The comparison flags p99.9 increases over budget, as well as increases in
paused update rate, main-thread work, or the pause action timings.
Paused GPU time remains in the report for inspection because it varies
with GPU clock speed.

Search for `slow app frame` and `slow render frame`. The frame ID connects
each main-world sample to its extracted render frame. Main and render
schedules can overlap. The render record includes three measurements.

- `readiness_ms` estimates preparation and command recording plus the time
  to finish and submit the command buffers. The estimate subtracts surface
  preparation, including any work that overlapped it.
- `surface_ms` includes acquisition of an available swapchain image.
- `after_graph_ms` includes finalization, readbacks, and the present call.
  Display delivery time requires compositor presentation feedback.

`GPU frame timing` reports p95, p99, the maximum, and the number of sampled
render-graph durations above the working target and refresh interval.
At 120 Hz those thresholds are 7.00 ms and 8.33 ms. The busiest passes come
from the same GPU sample as the maximum. Set the GPU target to `trace` to
see individual samples that exceeded the refresh interval. Timestamp
queries require GPU support and add some profiling cost.

The 3D view fills the window and follows the operating system's scaling setting,
with a softer response than the UI. Effective optical zoom is
**√system scale**: at 200% scaling, the camera makes
objects about 1.41 times as large at the same physical viewport size.
Zoom narrows the field of view while preserving the camera pose.
The default vertical field of view is 75 degrees at 100% scaling and about
57 degrees at 200% scaling. There is no separate zoom preference: OS scaling
expresses the user's preferred content size for their screen, pixel density and
viewing setup. The game follows that preference for gameplay as well as UI.
Changes in system scale, including
moving between monitors, update the projection before camera calculations and
UI layout in the same frame. Window aspect ratio and pixel resolution still
control viewport framing independently. This policy applies to every camera
view and affects neither physics nor network state.

## Camera views

`V` cycles **Chase → Orbit → Trackside → Chase**, following the Java game's three
race views. Hold **Z** to look left as the chase camera swings toward the rear,
or **X** to look right. Releasing the key returns forward; holding
both cancels the look request. Look controls apply to chase view.

Chase retains the movement-heading response and framing. Orbit circles the car
with gently varying height. Trackside watches from a fixed point ahead of the
car, then cuts to a new point when the car moves more than 60 metres away.
Mode changes blend over 0.3 seconds; changing the viewed player or restarting
snaps to the new subject so the camera does not fly across the track. These
controls remain available after finishing and while spectating.

Camera input, mode, interpolation, orbit motion and impact shake are local
presentation and use render elapsed time. They do not enter input packets,
physics or rollback snapshots. Navigation, nameplates and spatial audio use the
active race camera in all three views. `display.camera_view` in `menu.toml` selects the
initial view; changes made with V persist across restarts for that process.

The implementation takes functional guidance from Java
[`GameSparker` controls](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L3585)
and [`Medium` camera methods](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L270).
It uses continuous smoothing and a bounded orbit height instead of Java's frame
counters, and a fixed trackside height instead of random camera placement.

Dust, tyre smoke, wreck smoke and flashes use shared procedural meshes with
soft edges. Wheel effects carry some of the car's momentum, sparks stretch
along their flight paths, and body fragments tumble away from the impact.

## Audio

The play-type screen loops the multiplayer main-menu theme (`interface`). Track selection
and lobbies use the NFM2 stage theme (`red dream`); car selection uses the
NFM2 car theme. Nickname entry
keeps the parent screen’s theme, and browsing cars or tracks does not restart it.
Screen changes switch music on the button press, before the camera animation.
Menu songs preload in the background; if one is still loading, the previous
song stops immediately.
The selected stage song preloads while browsing and starts as soon as
you press Enter to race, during the camera descent before the countdown. If it
is still decoding, the menu theme stops immediately while the track finishes
loading. Songs never overlap and mute is preserved. Press M to mute either.
The matching original stage soundtrack plays automatically and loops independently
of simulation and rollback. All 32 original MOD files are embedded unchanged;
no reference checkout or external music downloads are needed at runtime.
Practice and custom stages default to stage 1's music. `menu.toml` can override it:

```toml
[music]
enabled = true
volume = 1.0 # Linear gain, 0..1.
# stage = 8 # Original soundtrack override, 1..32.
```

The same `menu.toml` settings file selects music for each menu screen, for all
launches:

```toml
[music]
main_menu = "interface"
stage_selection = "nfm2_stages"
car_selection = "nfm2_cars"
```

Each screen accepts any of `nfm2_menu`, `nfm2_stages`, `nfm2_cars`,
`nfm1_stages`, `nfm1_cars`, or `interface` (the multiplayer theme).
Omitted selections use the defaults above. These are local preferences, independent of the
host's multiplayer settings. Launch without a config to open the main menu.

Music is decoded by `xmrs`/`xmrsplayer` and played through Rodio. It uses
native tracker timing and stereo mixing rather than reproducing Java's custom
mono mixer and per-stage pitch/tempo/gain tuning. Decoding runs in the background;
a music load failure or unavailable audio device does not prevent racing.

On Windows, the game follows the default audio output. If the device disappears,
the game retries once a second until an output is available. Music resumes near
the previous playback position, and engine loops follow the current race state.
Missed impacts and countdown cues are skipped. Mute and pause settings persist.

The local car uses the original WAV effects for engine/rev banks,
air and skid loops, plus impact, checkpoint, repair, power-up, and destruction
sounds. Engine banks follow the original built-in car mapping; custom cars use
bank 0. This is a new presentation controller, not a port of Java's audio logic.
Local feedback stays centered. Nearby opponents have positional engine loops and
collision sounds, with stereo panning and distance attenuation relative to the
chase camera. Opponent engines follow predicted state in real time; collision
sounds use confirmed state so rollback does not repeat them. This spatial mix is
a modern addition: the Java engine controller plays the viewed car's engine.

```toml
[effects]
enabled = true
volume = 1.0 # Linear gain, 0..1; independent of music.
```

`N` mutes effects; `M` mutes music. Continuous sounds play in real time and follow predicted state each display frame.
Network event sounds wait for confirmed saved simulation boundaries and are never
replayed by rollback. GGRS retains bounded history, so a long stall can skip brief
intermediate events; checkpoints and repairs are detected from accumulated state.
One-shot voices are capped at eight. Original voice samples accompany the
three-second countdown, which waits for network synchronization in online modes.

Linux builds need ALSA development files (`libasound2-dev` on Debian/Ubuntu).
Install these with your distribution’s package manager before building.

## Multiplayer

Run a persistent server, then connect each graphical client:

```sh
cargo run --locked -p nfm-server -- examples/races/multiplayer.toml
cargo run --locked -p nfm-game -- examples/races/client.toml
```

Clients can also use **Multiplayer → Server**, enter the IP/port, and press Connect.
The server's room browser offers **Host a room**, public rooms, and **Enter room key**.
Room creation defaults to unlisted; the creator can toggle **Show in public list**
before creation or in the lobby. Every room retains a random 128-bit key for its
lifetime, whether listed or unlisted. Use **Copy room key** to invite someone;
key fields support Ctrl+V (Cmd+V on macOS). Keys work only on the server they belong to.
Private rooms are omitted from discovery and require the key to join.
Choose **Spectate room** from the public list or key screen to watch before a race
or join one already running. Spectators occupy no driver slot, never ready up,
and cannot control the race. Tab / controller Select cycles cars. They receive
read-only authoritative presentation updates and return with the room after a race.
For casual P2P, choose **Spectate** beside Join/Host and enter the host's address.
The host shares confirmed presentation state; spectators never join the input mesh.

Each room has its own roster, settings, readiness, content agreement and authority; multiple rooms
can race independently. The room creator chooses the track and race rules, then
starts when everyone is ready. **Racer limit** caps the combined
human and bot roster at two to seven. Humans take slots first. **Fill with bots**
is on by default and fills vacant slots up to that limit. Spectators have a
separate limit.
Dedicated rooms use the server’s
configured `[race].tick_hz`; room owners cannot change it. Server rooms can also start
with one human and bots. Other players choose their car, paint and nickname.
The creator can return their group to the room to select another race. Leaving an
open room transfers ownership to another participant; a creator disconnect during
a race returns the remaining group to its room. Empty rooms release their sockets
and authority. The server keeps running when players leave.

The main menu has no Rejoin action. A disconnected lobby offers **Retry rejoin**
when recovery needs another attempt. The reconnect ticket stays in memory for
this process only. Restarting the application forgets it. The host reserves a
disconnected player's slot for two minutes after detecting the disconnect.
Rejoining restores identity, nickname, car and paint, with readiness reset.
Empty waiting rooms remain available while these reservations are valid.
Deliberately leaving a lobby releases the reservation and clears the ticket.
Invalid credentials, an expired reservation or a closed host are reported as errors.
Drivers can rejoin before a race or after the group returns to its lobby. Casual
rooms recover from listener crashes and migrate during a race when a majority of
the committed drivers survives; a two-player room needs both votes. Graceful
departure contributes the leaving host’s vote. Surviving simulations continue with
fixed player slots and neutral inputs for departed cars. Spectators follow the new
host and can rejoin during a race. Live driver resumption and unexpected
dedicated-server crash failover are not supported. See [network recovery](docs/networking.md).

Multiple server instances can share an in-memory regional room directory. Listed
rooms and invitation keys work across the region; clients connect directly to the
room's hosting instance. Regional servers drain on SIGTERM, moving waiting rooms
and allowing active races to finish before transferring their rooms. See
[regional setup and rolling maintenance](docs/regions.md) for configuration,
network requirements and the shutdown procedure.

`[race]` supplies initial room defaults. `[server]` sets `bind`, default room
`capacity` (2–7, default 7), input routing and the acceptance window. `server.players` has
been removed: capacity is a maximum, and actual readiness determines each roster.
Set `[race].tick_hz` in the server config to fix the simulation rate for every
room (20–240 Hz). Clients use the advertised rate regardless of local settings.
Without a config, the dedicated server listens on `0.0.0.0:3456`, accepting LAN
connections. Set `[server] bind = "127.0.0.1:3456"` to restrict it to the same
computer, or provide another explicit bind address. HTTP endpoints remain
disabled unless `http_bind` is configured.

The directory uses TCP on the configured port (3456 by default). Each room uses
one of the next 64 ports for TCP control and UDP gameplay; open those ports for
Internet hosting (3457–3520 for the default server port). Binding to port zero in
Rust tests allocates room ports dynamically.

Networking uses Tokio with futures-based transport helpers and synchronous protocol
and simulation code. Optional `[server] http_bind = "127.0.0.1:9090"` enables Axum
`GET /healthz` (live) and `GET /readyz` (503 while draining). HTTP is separate from
the game ports. See [runtime architecture](docs/networking.md#runtime-and-concurrency-boundaries).

Clients only need the directory address, and config launches open the same room browser:

```toml
[client]
connect = "127.0.0.1:3456"
```

The lobby owner can choose **Make host** beside another player's name. This
transfers track/rule selection, starting races and returning the group to the
lobby, while preserving player order and readiness. Custom content and race
options are passed to the new owner. Everyone can choose **Spectate** or **Join
race** inside the waiting room; changing roles clears readiness. If the owner
leaves or starts spectating, the first remaining connected driver in roster order
becomes owner. Spectators cannot become owners. If everyone is spectating, the
room waits and the next driver becomes owner.

In casual P2P, the listener is independent of lobby ownership. A hosting peer can
spectate while another driver controls the room. When the peer serving the
waiting room deliberately leaves, its listener, assets and authenticated reconnect
identities move to a remaining driver, and other drivers and spectators reconnect
automatically. The new room address uses that peer's advertised IP and UDP port
for TCP as well. This requires a reachable TCP endpoint on the successor. Abrupt
host/process failure and migrating an active race are not supported.

The room creator shares finalized stage, bots, AI profiles, seed, frequency, laps,
repair rules and custom content. The dedicated server validates the package and
collects each participant's car, paint and nickname before publishing the final
race manifest. Players don't need copies of another player's config. Bots run in
every simulation and their decisions are recomputed on rollback.
Peers acknowledge a BLAKE3 fingerprint of the decoded track, models, car roster,
rules, grid, and seed before starting; mismatches stop startup with an error.
Setup settings can include a bounded custom-content package; gameplay UDP carries
inputs. The graphical client loads
RAD cars and stage files asynchronously through Bevy asset loaders and retains
their handles for the race. Simulation starts only after loading and validation
complete. The server and simulation tests use the same parsers synchronously.
The host packages selected custom content and track music metadata for receiving
clients; they validate and cache it before racing. Custom files inside the host's
asset root keep their relative keys; files outside it use their filename. The
server never chooses client filesystem roots, and clients reject absolute paths
and traversal in received selections. Invalid or different content stops startup
before any player begins racing.

Set `server.route = "direct"` for peer-to-peer prediction hints or
`server.route = "relay"` to forward them through the server. Both modes send
proposed controls to the authority. The server accepts timely samples, fills
missing controls, and publishes an immutable GGRS input stream. Clients predict
immediately and replay when canonical controls arrive. Configure
`server.input_window_ms = 150` (0–250) to choose the acceptance budget.

The server runs the finalized simulation. Clients verify complete confirmed state
against its digests, and online result overlays use that verified state. GGRS
handles complete-state rollback and canonical-stream reliability; physics snapshots
stay local. Protocol 57 requires matching builds. See
[Networking](docs/networking.md) for ownership, deadlines, and transport details.

Use `RUST_LOG=nfm_net=debug,info` for connection diagnostics. Both executables use
tracing. Bind the server to a reachable interface for multiple machines. Direct
mode also requires peer-reachable UDP endpoints; choose relay when unavailable.
ICE/STUN/TURN and automatic routing fallback are not implemented. Both modes
require the server for authoritative progress.

The roster stays fixed for a match. The underlying format supports 256 slots,
while multiplayer lobbies allow up to seven racers. Account authentication,
matchmaking, active-driver state resynchronization,
and joining an active race as a driver are not implemented. Lobby reconnection
and joining or reconnecting as a spectator are supported.

### Casual peer-to-peer (no authority server)

For a cooperative casual match, launch these in separate terminals:

```sh
cargo run --locked -p nfm-game -- examples/races/casual-host.toml
cargo run --locked -p nfm-game -- examples/races/casual-join.toml
```

The host chooses `[race]` settings and the human count, including themselves:

```toml
[client.casual]
mode = "host"
bind = "0.0.0.0:7000"
players = 2
```

Every guest only needs the host's address:

```toml
[client.casual]
mode = "join"
host = "192.168.1.10:7000"
```

The host sends the stage, cars, colors, bots, AI and rules. Guests ignore local
race selections and keep their own asset directory, display and audio preferences.
The host occupies slot zero; guest slots follow connection acceptance order.
Bots occupy the later simulation slots. No player indexes, match IDs or full peer
lists belong in launch configs; the old explicit-roster mode has been removed.
Do not combine `client.casual` with `client.connect` or `client.players`.

Setup uses a reliable TCP connection to the host, on the same numeric port as its
UDP gameplay socket. After every human loads matching content, the host distributes
the ordered roster and UDP addresses. Guests acknowledge it, then setup sockets
close. The original UDP sockets carry direct full-mesh GGRS traffic; each player
sends inputs to every other human. No `nfm-server` process or gameplay coordinator
is involved. TCP setup has a versioned, bounded framing protocol, a three-second
connection timeout and a two-minute timeout for connected participants to load and
complete setup. A host can wait for additional players before they connect.

By default, the host learns each guest's IP from its setup connection and uses
the guest's UDP port. Guests bind an available UDP port automatically. Optional
`bind = "0.0.0.0:7001"` and `advertise = "203.0.113.20:7001"` specify fixed local
and externally reachable UDP endpoints when routing/port forwarding requires it.
Hosts can also set `advertise` for their UDP endpoint; guests still connect to the
host's TCP invitation address. For LAN play, bind the host to a reachable interface
and replace the join preset's localhost address. Internet play needs TCP access
to the host during setup and direct UDP reachability between every pair of players.
There is no automatic NAT traversal, relay fallback, lobby, or late joining.

GGRS predicts missing inputs and rolls back on receipt of actual inputs. There
is no authority acceptance deadline or discarded late input. Prediction-window
stalls, disconnect handling, confirmed results, audio and unanimous restarts keep
their existing P2P behavior. Losing any participant, including the host player,
can stall or stop the match; setup coordination grants no special physics or
result authority.

`examples/races/casual-seven.toml` hosts seven humans without bots; six guests use
the same join preset. Seven- and eight-player meshes are covered by UDP packet
fault tests after host/join setup. The format supports larger rosters, without a
performance guarantee. For players who cannot connect directly, use the
authoritative relay mode.

## Testing without graphics

`Simulation` and the GGRS-backed `SyncTest` run in Rust tests without a GPU,
sockets, sleeps, or a separate headless executable:

```sh
just test-sim
just test-rendering
cargo test --locked -p nfm-content
cargo test --locked -p nfm-net
cargo test --locked -p nfm-game # asset pipeline tests; no window
```

Game integration tests that need real sockets are opt-in. Run
`just test-game-network` on a host with local TCP and UDP traffic, IPv4 and
IPv6 loopback, and working localhost resolution. Mark new socket-dependent
game tests with `#[ignore]` and prefix their names with `network_` for that
suite. Multicast discovery still requires its own explicit test. In-memory
protocol tests remain in the regular game suite. Other workspace crates,
including `nfm-net` and `nfm-server`, have their own networking tests.

Calling `Simulation::step` in a loop is unpaced: simulation time advances as
fast as the host can execute ticks. `race.tick_hz` selects the physics timestep;
it does not limit headless execution to real time and should not be raised to
make a test finish sooner.

Tests cover original content loading, independent Java physics/format fixtures,
race rules, complete-state replay, and repairs and outcomes across GGRS rollback.
UDP tests exercise direct/relay routes, loss/reordering, and prediction
stall/recovery separately. Compare applied snapshots at equal confirmed ticks.
The asset tests compare all 16 cars and 32 stages against synchronous content
loading, check caching and failed loads, and drive the fixed-update simulation.
The recorded stage-1 race checks an expected state fingerprint after every tick
and asserts its final result. Run the same suite on each target platform in debug
and release builds when checking cross-platform behavior.

## Development

Advanced AI profiles proactively route around walls and keep viable ramp jumps.
Near-upright airborne cars can use balanced lift/boost to clear an obstruction.
These are ordinary player inputs, with no physics bonuses; see the
[AI composition and qualification](docs/ai.md#proactive-obstacle-qualification).

For bounded rollouts through the production physics, see [AI motion prediction](docs/ai-prediction.md).
Advanced profiles use it for scoring-flight admission and ground steering.
The direct follower remains available to basic/custom profiles.

For automated AI work, use [the capability, goal and race evaluation workflow](docs/ai-testing.md).
`cargo run --locked -p nfm-tools -- ai-eval examples/ai/evaluation.toml`
runs real races without graphics and reports pace, resources and failed-goal symptoms.

The [current implementation plan](docs/current-work-plan.md) tracks the physics
cleanup, UI, effects and performance follow-up.
For physics work, use the [physics testing and playtesting workflow](docs/physics-testing.md).
`just physics-check` runs regressions, checked-in source fixtures, and per-tick
motion alarms for position jumps and sudden flips. The [current baseline audit](docs/physics-audit.md)
records the time-scaling classification and known high-rate scenarios.
Java's source-shaped reference path remains available for comparison. Both
`[race] experimental_scaling` and `[race] java_bug_fixes` default to true.
Experimental scaling contains additional timestep adaptations, including discrete
operators with a demonstrated subdivision problem. Its horizontal-contact
adaptation prevents small outward steps from being repeatedly snapped back onto
the road. `java_bug_fixes` contains repairs to independently reproduced source
defects; it remains separate from these adaptations. Unsupported fitting,
grip-budget and weak-turn replacements stay removed. See the
[physics option audit](docs/physics-options.md) for ownership and evidence. Set both flags to false and set `contact_history = false` for ordinary configured-rate
comparisons. Physics choices are shared with multiplayer peers.
Java handling mechanics remain the baseline, including unusual contact behavior.
A source reproduction establishes origin; it does not by itself justify a change.
Adaptations need a demonstrated timestep problem, while deliberate handling
changes require an explicit gameplay decision. `[race] contact_history = true` now defaults on. At fine tick rates it retains
some relative collision-probe travel discarded by rigid reconstruction, then
gradually regenerates fresh probes over one authored update. It adds no negative
compression, bounce gain or angular response. Set `contact_history = false` to
compare fresh probes. This setting is shared by multiplayer peers and its state
participates in rollback and checksums. See [the model and constants](docs/contact-history.md).
Matched launch files are [contact-history.toml](examples/races/contact-history.toml)
and [fresh-probes.toml](examples/races/fresh-probes.toml).
The [floor-rebuild repair](docs/floor-rebuild-repair.md) corrects physical position
without adding a bounce impulse; ramp takeoff differences remain under investigation.

The current [physics model and audit](docs/physics-model.md) defines the state,
units and operation boundaries. Linear flight, grip, impacts and observations
use one physical velocity convention; zero means stationary. The earlier
gravity-dependent velocity offset was removed. Nonlinear contact rotation,
collision-pose feedback and rough-road traction remain unqualified. The native
evidence review removed unsupported stabilization and saved-grip policies.
Some old bounce/traction targets remain optional observations, not reasons to
restore those policies; see the [current work plan](docs/current-work-plan.md).
Landing tests separate contact/motion contracts from observed rigid-anchor
overlap; see the [test contracts](docs/physics-test-contracts.md).
Ground artwork uses ordinary Bevy meshes, with polygon offset for coplanar
road markings. Non-solid rough-road relief retains its full authored height,
colors and lighting normals. It is painter-ordered between genuine ground and
solid objects inside the existing opaque pass, so it cannot bury cars. Solid
ramps retain normal depth behavior. This adds no relief shader, camera or render
target; see [rough-road presentation](docs/rough-road-presentation.md).

The default `[race] scheduled_roughness = true` schedules complete source
rough-road disturbance groups while ordinary physics runs every configured tick.
See [the rough-road clock notes](docs/scheduled-roughness.md) for its behavior and
limits. Original velocity targets remain unscaled.

`just physics-report` prints optional observations without cross-rate endpoint
budgets. Start handling changes with a reproducible playtesting problem, then
qualify the complete affected interaction and replay. Earlier
[comparison notes](docs/physics-playtesting-differences.md) and the
[historical audit](docs/physics-audit.md) record prior revisions; their measured
gains are not claims about the current model.

Development builds optimize workspace code at level 1 and dependencies at level 2,
so ordinary `cargo run` is suitable for interactive development. For performance
comparisons, use `cargo run --locked --release -p nfm-game`; the FPS counter measures
render frames, independently of physics ticks. Test both menu and race at the
same physical window resolution. At unchanged logical window size, 200% scaling
means four times as many rendered pixels as 100% scaling.

Rust and dependency versions are pinned. Run `just check` for formatting, strict
workspace Clippy, and all Rust tests. For optimized tests, run
`cargo test --locked --workspace --release`. The independent Java reference checks
need Java 21 and the pinned, ignored checkout at `reference/multiplayer-java`:

```sh
cargo run --locked -p nfm-tools -- oracle
```

This reads original source and compiles focused adapters. Fixtures are changed
only with an explicit reference path and `--write`; inspect those changes.

Navigate from the crate that owns the behavior before searching the whole
workspace:

- `nfm-sim` owns deterministic physics, race rules, AI, rollback state, and the
  renderer-independent RAD/stage model.
- `nfm-content` owns embedded/filesystem asset loading and race assembly.
- `nfm-game` owns hardware input and disposable rendering, camera, UI, and audio.
- `nfm-net` owns protocol, transport, and GGRS session integration.

Use rust-analyzer definitions and references when a language-server client is
available; otherwise search exact symbols with `rg` and let `cargo check` resolve
types and trait errors. During implementation, prefer the narrowest useful check,
for example `cargo check --locked -p nfm-game` or a filtered crate test. Run the
quiet full suite once at a completion boundary:

```sh
cargo test --locked -p nfm-game result --quiet
cargo test --locked --workspace --quiet
```

Quiet mode retains failure diagnostics while avoiding a line for every passing
test. The networking suites bind local UDP sockets, so restricted environments
must explicitly permit loopback socket access. Do not repeat an unchanged full
suite after a narrower check has already established the same behavior.

Repository layout:

- `examples/races/`: optional launch examples for solo, bots, and multiplayer.
- `crates/nfm-tools/oracle/`: Java adapters used by the Rust reference-checking tool.

Machine-specific installation and startup instructions belong to the development
environment configuration, outside this repository.

[Architecture](docs/architecture.md) describes ownership and rollback.
[Physics provenance](docs/physics.md) records source mappings and adaptations.
The [contact review](docs/physics-contacts.md) covers rough-road/wall timestep changes and remaining rate discrepancies.
The [physics audit](docs/physics-audit.md) lists reviewed differences, corrections,
and remaining handling discrepancies.
The architecture document also records the manual presentation-validation
checklist. Linux validation does not establish mixed-platform determinism; the
same replay tests must pass on each target platform before that claim can be
made.

## Navigation and power HUD

While your car is alive, `Tab` cycles **Race guidance → Other cars → Off**; the
top-center arrow label shows race guidance, the targeted car’s name, or off, plus a key reminder. After you are wasted, Tab
cycles camera subjects instead and leaves navigation in its current mode. The arrow keeps a constant size in logical pixels,
independent of target visibility and bearing. Route arrows are gold; car-targeting
arrows are blue. Both the arrow label and F3 details overlay name unique bot models directly (for example, “Tornado
Shark”); duplicate bot models retain their bot names, and humans retain their
nicknames. The camera-relative arrow points
along the authored race route toward the next required checkpoint, or at the
closest surviving opponent (including bots). The F3 details overlay shows the
target car, whether guidance is following a route point or checkpoint, and
**Meters to race point**: horizontal distance to the current route
guidance point, available regardless of the arrow mode. Route guidance looks
two waypoints ahead within the current checkpoint
leg and locks onto its gate until cleared. It falls back to the gate on tracks
without route markers.
Opponent targeting retains its current choice until another is at least 10% closer. Both navigation
and the power HUD follow the viewed car when spectating.

Set the initial navigation mode locally:

```toml
[client]
navigation = "checkpoint" # "opponent" or "off" also supported
```

The green **SPEED** bar compares measured horizontal wheel motion with the car's
nominal full-power level-ground limit from its gear parameters. Its fill clamps
at 100%; downhill momentum and aerial boost can exceed that reference. It does
not measure throttle input.

Results show your fastest completed lap and total race time from simulation
ticks. A wasted/unfinished run shows elapsed time as DNF instead. These stats
reset on restart and are not added to saved campaign data. In singleplayer,
Enter/controller confirm continues as soon as your own run ends, even if bots
are still racing. After a multiplayer race, the host can continue to return the
group to the lobby. The pause menu pauses soundtrack playback and resumes it
without restarting the song.

Stunt power awards activate a gold **POWER TO THE MAX** duration bar and seconds
readout above the power and damage bars, using the original Java announcement.
The bar's capacity is the maximum reserve awarded by a trick (200 reference
updates, about 9.6 seconds); the shorter award fills half the bar.
It shows remaining protection against power decay and reads
the simulation's fractional reserve directly;
when the original solver pauses that timer (for example at rest), the display
pauses too. This is active reserve time rather than a wall-clock expiry.
Navigation settings and HUD state are local and do not affect network inputs or
rollback state.
