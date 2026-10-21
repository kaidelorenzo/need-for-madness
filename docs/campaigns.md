# Single-player campaigns and freeplay

The main menu offers **Freeplay**, **Single player - NFM1**, and **Single player -
NFM2**, alongside the multiplayer lobby choices. All use the same track/car
selection, camera transitions, driving physics and composable AI systems.

NFM1 has four opponents and eleven stages: assets 1–10 followed by 27 (The Mad
Party). NFM2 has six opponents and seventeen stages: assets 11–27. The multiplayer
edition's original campaign mapping, boss slots, mandatory secondary rivals and
car unlock thresholds are the reference:
[xtGraphics.sortcars](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L7055),
[car unlocks](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L5306).

Win the next unlocked stage by racing or wasting to advance. Previously cleared
stages remain replayable. NFM1 initially offers the first five models, then
unlocks MAX Revenge, Lead Oxide, EL KING, Radical One and DR Monstaa after stages
2, 4, 6, 8 and 10. NFM2 initially offers the first eight models, then unlocks
Drifter X through DR Monstaa every two stage victories. The final party stage
is available after the preceding ten/sixteen stages.

On track or car selection, **Delete** (controller left stick click) asks to reset
the selected campaign. **Enter** confirms and **Escape** cancels. Resetting one
campaign preserves the other. Progress is saved atomically in `progress.toml`
in the platform's local application-data directory, independently of race TOML
files. Unreadable saves produce an on-screen error and are not automatically
overwritten by wins.

## Practicing a boss race

Choose **Freeplay**, then press **F3** (controller View/Select) to cycle random
races, NFM1 presets and NFM2 presets. Arrow keys select any stage in that preset,
including its boss encounters. All cars are selectable; no save editing or
campaign progress is needed. These races use the exact same preset builder as
campaign races but never award progress. Choose the random preset again for
custom tracks and unrestricted mixed opponents.

Boss and rival car placements follow the original campaigns. Remaining opponents
use reproducible seed-based selection from the appropriate car pool rather than
Java's global random generator. Bosses use current racing/wasting profiles;
heavy aggressive bosses prioritize the human. Stage tactics are ordinary profile
data: wasting-oriented stages favor combat, and selected airborne stages prefer
forward loops. These are extensions of the shared AI, not ports of Java's AI
or separate stage-specific driving engines. They still need gameplay balancing.

## Car ratings

Car selection displays speed, acceleration, handling, stunts, strength and
endurance, including for custom cars. Ratings are relative to the strongest
built-in value in each category, capped at 100. They derive respectively from
top-gear threshold, summed acceleration coefficients, grip times steering,
air-control coefficients, collision moment and maximum damage. They summarize
handling data; they are not measured lap-time predictions or physical units.

## Browsing and remembered selections

In Freeplay and host lobbies, **Up/Down** switches track categories: **NFM1**,
**NFM2**, **Custom**. **Left/Right** cycles only within the selected category,
including held-key repeat. Car selection has **NFM** and **Custom** categories
with the same controls. The D-pad mirrors these keys. The NFM1 final party also
appears in NFM2, and the NFM2 category includes the extra multiplayer tracks.
Campaigns retain their own stage lists and car unlock restrictions.

Each category remembers its last selected item. The active categories, track,
car and paint are saved locally in `menu.toml` alongside `progress.toml` in the
platform's application-data directory (normally
`~/.local/share/need-for-madness/` on Linux). Saves use content keys rather than
list positions, so adding files does not shift a remembered selection. Missing
custom files fall back to an available built-in selection. An empty category
shows a message and cannot start the previous selection. Saves are debounced
while browsing and flushed when starting a race or quitting the menu. Deleting
`menu.toml` resets preferences without changing campaign progress.

Original race presets selected with F3 remain available. Switching to an
incompatible track category clears the preset so custom courses can use the
ordinary Freeplay lineup.
