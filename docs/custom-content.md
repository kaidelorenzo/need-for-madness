# Custom tracks, cars and multiplayer sharing

Put stage `.txt` files in `content/tracks/` and custom car `.rad` files in
`content/cars/` under the game's local application-data directory. The application
uses `directories::ProjectDirs` for Windows, macOS and Linux locations. On Linux
this is normally `~/.local/share/need-for-madness/content/` (or `$XDG_DATA_HOME`).
When `race.assets` is configured, its directory supplies `tracks/` and `cars/`
instead. Files are discovered when entering the menu, sorted after bundled
content, and appear in freeplay and lobby selections.

Custom cars must include valid original `stat()` and `physics()` handling data,
not just geometry. Invalid cars are skipped with a log message. Custom stages
use the supported original stage text commands and object IDs. The bundled model
library supplies missing object files; an asset directory can override matching
files in `models/` and original stages in `stages/`. Configured explicit custom
paths remain supported too.

## Car AI preferences

A car can have an optional TOML sidecar beside its RAD:

```text
content/cars/my-car.rad
content/cars/my-car.toml
```

```toml
[ai.role_weights]
racer = 8
focused_racer = 12
aggressive = 0
hunter = 0
ambusher = 0
```

These are relative preferences for automatic menu/freeplay opponent assignment.
Zero excludes that role from automatic assignment; omitted weights default to
one. Values are integers from 0 through 65535, and at least one role must be
allowed. Missing sidecars use neutral weights for every role. Malformed,
unknown-field or unreadable sidecars are errors, not silently ignored settings.

The track still supplies the desired encounter mix. Setup matches those roles
to compatible cars, favoring larger weights and retaining a feasible mix. If
the selected car pool cannot fill that mix, unmatched cars draw from their own
allowed roles. An all-racing pool therefore cannot be forced into combat roles.
Weights do not guarantee a percentage of races in a particular role.
Explicit race profiles and campaign assignments take precedence, including
assignments excluded from automatic selection. Direct configuration launches
retain their existing explicit/default profile behavior.

Built-in cars use the same files in `assets/models/`, such as `formula7.rad`
and `formula7.toml`. Formula 7 and La Vita Crab exclude automatic combat roles;
Masheen strongly favors ambushing over chasing. These are initial authored
preferences, not handling multipliers. Model/handling parsing is unchanged.

The host resolves and shares complete profiles before simulation. Sidecars are
not read during ticks. Custom sidecars are also validated, hashed, transferred
and cached with their car when the host bundles that custom content.

## Track music

Every track has a neighboring TOML metadata file. For example:

```text
content/tracks/my-track.txt
content/tracks/my-track.toml
```

`my-track.toml` must explicitly select an original stage soundtrack:

```toml
music = 8
```

Or provide your own song in the content root and reference its portable key:

```text
content/music/my-song.ogg
```

```toml
music = "music/my-song.ogg"
```

An optional audio sidecar belongs to the **sound file**, not the track:

```text
content/music/my-song.ogg.toml
```

```toml
gain = 0.8 # Linear amplitude: 1.0 unchanged, 0.0 silent, >1.0 amplified.
title = "My Song" # Optional display title; otherwise embedded MOD title/file stem.
```

Missing sidecars use gain 1.0. Invalid or unreadable sidecars are errors; gain
must be finite and nonnegative. Final music gain is `file gain × user music
volume`, so the Settings slider and mute remain local. Reusing a song on another
track reuses its gain. Sidecars are hashed, shared and cached alongside custom
music in multiplayer. Changing gain creates a distinct content-cache entry.

Built-in music uses the identical per-file structure in `assets/music/`, for
example `stage1.mod` and `stage1.mod.toml`. Sound effects use the same optional
sidecar schema and loader; missing sidecars preserve the original WAV levels.
Effect gain is applied before the effects category volume, engine balancing and
spatial attenuation. Java's nominal gain conversion and its qualification are
[documented with the soundtrack](../assets/music/README.md).

