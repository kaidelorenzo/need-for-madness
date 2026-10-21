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
Files are written atomically. The package is bounded at 2 MiB and 256 text files;
a single uploaded car is bounded at 512 KiB. Oversized content produces a setup
error rather than silently truncating it. Cached downloads may be deleted while
the game is closed; the host sends them again when needed.

Only geometry, handling and stage text are shared. Custom executables, scripts,
textures and sound files are not supported. The ordinary simulation fingerprint
still checks the decoded track, cars, rules and AI on every client before racing.
Configured server/host setup also packages its custom content; lobby uploads are
the mechanism for supplying a guest-owned custom car that the host lacks.
