# Architecture

## Contents

- [Ownership](#ownership)
- [Content and mutable state](#content-and-mutable-state)
- [Application plugins](#application-plugins)
- [One tick](#one-tick)
- [AI ownership](#ai-ownership)
- [Prediction and rollback](#prediction-and-rollback)
- [UDP protocol](#udp-protocol)
- [Validation](#validation)

## Ownership

| Crate | Owns |
| --- | --- |
| `nfm-sim` | Isolated Bevy ECS world, legacy physics, deterministic AI, race rules, snapshots, GGRS request adapter |
| `nfm-content` | Embedded catalog, asset-directory/custom-file I/O, shared selection options |
| `nfm-config` | TOML validation, typed launch plans, local preferences and file-relative paths |
| `nfm-server` | Coordinator executable, per-room orchestration and Axum health endpoints |
| `nfm-io` | Runtime-neutral connection policy and I/O readiness trait |
| `nfm-runtime` | Tokio socket/timer/task adapters |
| `nfm-net` | Authoritative input finalization, GGRS predictive receivers, casual peer sessions, discovery, direct/relay hints |
| `nfm-game` | Asynchronous Bevy asset loading, race lifecycle, input, rendering, audio playback, camera, HUD |
| `nfm-clipboard` | Window-bound native clipboard and display-handle lifetime boundary; Wayland, Windows and macOS |
| `nfm-tools` | Java reference fixture generation and comparison |

Simulation entities contain `PlayerId`, `VehicleBody`, `VehiclePhysics`,
`IntegrationState`, and `Progress` components. The first three physics components
are thin ownership wrappers around ordinary Rust values; the random stream and
fixed-step parameters have equivalent resource wrappers in `components.rs`.

`legacy_physics` is the library boundary inside `nfm-sim`. Its implementation
modules are private and contain no Bevy components/resources, ECS queries, clocks,
sockets or game loop. The public state type is `VehicleDynamics`; its private
implementation retains the Java name `Mad` for source comparison. Body, handling,
track collision volumes and seeded randomness are ordinary Rust values as well.
This keeps the Java arithmetic recognizable without making the application
inherit its architecture. A separate crate is not required for this boundary.

`world.rs` is the coordinate boundary facing gameplay and presentation. It
converts the legacy screen-era axes (Y down, vehicle forward +Z) into a canonical
right-handed world (Y up, vehicle forward -Z). AI observations and goals use
canonical `WorldPose`, positions, and velocities. Rendering consumes the same
conversion. Only the physics ownership/sensing adapter reads legacy body fields;
keyboard and AI controls therefore retain literal left/right semantics.

ECS systems call the facade at explicit points: `collide`, `advance_motion`,
`finish_stunts`, and `repair_vehicle`. Physics queries run in stable player order.
The runtime owns input collection, checkpoint progression, repair limits,
standings, rollback, and when each solver operation runs. Track data is immutable
after race creation.

`legacy_physics/adaptation.rs` owns elapsed-time scaling and timer history. The
short-lived `MotionStep` owns no pose, wheel, steering, or angle remainders:
those continuous values live directly on `Body` and `VehicleDynamics`. The
movement port still scales rates at their original expressions, preserving the
source formula and branch order without retaining Java's integer truncation.

The simulation has its own ECS world and schedule so the same implementation can
run without a window, GPU, wall clock, or sockets. Direct `Simulation::step`
loops are unpaced and can advance an AI race as fast as the host permits while
preserving the configured physics timestep. Presentation uses separate
entities identified by stable `PlayerId`, never by simulation `Entity` handles.
The graphical client's asynchronous race worker exclusively owns that world and
the live network session. Main-world fixed updates submit controls; presentation
reads completed immutable views without joining the worker. Track/ground/backdrop
preparation and damage-mesh construction also run in background jobs. See
[client frame isolation](client-concurrency.md) for ownership, queue bounds,
event history and lifecycle rules.
The server runs the finalized simulation and publishes immutable input streams
through GGRS. Client adapters resolve speculative controls from tick-indexed
history; GGRS schedules complete-state replay. Direct and relay modes differ
only in the delivery of prediction hints. Official result overlays use confirmed
state verified against server digests. Casual sessions instead use ordinary GGRS
local/remote input ownership in a serverless mesh, with results based on confirmed
inputs. Both adapters expose applied history through `SessionView`, keeping
camera, results and audio independent of input ownership. See [Networking](networking.md) for module
ownership, acceptance deadlines, and bounded histories. Physics snapshots stay
local.

## Application plugins

`main` uses `clap` to select a TOML file, normalizes it with
`Config::into_game`, and composes plugins. `LaunchMode` is exactly one of offline,
authoritative join, casual host or casual join. Only offline/host variants own a
race selection. Joiners carry no placeholder selection. `GameConfig::player` owns
pre-race identity/car choices; `GameConfig::assets` owns the launch content root,
which normalization moves out of `RaceOptions`. Independent `Settings` supplies
local navigation, display and audio choices for every launch. Raw TOML is an
application I/O format; simulation and transport never read config files.

`ContentSourcesPlugin` registers embedded and selected filesystem sources before
Bevy's `AssetPlugin`. Joiners register only their local asset sources, without
requesting any race content. `ContentPlugin` registers car/stage loaders and
labeled stage-object assets. Cars and stages load asynchronously through
`AssetServer`; handles retain their assets for the race and repeated paths share
a cached asset. Stage loaders resolve referenced object models through the same
pure stage parser as the synchronous catalog. Explicit local custom files have
readers rooted at their selected parent directories.

Without a config, `MenuPlugin` starts in `RacePhase::Menu` and owns local track
and human-car choices, plus normal/casual host and join intent. Configured launches begin at `Preparing` and bypass it. Offline startup moves
straight to `Loading`; `Connecting` is reserved for actual network setup.
An offline launch with a completed matching grid keeps that scene on screen.
The same track and car visuals become the race scene. Launches that need a
replacement scene use a simple opaque loading panel. The loading worker
prepares the track, painted car bodies, and shared wheel meshes for those
launches. The render world acknowledges the race view after its queued
pipelines settle. The game then reveals the completed race with its HUD and
starts the offline countdown. Online simulation keeps the room's timing while
graphics finish locally. Loading failures offer a return to the menu.

The fixed race HUD is created hidden at application startup. Race entry
reveals that hierarchy, and returning to the menu hides it and resets
the result and network notice state. Nameplates are created when the
HUD first becomes visible for each race because they reference its car
entities.

Native Bevy buttons, directional navigation, text editors and controller/keyboard
prompts feed shared menu actions. `menu::navigation::screens` owns screen contents
and active-layer selection; `menu::navigation` owns widget construction, focus,
styling and dispatch. Both rendering and event validation use the same active-layer
resolver. Preview assets load asynchronously
through the ordinary content loaders. Track changes replace a disposable scene
hierarchy; car changes replace only its car hierarchy. `spawn_world`, `spawn_car`
and the camera factory are shared with the race renderer. At launch the menu
submits its loading panel before publishing the prepared track. The worker
merges static preview meshes into larger spatial batches, which stay in use
through the offline grid handoff. Returning from a matching offline race
keeps the same stage entities and assets for the preview. The menu
clears race cars and finish indicators and recreates the preview car.
A different stage or a reloaded asset gets its own geometry. Track changes keep the
menu background opaque until the renderer acknowledges the new preview. The
preview includes boundary artwork, decorative models and mountain backdrops
throughout the camera move. Ground meshes continue their outer tiles beyond the
view distance and share the track's ground color.

Menu camera travel and orbit use presentation time. Selection uses a fixed grid
anchor and orbit distance for every car. Travel interpolates the focus and polar
camera offset rather than moving through the track along a straight chord. The
stage fog returns during descent before the preview/race camera handoff. Car
catalogue preloading starts with track, car, or lobby browsing. Boot still
loads the selected preview. For single player, six opponents are sampled
without replacement when descent begins, excluding the player's model, using a
presentation-only RNG. The finalized preview lineup is installed together.
Opponents settle onto their grid positions over 450 ms while the player car
anchors the view. Launch waits for the descent and any active grid animation.
Lobby hosts finalize their bot cars once before publishing the manifest.

Race entities and preview cars share `CarSnapshot::on_grid` initialization.
The installed preview retains its stage asset; switching a loaded car or paint
spawns the new visual directly in the input frame, without track assembly or a
background worker. Track changes retain the asynchronous geometry path.
The preview builds grid poses directly. Once the offline launch plan is ready,
its asset load and race preparation run during the descent. The in-flight job
passes to the normal race loader on launch. Only that loader publishes the
active race to the app and starts accepting driving input.
Multiplayer menus poll a separate reliable lobby connection, with host-owned
settings and player-owned selections; no networking runs for single-player browsing.
Menu input, navigation/launch actions, lobby coordination and preview rendering live
in separate modules. A committed lobby provides an owned launch/socket, rather
than encoding a partially initialized session in configuration. Server connections
first enter `ServerBrowser`, which discovers rooms in a separately running
`nfm-server`. Room ownership is independent of transport ownership: a client
creator controls settings, while the dedicated server runs one task per room on Tokio’s shared worker pool.
Each server room has a stable invitation key and defaults to unlisted; the public
directory filters on visibility, and the room verifies the key at connection.
Only a committed driving participant creates an `AuthoritativeJoin` handoff to its authority.
`LastLobby` retains private reconnect credentials in memory across menu and race
transitions, but not application restarts. Hosts reserve disconnected identities for 120 seconds; rejoining
restores selections and requires fresh readiness, without modifying a running
rollback mesh. Spectators may rejoin mid-race. Empty dedicated rooms retain their
reservations until expiry; destroyed listen hosts require a new room.
`PreparedLobby` also hands off read-only spectator launches. `Mode::Spectating`
receives dynamic presentation snapshots over the persistent lobby TCP channel,
interpolates them and never advances a simulation. Spectators are separate from
roster members and cannot hold up start or return acknowledgements.
Casual handoff uses the existing GGRS peer with the agreed full roster. Start first animates to
the initial chase-camera pose, then enters the ordinary race startup path. The final grid stays visible while race assets load and is
retired before race presentation spawns its camera. State-scoped UI is removed
on menu exit; snapshots and the wire protocol are unaffected.
Track confirmation enters car selection; only car selection can request a race
start. Back returns to the track/lobby through the reversible camera journey.
Multiplayer readiness and starting also live on car selection. Global Settings
is accessed only from Home and adjusts future local defaults, never an open room.
During a race, Escape opens a local menu with resume, restart, controls and
return-home choices. `RaceUi` owns the page and selection; controls run in
`PreUpdate` before local input sampling. Open menus suppress driving, camera and
navigation actions. Offline menus pause virtual time and gate the fixed race
step immediately; effects and soundtrack pause and resume with it. Online
menus leave simulation and network polling running under neutral local driving.
F3 (or controller left face button) toggles the extra race/network telemetry.
Controller Start opens/resumes the menu and the right face button goes back.
Escape cancels startup and enters the home menu; Escape on home exits. Menu entry
first restores local selection and launch defaults, then drops local race/setup sockets,
unpauses virtual time, removes disposable `RacePresentation` roots and effect voices, and resets input
and presentation history before spawning the menu. The camera, FPS overlay,
local identity and presentation preferences persist. Menu systems are installed
for configured launches too; those launches simply start outside the menu.


`race::startup` owns explicit Bevy `RacePhase` states: connecting, receiving
settings, loading, synchronizing, racing and failed. Its Rust `Startup` enum owns
either a receiving connection or a pending session while loading. A transition
moves that connection; there is no requested flag or optional missing connection.
Both network policies collect `PlayerSelection` values before content loading.
The server/host application resolves those choices in assigned slot order with
`RaceOptions::with_players`, preserving bot choices. Networking transports choices
and opaque settings; it never decodes assets. The casual host loads the finalized
content through Bevy before publishing it, then acknowledges that same definition
through the join path. Both policies use
`nfm-net::connection::Connection::agreement` to receive the final host settings. `nfm-content::manifest` validates portable keys before the Bevy
adapter requests assets under the client's own source/cache roots.

Campaign definitions, unlock rules, reproducible boss/rival presets and relative
car ratings live in `nfm-content`. `menu::campaign` owns local progress persistence
and the optional active campaign ticket; freeplay presets never create a ticket.
`menu::library` discovers validated custom cars and track files and provides stable
selection entries and asset paths. Stage strategies resolve to ordinary shared AI
profiles before simulation, keeping physics free of campaign/menu logic.

Track sidecars hold encounter role lists and shared ambush spots. Campaign
progress selects the lineup; track data selects roles, and menu hosts shuffle
assignments independently of models before agreement. Explicit profiles override
the role mix. Both catalog and Bevy loaders put the same canonical ambush spots
in the immutable `Track`, whose content hash includes them. Combat observes ECS
human/AI ownership for all slots; local and remote human control have the same
meaning to target selection.

Content manifests optionally include bounded, hashed text sources. Lobby guests
upload custom cars separately from input/player identity metadata; the host freezes
and distributes the final package before race handoff. `nfm-content::manifest`
validates sources and materializes them atomically in a content-addressed cache.
Bevy registers cache readers before startup and resolves immutable per-package
asset paths, including object model dependencies and built-in car handling.
[Custom content](custom-content.md) documents the limits and supported formats.

During development, only the current wire protocol and file schemas are supported.
There are no old-version decoders, schema migrations or deprecated field aliases.
UDP and TCP require the exact current protocol version. Every manifest uses the
same package envelope; custom selections include their sources and use the
receiver's content cache. Config defaults remain conveniences for optional settings,
not a promise to support older schemas.

After selection, the immutable `RaceSettings` resource owns gameplay choices and
the agreed human count; it contains no local asset root. Audio reads its stage
and car names directly. Startup does not overwrite launch configuration, and the
launch resource and local player identity persist so another race can be launched. A matching
content hash consumes the connection's joining state and begins synchronization.
The runtime has just `Mode::Offline` and `Mode::Network`. Polling, input advancement,
readiness, snapshots and diagnostics dispatch through their respective methods;
`Connection` owns authoritative and casual setup/gameplay transitions. Casual
handoff closes its TCP setup sockets while preserving the original UDP socket.

`RacePlugin` waits for loaded dependencies, applies shared `RaceOptions::assemble`
validation, constructs the immutable definition, then begins the fixed schedule.
Load failures log their cause and exit with an error status. It also owns UDP
polling and race advancement. `InputPlugin` samples hardware in `PreUpdate`, after
Bevy input processing, so each fixed tick consumes the latest sampled controls.

Controller input uses Bevy's native `bevy_gilrs` backend on Windows, Wayland/Linux,
and macOS. `ControllerInput` merges connected gamepad button state once per display
frame after Bevy's input systems. Driving combines it with keyboard state before
fixed simulation ticks and uses the same digital `nfm_sim::Input` bits. The
D-pad Left/Right steer. Outside airborne trick mode, the bottom/right face buttons
map to Up/Down for acceleration/braking. During airborne tricks, D-pad Up/Down
replace individual face buttons; holding both face buttons together sends both
Up and Down for the flying mechanic. Sampling uses the local car's existing trick state,
including valid airborne entry on the current bumper press, so held throttle does
not pitch the car on entry. Ground handbraking retains the driving buttons.
The right bumper maps to handbrake/trick mode. UI actions
consume the same pressed/just-pressed state without synthesizing keyboard events.
Disconnecting removes held controller actions on the next sampled frame. Native
Bevy trigger press/release thresholds provide hysteresis; analog throttle is not
part of the physics or network protocol.

Named local actions in `input::prompts::actions` describe primary keys, keyboard
aliases, controller buttons and the flying chord. Driving and controller action
sampling use these definitions, as do menu captions, controls pages and race
hints. `bevy_action_map` supplies controller-brand resolution and control naming;
its input scheduler is not installed. Bevy remains the hardware/event boundary.
The last deliberately used controller selects the prompt brand; connecting an
idle pad or stick drift does not switch it. Unknown vendor IDs get neutral names.

Kenney Input Prompts 1.4 font faces and upstream character maps are embedded in
the executable under their CC0 license. Symbols are selected by asset name and
rendered through Bevy's native font fallback alongside the regular font. Tests
check the actual font character tables for every required symbol. There is no
custom text renderer, icon camera, or per-frame asset loading. These local
presentation details never enter rollback snapshots or shared race settings.

Restart requests are sampled separately so R works even after driving stops.
Round-tagged votes travel through the same input streams; unanimous human votes
restore the immutable initial snapshot and start a deterministic countdown while
network frames continue. Round state and votes participate in rollback and hashes.
`PresentationPlugin` creates the scene once the race is ready and orders mesh
synchronization, interpolation, camera, HUD, and exit handling after loading.
A loaded asset changing later never changes an active physics definition.
The default camera ports `Medium.follow`: it consumes the canonical movement
heading (which intentionally differs from chassis yaw while drifting), then
applies the original fixed follow distance, height, pitch, and focal length. A
presentation-owned heading component converts the original 10-degree chase and
quarter-error response into elapsed-time motion, avoiding visible legacy-tick
steps without feeding camera state back into simulation. Impact shake is a modern
component layered after that base pose:
new local damage adds bounded trauma, smooth procedural offsets decay in elapsed
presentation time, and repairs or player changes reset the observation baseline.
Once the local car is confirmed wasted, the camera follows the current first
place. Subject/round changes reset camera history. Audio observes the same view
for positional culling, and confirmed round changes rebaseline event sounds.

Domain errors use `thiserror` with concrete variants; applications decide how to
display or terminate on them. Network diagnostics use `tracing`, sharing Bevy's
subscriber in the game and a standalone subscriber in the server.
`RUST_LOG=nfm_net=debug,info` includes reconciliation and replay counters.

The soundtrack has its own embedded asset source and Bevy audio plugin. A custom
asset loader imports the original MOD on the async compute pool and renders one
bounded PCM cycle. The audio source shares that allocation and loops it directly,
without allocation or tracker work on the audio callback. While browsing, only
the configured menu songs (deduplicated) and selected stage preview are retained. Music selection, gain, and mute are local presentation settings;
rollback never creates, restarts, or advances audio. Music decoding tests use the
actual 32 stage modules and six original menu modules without needing a device.
A menu system supplies the screen theme (home, tracks/lobby, or cars), preserving
the parent theme during nickname entry. Browsing selections keeps that theme
continuous; changing screens switches the locally configured module immediately.
Destination menu songs decode in advance on the compute pool. If a song is not
ready, the old voice stops immediately and the destination starts when ready.
Menu handles are released when leaving the menu for the race. Screens assigned the same module retain their voice. Preview selection
preloads the chosen stage soundtrack; Start sends a local music cue immediately,
ending the menu theme and starting the prepared stage audio during descent.
If decoding is still pending, the menu theme stops instead of continuing into
the countdown. A single music owner requests the desired track and starts its
voice when decoding completes, retaining volume/mute; there are no competing
menu and race audio controllers. See README.md for playback settings
and differences from Java's mixer.

Sound cue selection lives in `audio::effects::cues`: plain recording/position
values and confirmed-event counter history, without sinks, entities or I/O. The
adapter selects predicted/confirmed snapshots and owns budgets, crossfades and
voice lifetime. Its baseline keeps only the scalar fields needed for deltas,
not an entire car snapshot and its retained AI/geometry state.

Sound effects use a separate embedded WAV source and Bevy's standard decoder.
Continuous engine/air/skid layers read the local predicted car once per display
frame. Nearby opponents add positional engine loops, culled outside a bounded
radius; the chase camera is the single spatial listener. A fixed-step observer
compares car state at monotonically increasing confirmed saved boundaries online
(each completed step offline), then spawns bounded, automatically despawning
one-shot voices. Local feedback remains centered while nearby opponent impacts
play from their world positions. Rollback schedules never contain audio systems.
The observer does not change simulation state or consume its RNG. It derives
impact sounds from damage changes rather than copying Java's render/audio
callbacks. Available GGRS history is bounded; skipped intermediate boundaries
can lose transient presentation events. Music and effects have independent local
gain/mute settings and do not affect content fingerprints. Engine/air recording changes
crossfade over 80 ms and reuse a fading voice if the requested sample returns.
Opponent engine loops have reduced gain for mix headroom. The stunt reward sound
observes the settled landing award, including full-power stunts, and has a
separate two-voice budget so ordinary impacts cannot consume its slots.

`presentation::announcements` independently observes the same confirmed boundaries
for local landed-trick names and opponent eliminations. It reads the solver's
settled landing award (`trcnt == 10`) and accumulated rotations without changing
physics. Per-car transition baselines and a monotonic frame cursor prevent replay
and duplicate notifications. Three bounded elimination notices and one trick
notice expire after four virtual-time seconds; restart/menu entry clears history.
A grounded, live local car below Java's 45-power threshold receives a stunt
reminder outside countdowns and completed races. Stage selection shows advice
adapted from Java's stage-specific loading hints, omitting scripted-opponent and
disabled-guidance claims that do not apply to our random lineup.

Display policy lives outside the simulation. The single camera renders the
world and UI; below the logical 960×540 minimum, world geometry is culled and
the HUD is removed from layout. The warning is an opaque full-window
UI root. OS scaling comes from winit's window resolution without an override;
UI sizes and the threshold share logical units. Settings owns the fullscreen
preference. Display systems request exclusive fullscreen on the current monitor
at native resolution and the highest advertised refresh rate. Wayland uses
compositor-managed fullscreen. On Windows the game enters exclusive mode after
the first present and minimizes on focus loss because winit keeps exclusive
windows above other applications. While minimized, the renderer keeps its
last valid surface size because DX12 can reject resizing to the 1×1 surface
Bevy requests for a zero-sized window. Display changes never pause or
modify the rollback simulation. Optical zoom uses the square root of the
OS scale factor and adjusts the default 75-degree vertical FOV using the tangent
ratio. There is no independent zoom preference. System scaling expresses the
user's preferred content size for their screen, pixel density and viewing setup;
the game follows that preference rather than inferring physical viewer distance.
The sublinear scaling response
limits cropping at high DPI. The projection updates before Bevy's camera calculations and projected
HUD placement, so monitor/DPI changes apply in the same frame. The camera pose
and simulation remain unchanged; viewport resolution alone does not change zoom.

## Content and mutable state

`Model` decodes common RAD geometry, wheel dimensions and rim styling,
object-local collision trackers, and the original primary/secondary paint,
glass, front-light, rear-light, road, outline, shadow, and decorative
declarations. Each non-glass polygon retains a fixed, primary, or secondary
semantic channel; rendering can replace the two paint channels without tinting
glass or authored detail colors. Original `gr`, `fs`, and `gwgr` values remain
immutable presentation metadata. They documented painter shading, face-order,
and generated-wheel shading hints; modern normals, depth testing, and PBR replace
those camera-dependent algorithms rather than putting them into simulation.
Car decoding requires four wheels; stage objects may have none.
`CarDefinition` combines that model with immutable handling stats. Built-in stats
come from `CarDefine.java`; custom `stat()`/`physics()` conversion is isolated in
`custom_car.rs` and compared with the original Java routine.

`Track::parse_stage` resolves object IDs through a caller-supplied catalog. It
places reusable models, transforms their collision volumes with original
arithmetic, retains annotated route points for AI, creates repair rings
and checkpoint heights, and generates seeded procedural piles and boundaries.
It performs no I/O. `nfm-content` supplies embedded or filesystem-backed models.
The shipped text assets preserve their data with normalized whitespace.

`RaceDefinition` freezes the track, per-player car definitions, rules, RNG
seed, controller layout, and fixed tick rate. Its BLAKE3 content fingerprint uses explicit lengths, integer endianness,
and float bits; it never hashes pointers, Debug output, or hash-map iteration.
`RaceOptions` expands a single car selection for the complete human/bot roster
before constructing `RaceDefinition`; a multi-car selection must specify every
slot. Definitions have no post-construction roster-resizing path.
`Simulation::from_definition` is the normal game/network entry point. Default simulation constructors retain the small
procedural course for focused tests.

`player.paint` overrides the local human’s colors. `race.paint` supplies bot
colors and fallback primary/secondary sRGB overrides, shared or per
roster slot. `RaceDefinition` stores the finalized selection and hashes each
slot's resolved overrides in the content agreement. Paint is immutable
presentation data: it never changes model polygons, physics, or rollback state.
Car mesh creation and damage/repair rebuilds use the same selected scheme.
Display names are likewise immutable agreed metadata in `RaceDefinition`; stable
`PlayerId` slots own simulation identity. Duplicate nicknames get slot suffixes
only in presentation. The definition computes those labels once when names
change. Screen-space nameplates hold direct references to their rendered car
entities, avoiding per-label roster searches.

The result overlay owns `ResultState`: racing, an active finish/waste message, or
game over. Game over stores its confirmed round, message and computed standings.
Animation and scrolling read that cached presentation; they neither reformat the
classification every frame nor add strings to simulation snapshots. A restart
drops the completed result. The local `LocalPlayer` preferences persist between races; agreed identity
remains immutable in the active race definition.

The private `CarRoster` resource supplies each car's own stats to driving and
directed collision pairs. An attacker's stats determine its impulse; the
receiver's stats determine its damage response, as in Java. Immutable models
remain in the same simulation world across restoration.

The plain `Body`, `VehicleDynamics`, `Integration`, `Progress`, RNG, and
`RaceState` values contain rollback state. ECS ownership wrappers add no state.
Snapshots include repair-entry latches, remaining repairs, elimination/finish
times, standings, and the declared outcome. Deformed polygon data uses
copy-on-write and cannot alter a car definition or an earlier snapshot.
`Integration` holds elapsed gameplay timers, heading history, rough-road event cooldown, and wall contact;
the authoritative continuous pose, wheel motion, steering, and angles live on
`Body` and `VehicleDynamics`.
Those values affect future physics and are included in snapshots and digests.
Probabilistic source events are converted to the configured tick duration and
evaluated within ordinary ticks; simulation timing never depends on a wall clock.

The renderer consumes loaded object models and snapshot car geometry/wheels.
Player slots select configured paint overrides, applied only to semantic paint
channels while damaged vertex geometry continues to update normally.
RAD models provide polygon outlines rather than GPU triangle indices. The
CPU-only presentation adapter projects each outline into 2D and delegates
triangulation to [`earcutr`](https://crates.io/crates/earcutr), the Rust port of
Mapbox Earcut. A whole-outline Newell normal and raw integer coordinates in f64
avoid losing small faces or choosing a plane from a misleading first corner.
Mildly warped faces can use another simple projection. The adapter checks area
deviation and restores the original winding; vertices and simulation geometry
are unchanged. This runs when loading or rebuilding meshes, not every render frame.

Regressions cover checkpoint lettering, small faces, complex car panels and
outline coverage across all 84 built-in car/object models. Earcut also restores
the previously omitted Tornado Shark side-vent outlines without car-specific
exceptions. Inspect the bounded inventory with
`cargo test -p nfm-game report_authored_triangle_coverage -- --ignored --nocapture`.

Static opaque/lighted stage artwork retains its **authored vertex positions**,
including sloped ramp markings. Coplanar model-local layers and world-space
horizontal overlap layers render through `StageMaterial`, an
`ExtendedMaterial<StandardMaterial, RoadDepth>`. The base material carries the
layer's constant depth bias; the extension adds slope-scaled polygon offset.
Float-depth constant bias alone depends on each triangle's depth exponent, so
large road triangles and small marking triangles can receive different offsets
and reverse their intended ordering. Coplanar faces share the depth gradient;
adding a tenth of a pixel's depth change per layer keeps that ordering stable
at grazing views. The extension uses Bevy's standard shaders and introduces no
shader uniforms or extra render passes. These are raster depth adjustments,
not physical height offsets. Lifting each polygon
independently previously opened seams between connected road faces: the Stretch
junction had 18 adjacent base-face mismatches and some artwork lifted by 32 cm.
Horizontal non-glass stage polygons—road bases, road markings, starting markers,
checkpoint ground bars and lighted reflectors—share this world-space layer path.
Car/glass geometry and the separately oriented checkpoint/finish lettering retain
their existing model-local separation. Ground layering keeps each road object's
surface and markings together in authored object order, then orders its local
faces by area/source order. This lets a joining road cover paint on the road
underneath; globally promoting every small polygon exposes both branches'
join lines. Checkpoint and ground-shadow overlays remain above the roads.

Decorative ground uses Java-style scattered, smoothed octagons at a 12 m
placement density. Centers jitter independently and outlines overlap adjacent
cells; there are no visible cell borders or radial color gradients. Base ground,
expanded shoulders and inner patches form three static mesh batches, ordered
with negative depth biases below road artwork. All vertices retain the same
height. Same-layer patches share their color to avoid coplanar shading flicker;
Java's optional 0–3% per-patch brightness variation is omitted. Placement uses a
local seeded generator and never consumes simulation randomness.

The overlap pass places larger supporting surfaces before smaller details and
uses authored polygon/object order to break ties. Ground artwork on objects
declared by `chk(...)`, and explicit `gshadow` footprints, form the final overlay
class. Meshes are grouped by surface and depth layer, then batched by spatial
chunk and material. One cached material per `(surface, layer)` retains opaque
and light properties without changing the road geometry. Prepared-mesh regressions
cover the Stretch junction, its actual material batches, sloped ramp markings,
and shared depth ordering across materials on stages 1/2/3/16/26. Collision data is unaffected.
Rough-road artwork retains its raised polygons, while AI support queries use
physical collision trackers and the ground plane. The obsolete derived visual
support triangles have been removed. Wheel child entities interpolate the snapshot steering angle and keep
presentation-only roll state derived from each wheel's rolling velocity,
retaining its spin in flight. Their modern tire, hub,
spoke, and cap meshes use the model's authored rim color, size, and depth. Car
and stage models split opaque, transparent glass, front-light, and rear-light
polygons into separate meshes. Glass uses a blended reflective material. Car
lamps use distinct HDR emissive materials. At night, stage light faces such as
road reflectors use their authored vertex colors with Bevy's native unlit
material and ordinary stage fog. Java writes the original RGB directly to the
screen; Bevy still tone-maps unlit colors. A 1.5× linear-radiance boost keeps
night markers bright through that display transform, rather than only matching
the shader input color. An offscreen road-mesh regression checks amber brightness
and hue in both HDR and SDR. During the day they use scene lighting. They do not inherit the car headlights'
fixed emission color, which would wash amber reflectors toward white. Polygon material semantics also retain
`gshadow` footprints, whose color is resolved from the active stage's snapped
ground palette instead of inheriting a model color. The model-wide `shadow`
declaration controls Bevy shadow casting for the full mesh assembly, while
decorative scenery remains tagged for render-only quality policy. Bevy does not
draw the old polygon-outline
pass, so `road` and `noOutline` need no replacement draw state beyond their
retained semantic metadata. Damage rebuilds every car surface from the
same deformed polygon snapshot. `VisualModel` also caches the last authoritative
damage magnitude so a damage-only change refreshes the meshes even when it does
not noticeably move a vertex. Normalized wear darkens and desaturates body and
glass colors while preserving light emission; it resets naturally when a repair
restores damage. The treatment is disposable presentation state and never feeds
back into physics or rollback snapshots.
It owns disposable mesh/material caches and never creates physics definitions.
Pointer identity is allowed only as a render-cache key, never a content hash or
simulation decision.

Car presentation reconstructs positions and airborne attitudes from the
rollback-safe fractional integration remainder before interpolating snapshots.
Grounded steering tilt is likewise applied as a render pose offset instead of
being accumulated into the authoritative chassis angle on every high-rate tick.
Semantic car surface entities are created only for channels containing polygons;
absent glass or light channels never allocate empty GPU meshes.

The application owns a non-authoritative start sequence around the simulation.
Offline races count down immediately; network races first wait for the GGRS
session. While `3`, `2`, or `1` is shown, neither the human nor AI simulation is
stepped. `GO!` starts simulation and remains briefly visible. The effect
controller voices phase transitions from the bundled countdown samples. This
local flow state never enters rollback snapshots or legacy movement code.

Short-lived particle entities are likewise presentation-only. A monotonic
snapshot observer emits one-shot impact/debris, landing, repair and destruction
bursts. Continuous wheel/scrape effects and wreck fire use render time, including
fire over terminal results. Particles share assets, expire by render time and have
a global 2048-entity budget; restart clears them. The visual seed derives from
frame, player ID and presentation time; it never advances `PhysicsRandom`. Night
stars and the stage-26 sky pulse are separate presentation systems. See the
[visual effects](visual-effects.md) for Java references and coverage.

Finish, elimination, destruction, opponent victory, and draw states use a
dedicated in-race overlay instead of being appended to the telemetry HUD. The
overlay derives its message and winner context from the authoritative outcome,
then performs its fade, scale, and subtle hold pulse using render time. Switching
or replaying snapshots cannot feed animation state back into simulation.

Repair-station beacons are ordinary Bevy entities built from the immutable
`RepairStation` list. Emissive rings retain `ContO.electrify`'s reference motion
rate of 11 degrees per legacy update, converted using the original racing loop's
nominal cadence into elapsed-time rotation, while
their flickering lightning meshes use a separate deterministic visual hash. The
beacons communicate an active repair volume but do not detect entry, consume a
repair, or access the simulation random stream.

A single local checkpoint guide reads the displayed player's authoritative
`next_checkpoint`, moves to that gate, and adopts its authored axis and height.
Its emissive pulse uses render time and hides after destruction or completion;
the guide has no checkpoint detection or rollback responsibility.

Stage atmosphere declarations are immutable content and participate in the race
fingerprint. The renderer maps fog color, fade distance, and density to Bevy
distance fog, while cloud color, coverage, and height drive a procedural layer
that follows the camera horizontally. This preserves authored environment intent
without reproducing Java's painter or placing atmosphere in rollback state.

Stage scenery declarations follow the same boundary. `scenery.rs` is a small
renderer-independent compatibility library for `Medium`'s Java RNG, color-snap,
ground/texture palette, and seeded mountain-ridge algorithms, with pinned source
links beside the port. It returns colors and silhouettes rather than draw calls.
The Bevy presentation layer composes those values into a deterministic
vertex-colored ground mesh and places the original ridge profiles around the
course as lit 3D geometry. Scenery metadata is hashed for peer agreement but no
generated mesh or presentation placement enters rollback state.

The first seven original starting positions are retained. Additional players use
a stable grid behind them, avoiding the original eighth slot's duplicate start.
Repair entry triggers one reset per visit, with damage and geometry restored
while power, position, orientation, and velocity remain intact. This replaces the
original renderer-dependent repair-effect timing; see the physics provenance.

Keep domain behavior in small systems, not a generic vehicle framework.
AI will consume read-only route, repair, opponent, and car-state observations and
produce ordinary input frames. No AI implementation is required by this layer.

## One tick

The no-config game launch defaults to 120 Hz; `race.tick_hz` is configurable from
20 to 240 Hz.
Each configured tick is a complete solver update whose duration is represented
as `(1100 / 53) / tick_hz` in legacy-frame units; rates need not be multiples of
the roughly 20.75 Hz original loop cadence.
Movement, forces, steering and continuous controls use this duration. Continuous
steering, heading, and pose keep quantization from changing grip behavior at high
rates. Contact constraints, chassis alignment, stunt observation, power, and
duration counters advance every tick. Authored random events are converted to
an equivalent per-tick probability. Grounded wheel constraints solve every tick
and airborne offsets relax continuously. Collision response and deformation run
in full whenever the corresponding contact qualifies, matching the source's
discrete collision semantics rather than scaling an impulse by elapsed time.
GGRS receives the selected simulation rate. Its network timers and server
discovery rebroadcasts use wall-clock time independently of the fixed simulation.
The chained schedule runs:

1. All directed car-collision pairs, ordered by `PlayerId`.
2. Each car's original movement logic, ordered by `PlayerId`.
3. Checkpoint/lap progression and finishing.
4. Repair triggers and damage/geometry restoration.
5. Stunt power bookkeeping.
6. Standings and race/elimination/draw outcomes.
7. Frame counter advancement.

Deformation meshes use reference-counted copy-on-write storage: unchanged cars
share immutable geometry across history frames, and an impact clones only when
it must preserve an older snapshot. Snapshots never alias mutable vertices.

The shared seeded simulation random stream is a resource. Sorting is explicit;
query iteration order, entity allocation, parallel execution, and rendering
frequency cannot decide which car consumes a random value first.

## AI ownership

`RaceDefinition` assigns human slots followed by AI slots. Human slots map to
GGRS peers; bots do not require network peers. Profiles and their settings are
included in content agreement and preserved when a repeated car selection expands.
Config presets resolve into explicit goal and controller lists before agreement.

AI ground and stunt searches discard exact duplicate proposals while preserving
first-occurrence order and tie behavior. Distinct controls and candidate-local
forecast/proof states remain independent. This changes search work, not policy.

AI has three ordered ECS stages: shared perception, goal selection, and control
execution. Navigation, repair, combat, recovery, stunts, and steering live in
separate modules. Typed, ordered profile lists compose those behaviors; each
instance has independent rollback memory. Goals return target, corner preview,
optional speed cap and reason intents. Driving planners compose braking, traffic,
obstacle and slip refinements before one final input arbitration. Recovery and
stunts remain exclusive controllers; none writes physics state directly.

Expensive per-car planning executes concurrently against a frozen source at a
shared slower cadence. Cheap live control runs each physics tick; the ordered
input-application stage runs before physics. Planning results apply only at agreed
ticks, never based on local completion timing. Pending sources are rollback state;
task handles are not. See [client frame isolation](client-concurrency.md) for
lead-time forecasts, ownership and deadline behavior. Tracing dispatch/span context
is propagated to worker threads, so diagnostic work counts remain complete.

Navigation uses a pure geometry helper to preview both straight sections and
bends over a configurable time horizon, bounded by required checkpoints. AI targeting and the player route
arrow share the immutable `Track::racing_route()` view, which wraps before
trailing auxiliary roads while retaining all required gates. Original route data
stays available for deliberate repair routing. Its corner preview follows the
resulting target. If a wide turn has already carried a car past a marker onto
the outgoing road, navigation can rejoin that leg without turning back; gates
remain mandatory. Recovery measures actual chassis displacement so ordinary
cornering does not trigger reversing. The stunt controller remembers its chosen
equivalent upright landing pose, accounts for bank-dependent pitch control, and
tightens correction as estimated contact approaches. New tricks wait until the
car has recovered from a tumble; these are ordinary input decisions, not solver
or resource changes.
The perception stage translates solver state into canonical right-handed world
observations. Think/act systems do not receive legacy `Body` or
`VehicleDynamics`, keeping Java coordinate conventions out of AI behavior.
The strictly ordered inner simulation schedule uses Bevy’s single-threaded
executor, avoiding nested worker-pool contention inside the graphical app.
All behavior memories observe ticks even while preempted. Snapshots and digests
include inactive memory; perception and intent are rebuilt on replay. Bots consume
no physics RNG and read no wall clock. See [AI design and profiles](ai.md) for
settings, extension points, tested scenarios, and remaining tactical limitations.

## Prediction and rollback

A snapshot is the complete state immediately **before** a frame: car transforms,
all legacy physics fields, mutable deformation vertices, race progress, frame
counter, random generator state, every AI behavior’s memory, and race/repair
state. Restoring a snapshot updates the fixed roster in place. It never respawns presentation entities.

GGRS owns input history, prediction, retransmission, and rollback scheduling.
`RollbackState` fulfils its save/load/advance requests against the same simulation
world. Saved snapshots stay in GGRS cells; the adapter keeps inspection references
and discards them as cells are reused. It has no independent predictor, history
window, or reconciliation algorithm.

Casual prediction holds the last remote driving controls, starting neutral, and
never invents restart commands. Each player owns an immutable input per tick.
Authoritative mode resolves speculative hints from tick-indexed history until the
server finalizes accepted or synthetic controls. A waiting frame retains its first
captured local input. The rate-scaled prediction window is about 500 ms (8–120
frames), below GGRS's fixed 128-frame queues. At the limit, prediction waits while
network polling continues. Desyncs and peer timeouts stop the race; disconnected
inputs never enter the simulation. Local GGRS RTT, interruption, confirmation-lag
and replay measurements feed the HUD without entering simulation state.

`Session::snapshot` exposes the predicted frontier. `confirmed_snapshot(frame)`
exposes a GGRS save boundary after corrections have been applied and preceding
inputs confirmed. Polling receipt alone does not certify displayed predictions.
Final-state checks save and compare an exact confirmed boundary while allowing
GGRS to advance its frontier far enough to apply corrections. Offline races step
`Simulation` directly; no second rollback engine is shipped.

Rendering interpolates displayed snapshots and does not write simulation state.
Corrected deformation meshes rebuild when vertices change. The
[networking guide](networking.md) describes the production GGRS adapter,
prediction-window tradeoff, and transport.

## Local race camera

`presentation::camera` owns the view controls and a `RaceCamera` component.
`CameraSettings` contains the selected view, and `LookInput`
contains the current held look direction. These resources are independent of
`nfm_sim::input::Input` and shared race configuration. The camera HUD shows the
selected mode.

A typed `ViewState` carries only the data needed by chase, orbit or trackside
views. Each computes a base pose from the interpolated viewed car. The rig blends
mode transitions using render elapsed time, then applies impact shake to that
base pose. Camera-relative navigation, projected nameplates and the spatial audio
listener all use the resulting transform. A subject key (player and restart
round) clears temporary motion and transitions while retaining the local view
preference. Window sizing policy uses the shared `RaceCamera` marker for every
view.

## UDP protocol

`NFMR` and the current `nfm_net::protocol::VERSION` precede a Serde/Postcard payload. Discovery establishes
content agreement, stable player slots, peer nonces, and endpoints. `Ggrs` packets
carry addressed opaque message fragments. Authoritative `Inputs` proposals,
`Receipt` decisions and `Clock` reports surround the canonical server stream.
Casual peers first use bounded TCP host/join setup, then `CasualHello` mesh
agreement and ordinary GGRS local/remote streams. Their public launch API cannot
construct independently configured rosters.

Authoritative clients first fetch server settings via `ManifestRequest` and
`ManifestPart` (up to 32 MiB in 1,024-byte parts, with bounded retries). The transport
handles opaque bytes; TOML/schema validation and portable asset keys belong to
`nfm-content`. Every configured slot must acknowledge the same decoded content
fingerprint before GGRS synchronizes endpoints. Assets load locally; missing or
different assets/builds stop startup. Casual hosts distribute settings before
every peer verifies locally loaded content. Authoritative direct and relay modes
both require the server; routing changes how prediction hints travel. Casual
mode has no authority server. Direct UDP reachability is required for casual
peers and authoritative direct hints, with no automatic fallback or ICE/STUN/TURN.

Datagrams are limited to 1,200 bytes. Messages use at most 16 fragments of 1,024
bytes, with four incomplete messages retained per peer. Bounded Serde visitors
reject excessive declared lengths before allocation. Reassembly tolerates
reordering and duplicates; GGRS recovers loss. The GGRS adapter has no additional
reliability layer; pre-race settings requests retry missing parts separately.
Endpoint, nonce, session, and target checks correlate messages;
they are not cryptographic authentication.

Rosters contain 1–256 fixed slots. GGRS simulation replay supports that format
capacity; live gameplay tests cover up to eight peers and bootstrap tests cover 40.
Large-roster collision and network
performance remain unqualified. Casual host loss uses majority-certified recovery;
spectators can join running races. Live driver resumption and dedicated-server
process crash failover remain unsupported. See [Networking](networking.md) for
recovery, trust and reconnection boundaries.

## Headless simulation tests

`SyncTest` feeds complete input arrays into GGRS's checksum-checking synchronous
session, then applies its actual save/load/advance requests. Tests compare full
snapshots with sequential execution after every tick, including repairs,
deformation, fractional integration, and seeded control changes. No sockets,
wall clocks, renderer, or custom simulation path are needed for these checks.

UDP tests in `nfm-net` exercise transport separately: multiple rosters, both
routes, removal of the direct server, packet loss/duplication/reordering,
and prediction-limit stalls and recovery. Final assertions use applied confirmed
snapshots, not merely received input counters.

## Validation

Tests compare Rust against Java-generated fixtures for acceleration boundaries,
flat/ramp/wall/air movement, seeded randomness, degree lookup tables, multiplayer
collision impulses, deformation/squashing, custom handling conversion, seeded
pile geometry/collisions, object collision transforms, and checkpoint/repair
trigger boundaries. Those fixtures isolate specific
subsystems; they are not a claim of full original-game replay equivalence.

GGRS replay tests compare complete snapshots after save/load/resimulation,
check invalid requests, finish the default three-lap practice race, and
pin a canonical state fingerprint after 2,000 ticks. Real UDP tests cover 1, 3, 4, and 8 clients in both routing modes, plus
packet drops, duplication, reordering, and prediction-limit stalls. Protocol
tests check maximum-sized fragments and bounded full-message reassembly.

Content tests load all original cars and drive every original stage for 240
ticks. A fixed input recording completes stage 1 and reproduces identical state
with embedded and filesystem assets. Every tick must match a checked-in state
fingerprint, and the final state must declare a one-lap win after 549 ticks.
These expectations are Rust regression baselines, not Java parity fixtures.
Update them only after reviewing an intentional behavior change; tests never
regenerate them. The workspace suite can run in debug and release on Linux,
Windows, and macOS, including renderer-free asset loading and the production
GGRS adapter. UDP tests also verify original-track, mixed-car convergence and
rejection of mismatched content before startup.

Automated CI workflows are currently disabled. Mixed-platform determinism remains
a qualification target until the same tests pass on every target.

## Presentation geometry boundary

`presentation::model_mesh` converts authored polygons into native Bevy meshes:
surface classification, paint/wear, triangulation, outward offsets and coplanar
ordering. It owns no ECS queries, asset registration or per-frame systems.
`track_geometry` prepares stage geometry on the CPU and registers prepared assets;
`car_assets` caches reusable car parts. The presentation root owns plugin setup,
scene/entity creation and synchronization. Earcut supplies triangulation and
plane-split supplies intersecting scenery ordering; Bevy supplies mesh/material
assets, depth rendering and batching. Conversion policy remains project code.

The [code health review](code-health.md) records cleanup scope and the next
responsibility boundaries to review.

## Manual presentation validation

Perform an interactive rendered-frame review across representative cars,
stages, damage states, repair stations, checkpoint types, and terminal race
outcomes. There is intentionally no automated graphical smoke-test harness at
present.

Fixed-timestep tests compare equal-duration driving, steering, gravity and
braking at 30/60/120/240 Hz, check destruction timing also at 59 Hz, verify that
contacts resolve between legacy boundaries, and restore fractional state through
rollback. Driving regression hashes are fixed independently for each rate and
should be run on each target platform. These tests do not establish cross-rate
trajectory equivalence on jump-heavy tracks; higher-rate handling remains
experimental. A rate change can alter physical event order, rather than merely
changing rendered frames.

## Local settings and multiplayer session lifetime

`menu::settings::Values` owns local display/audio/navigation preferences and the
player nickname. Its modal page blocks menu/game navigation while open;
offline races remain paused and online races continue. Display changes update the
existing window/camera; audio changes update existing voices. Nickname editing
opens from Settings and returns there on save or cancel. It persists globally and
is included in player roster synchronization.

`nfm-config::Settings` is the single serialized preference model. Every graphical
launch loads it from `menu.toml`, and explicit Settings edits save it atomically.
Launch files cannot contain presentation preferences or a player nickname.
Main Settings owns the saved tick-rate default through native text entry. It
applies to new menu-launched offline races and P2P host rooms. Explicit launch
files retain their configured rate; existing rooms and dedicated servers retain
their agreed/configured rate. Guests use the host's agreement. Rates cannot
change during a race, and track/lobby screens have no rate controls.

All menu text fields use Bevy's `TextInput`/`EditableText`, including native cursor,
selection, mouse and IME handling. Its entity survives validation changes so
Connect availability cannot reset the cursor. The window-bound clipboard adapter
handles queued copy/cut/paste edits in order, retaining GNOME Wayland support.
Color entry starts with its current hex value selected. No cursor glyph is appended
to text; Bevy positions and renders the caret.

`nfm-net::address::Address` supplies default ports and checks only endpoint syntax
without I/O. On Connect, a cancellable task delegates hostname resolution and
connection fallback to Tokio's `TcpStream::connect`, under one ten-second overall
deadline. Tokio tries the resolver's addresses in order, without an application
IPv4/IPv6 preference. The successful stream and its actual peer address are handed
to the room browser or P2P lobby directly. Edits or leaving address entry discard
pending connections; late completion cannot navigate a different screen. Literal
IP behavior and the launch-file socket-address schema are unchanged.

Server room browsing shows one button per room. Selecting it opens role selection
with Join race and Spectate. Key lookup opens the same page for private rooms.
Join race is disabled for full/running rooms; spectating remains available.
The directory continues updating while role selection is open, and disappeared
public rooms show an unavailable message.

Menu selections, paint and reconnect tickets stay in memory. Campaign progress
and verified content caches are separate; caches do not become local catalog
entries. Settings edits never modify supplied launch files or campaign saves.

`menu::network::connection` owns the address-entry Idle/Pending/Ready lifecycle,
correlated with the entered address and connection mode. Taking a ready stream
transfers its ownership once. `menu::network::session` owns the retained control
channel; its `Session` remains re-exported by `menu::network`.

`menu::network::Session` owns the reliable lobby while gameplay owns the UDP socket.
The race menu requests a group return on the host; lobby polling coordinates that
return through `NextState<RacePhase>`. Menu setup then runs race/authority cleanup
before rebinding the lobby sockets and restoring its content library and selections.
No presentation system reconstructs a roster or creates a parallel networking loop.

## Native clipboard

The game connects its clipboard to the actual window/display after window creation.
The Wayland adapter uses `wl_data_device` (via Smithay), including on GNOME, rather
than relying on the compositor's optional data-control extension or XWayland.
`nfm-clipboard` owns the native-handle safety boundary: it retains the Bevy window
owner, drops the clipboard before that owner, and keeps both on the creating
thread. Menu code uses a safe, non-send adapter; headless tests use its in-memory
text buffer. Clipboard errors appear as menu feedback when copying or pasting.