Paths are relative to the content root (`race.assets`, or the default `content/`
folder), including when the track is under `tracks/`. A standalone configured
track outside an asset root resolves music next to its stage file. MOD, WAV,
Ogg Vorbis and MP3 are supported. Absolute paths and `..` are rejected. Menu
discovery checks existence and file size; audio decoding happens on a worker
when preparing playback, with a ten-minute / 128 MiB decoded-PCM limit. Native
sample rates are retained and Bevy's mixer resamples during playback. Malformed
audio is logged as a playback error rather than replaced by another song.

The number selects a bundled soundtrack from 1 through 32; it need not match
any stage number. Missing or invalid metadata makes a custom track unavailable
in the menu and causes configured launches to fail. There is no silent song-1
fallback for custom tracks. This requirement also applies when configuring an
explicit stage path outside `tracks/`.

Bundled tracks use the identical format in `assets/stages/1.toml` through
`32.toml`; soundtrack assignments are data rather than a Rust mapping. An asset
root can override those sidecars in `stages/`. Track metadata travels with the
track through lobby sharing. Each client can still mute music, adjust volume,
or explicitly override the soundtrack with `music.stage` in `menu.toml`.

Original `soundtrack(...)` stage commands are not used for music selection.

Sidecars can also define optional `[ai]` encounter data:

```toml
[ai]
roles = ["focused_racer", "ambusher", "aggressive"]
ambush_spots = [[1000, 0, -5000], [2500, 0, -9000]]
```

Roles are independent of car models. Menu hosts resolve and shuffle the roles
once before distributing profiles; explicit `race.ai` overrides the list. All
ambushers using `site = { kind = "track" }` share these canonical-centimetre spots.
The middle coordinate selects road elevation. An unannotated track permits
computed route-ahead ambushes. Limits are 16 roles and 64 spots; unknown fields or
roles fail validation. Metadata and spots use the existing hashed content transfer.
See [AI configuration](ai.md) for available roles and control settings.

## Lobby transfer

A guest's custom car is uploaded over the lobby's existing reliable TCP channel
before readiness. Its portable key contains its BLAKE3 content hash, and the host
validates both geometry and handling. The host chooses the track and freezes the
roster and settings at start. Before gameplay handoff it distributes a package
containing the selected custom files, model library and any directory overrides.
Guests receive and validate that package before loading and acknowledging the
race. This works for both authoritative and casual full-mesh P2P sessions.

No matching local installation or asset directory is required on receiving
clients. They store validated text files in a content-addressed cache under the
platform's cache directory. Identical cached files are verified and reused across
matches. Received data never chooses filesystem roots; absolute/traversal keys,
unsupported file types, invalid hashes and oversized packages are rejected.
Files are written atomically. The package is bounded at 32 MiB, 256 text files
and the selected track's one music file (at most 16 MiB before transfer encoding);
a single uploaded car is bounded at 512 KiB. Oversized content produces a setup
error rather than silently truncating it. Cached downloads may be deleted while
the game is closed; the host sends them again when needed.

Geometry, handling, stage text, music metadata and the selected custom song are
shared before the race. Transfers count partial-frame receive activity toward
lobby liveness, so slow, progressing downloads do not hit the idle timeout.
Binary music uses Base64 in the transfer manifest and a BLAKE3 hash of
the original bytes; cached audio is verified and reused just like text assets.
Receiving clients need no local music file. Custom executables, scripts, textures
and replacement effect sounds are not supported. The ordinary simulation fingerprint
still checks the decoded track, cars, rules and AI on every client before racing.
Configured server/host setup also packages its custom content; lobby uploads are
the mechanism for supplying a guest-owned custom car that the host lacks.

Custom singleplayer campaigns are installed under `content/campaigns/`. See
[campaign authoring](campaigns.md#creating-a-campaign) and the copyable example
for stage order, boss/rival cars, unlocks, messages, song overrides and AI.
