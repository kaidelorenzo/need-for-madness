# Single-player campaigns and freeplay

Choose **Singleplayer** from the main menu, then **NFM 1 campaign**, **NFM 2 campaign**,
or **Freeplay**. All use the same track/car
selection, camera transitions, driving physics and composable AI systems.

NFM1 has four opponents and eleven stages: assets 1–10 followed by 27 (The Mad
Party). NFM2 has six opponents and seventeen stages: assets 11–27. The multiplayer
edition's original campaign mapping, boss slots, mandatory secondary rivals and
car unlock thresholds are the reference:
[xtGraphics.sortcars](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L7055),
[car unlocks](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L5306).

Win the next unlocked stage by racing or wasting to advance. After the result,
press Enter or controller Confirm to open car selection for the following stage,
keeping your car and paint. The final campaign result returns to the main menu;
the pause menu’s explicit main-menu exit always returns home. Previously cleared
stages remain replayable. NFM1 initially offers the first five models, then
unlocks MAX Revenge, Lead Oxide, EL KING, Radical One and DR Monstaa after stages
2, 4, 6, 8 and 10. NFM2 initially offers the first eight models, then unlocks
Drifter X through DR Monstaa every two stage victories. The final party stage
is available after the preceding ten/sixteen stages.

On track or car selection, **Reset campaign progress** asks to reset
the selected campaign. Choose the confirmation button to proceed; **Escape** cancels. Resetting one
campaign preserves the other. Progress is saved atomically in `progress.toml`
in the platform's local application-data directory, independently of race TOML
files. Corrupt, malformed or invalid saves are atomically replaced with an empty
file and both campaigns start fresh. This includes completed-stage counts beyond
the campaign length. Filesystem read/reset failures produce an on-screen error
and prevent automatic saves until resolved.

## Practicing a boss race

Choose **Freeplay**, then use **Race preset** to cycle random
races, NFM1 presets and NFM2 presets. Left/Right or LB/RB select any stage in that preset,
including its boss encounters. All cars are selectable; no save editing or
campaign progress is needed. These races use the exact same preset builder as
campaign races but never award progress. Choose the random preset again for
custom tracks and unrestricted mixed opponents.

Boss and rival car placements follow the original campaigns. Remaining opponents
use reproducible seed-based selection from the appropriate car pool rather than
Java's global random generator. AI roles come from each track's metadata unless the campaign stage overrides them;
there are no car-ID rules in campaign AI assignment. The reserved boss keeps the
last authored role. Ordinary opponents use the same weighted car preferences as
Freeplay, preserving a feasible encounter mix and replacing unsupported roles
when necessary. Explicit profiles can still give any role to any car, including
an ambusher La Vita Crab. Shared ambush spots work with either model. These are
extensions of shared AI and still need gameplay balancing.

NFM1 uses its original five-car grid: the fifth car (normally the boss) starts
at the front center, rather than in the seven-car grid's left-hand slot. This
preset placement is shared by the launch preview, campaigns, and Freeplay presets.
Preset starting positions travel in `race.grid`, in roster order, and participate
in content agreement. An empty grid uses the stage's layout; an override must
supply one `x`, `z`, `yaw` position per car, including bots.

## Car ratings

Car selection displays labeled bars for speed, acceleration, handling, stunts, strength and
endurance, including for custom cars. Ratings are relative to the strongest
built-in value in each category, capped at 100. They derive respectively from
top-gear threshold, summed acceleration coefficients, grip times steering,
air-control coefficients, collision moment and maximum damage. They summarize
handling data; they are not measured lap-time predictions or physical units.

## Browsing and remembered selections

In Freeplay and host lobbies, category buttons switch track categories: **NFM1**,
**NFM2**, **Custom**. **Left/Right** or controller **LB/RB** cycles within the selected category,
including held-key repeat. Car selection has **NFM** and **Custom** categories
with the same controls. Arrows, D-pad and left stick move button focus; Enter,
Space, bottom face button or a mouse click activates a button. The NFM1 final party also
appears in NFM2, and the NFM2 category includes the extra multiplayer tracks.
Campaigns retain their own stage lists and car unlock restrictions.

Categories, track, car and paint choices are remembered only within the current
process. Campaign progress is saved in `progress.toml`; local display/audio/navigation
preferences and nickname use the separate `menu.toml` settings file
for every launch. Reconnect tickets are not saved. An empty category shows a message and cannot start the
previous selection. Received custom content remains cached with verified hashes,
but appears in browsing only for its room or when installed in the user's own
custom-content directory.

Original race presets selected with the Race preset button remain available. Switching to an
incompatible track category clears the preset so custom courses can use the
ordinary Freeplay lineup.

## Creating a campaign

Copy [`examples/content/campaigns/weekend`](../examples/content/campaigns/weekend)
into `content/campaigns/weekend/` in your local game-data directory. Restart or
return to the menu: **Weekend Madness** appears under **Singleplayer**. No Rust
changes or launch config are needed. Custom campaigns use the same picker,
transitions, progress awards and reset confirmation as the original campaigns.

A pack consists of a manifest and ordered stage files:

```text
content/
  campaigns/weekend/
    campaign.toml
    01.toml
    02.toml
  tracks/my-track.txt
  tracks/my-track.toml
  cars/my-boss.rad
  music/my-song.ogg
```

`campaign.toml`:

```toml
id = "weekend"  # Stable save identity; lowercase letters, digits, - and _.
name = "Weekend Madness"
bots = 3
starting_cars = ["2000tornados", "lescrab", "nimi"]
stages = ["01.toml", "02.toml"]
```

Stage filenames are relative to the manifest directory. Track, car and music
keys are relative to the shared `content/` root. Original tracks use string
numbers (`"1"`); original cars use model keys such as `"masheen"`. Custom tracks
and cars use keys such as `"tracks/my-track.txt"` and `"cars/my-boss.rad"`.
Campaign-referenced custom assets are indexed even outside the ordinary
`tracks/` and `cars/` directories. Track scenes still load asynchronously when
selected. A custom track still needs its ordinary music sidecar and custom cars
still need handling data; see [custom content](custom-content.md).

A stage file can be as short as `track = "1"`. A fuller example:

```toml
track = "tracks/my-track.txt"
music = "music/my-song.ogg"  # Or a bundled soundtrack number 1..32.
boss = "cars/my-boss.rad"
rivals = ["king"]
unlock_cars = ["cars/my-boss.rad"]
# Optional explicit pool for the remaining randomized opponents:
opponent_pool = ["2000tornados", "lescrab", "nimi", "king"]

[messages]
intro = "Keep your power up before challenging the boss."
win = "Boss car unlocked!"
loss = "Try another approach."

[ai]
roles = ["focused_racer", "aggressive", "ambusher"]
ambush_spots = [[1000, 0, -5000]]
```

Stages unlock sequentially: the first is open immediately, and winning the next
uncleared stage unlocks its successor and awards `unlock_cars`. Cleared stages
remain replayable. Each stage currently needs a distinct track key within its
campaign. Changing the campaign's `id` starts a separate progress record;
changing its display name preserves progress.

`boss` reserves the last bot slot; `rivals` reserve earlier slots. The remaining
slots are selected deterministically from `opponent_pool`, or from starting cars
plus car rewards through the current stage. Explicit rivals/bosses may use cars
that are still locked to the player. As in the original campaigns, selecting a
boss car yourself removes its duplicate reservation. Campaigns need 1–15 bots;
reserved opponents must fit. An optional manifest `[[grid]]` list overrides
starting positions with one `x`, `z`, `yaw` record per car, player first.

Omit `music` to inherit the track's required song assignment. Overrides begin
when Start race is activated, before the camera animation, and remain selected
through race startup. Supported custom audio formats and bounds are the same as
for track sidecars. Local soundtrack override/mute preferences still apply.

`messages.intro` appears on stage selection. Optional `win` and `loss` replace
the result detail, while retaining the result title, standings and Continue
prompt. Omitted/empty messages use ordinary game messages.

Omit `[ai]` to inherit the track encounter. Short role lists repeat to the bot
count. The boss takes the final role; the remaining roles are assigned among
ordinary cars using their preferences. Use explicit profiles for exact per-slot
behavior. Stage ambush sites
override track sites for this encounter and are included in the race definition.
For finer control, supply one full composable profile for all bots, or one per
bot, using top-level `[[profiles]]` entries:

```toml
track = "1"
boss = "masheen"

[[profiles]]
preset = "focused_racer"
[[profiles]]
preset = "aggressive"
[[profiles]]
preset = "ambusher"
```

Profiles override role-based profile selection; `[ai].ambush_spots` can still
supply shared ambush locations. Profiles support the ordinary goal/controller
configuration described in [AI configuration](ai.md). There is no separate
campaign-only AI scripting engine.

Malformed campaigns, duplicate/reserved IDs and missing referenced assets are
skipped with a file-specific log message. Unknown fields are errors. Limits are
128 discovered custom campaigns, 1,024 stages per campaign, 128 distinct cars per
pool, and 2,048 bytes per message. Only your installed content root is scanned;
received lobby caches do not add campaigns to the menu.

The bundled definitions live in [`assets/campaigns`](../assets/campaigns), with
the same manifest/stage schema and loader. Their track songs and default AI
remain in the shared stage sidecars. Original NFM 1/NFM 2 boss schedules, grids,
rivals and car unlocks are preserved; remaining cars keep seeded selection.

Progress remains a minimal map of campaign IDs to completed-stage counts in
`progress.toml`, for example `nfm1 = 3` and `weekend = 1`. Existing built-in
progress already uses that shape and is preserved without a migration path.
Invalid counts for installed campaigns follow the usual blank-save reset policy.
Display/nickname settings and downloaded-content caches are unaffected.

## Freeplay opponent cars

For a random Freeplay race, open **Opponent cars** from track or car selection.
Each locally available model, including installed custom cars, has an **On/Off**
button. The list uses the usual mouse, arrow-key and controller navigation;
Escape/controller Back returns to the screen you came from. **Enable all** and
**Disable all (solo)** are shortcuts for the whole list. Toggling preserves focus
and scroll position and does not reload the preview.

Six bots are drawn from the enabled models when Start race is activated. Models
are distinct when enough choices exist; smaller pools repeat. The player's
model is excluded when another enabled model is available, but a pool containing
only the player's model permits a mirror race. Disabling everything launches a
solo race. Bots keep their original paint, and explicitly configured AI profiles
are retained. The final roster is ordinary race data, fixed for restarts/replay.

The pool lasts for this game session and is not saved to disk. Downloaded room
cache entries are not offered unless installed locally. Campaigns and campaign
practice presets retain their authored boss/rival rosters; return **Race preset**
to **Random opponents** to edit the pool again.
