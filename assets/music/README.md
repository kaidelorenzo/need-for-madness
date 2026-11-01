# Original soundtrack inventory

Extracted unchanged from the pinned reference’s `OBJ/music/stageN.zip`.

Playback renders one complete resolved tracker timeline before looping the PCM.
Intentional pattern delays are part of the song, not loop boundaries; using the
player's per-row loop-count limit truncated stage 4 to its opening three seconds.
Regression tests decode every bundled stage through the production renderer.

Per-file playback gains are configured in [mixing.toml](mixing.toml), including
menu songs. They multiply the user's music volume without rewriting samples.
Values currently remain unity; translating Java's renderer-specific integer
gains requires calibration rather than copying the integers into a linear gain.
Custom music uses the [same gain schema](../../docs/custom-content.md) in an
optional sidecar beside the audio file.

| Stage | Archive entry | SHA-256 |
| --- | --- | --- |
| 1 | `stage1.mod` | `5d5f54202444411c151c84856f8945bbbefaec3242426aef2b76a54a3b985168` |
| 2 | `stage2.mod` | `92e494627361c2870f73ce36f94ccc8ab7558b312b451f89182a3f4f12ffb865` |
| 3 | `stage3.mod` | `23e21e53a1a0b0a8f9336f945fe8dec357b9a580f545d7df58c334550351f974` |
| 4 | `stage4.mod` | `d9cfff820de127c0110b8e9439d6c6d48df74240d290e2b03c284740e33d4553` |
| 5 | `stage5.mod` | `bab891e0812fcc57fd24b48500c91beafd7d5c500c112d4e3f1f7044110b3bc9` |
| 6 | `stage6.mod` | `3f84ddb2e380fd4bb6ea2a4b6d35befa441956d095e58f5e83020907ecfa5b0c` |
| 7 | `stage7.mod` | `a685c5e156085819e7783b3d57b62d4444f39a5db73b496f51e5ee9eda8e6008` |
| 8 | `stage8.mod` | `5a76a116b2ee3522a2228e53dcd8b3d49aad17d3a662cecb8c47a0728f4e05bc` |
| 9 | `stage9.mod` | `34cbe140c0ffb3530a9474a7f6a3fd673673e4603e10515ce04b59198b7e228e` |
| 10 | `stage10.mod` | `7f7c0d45b49b1ae87e289d644a8f8aacb3d79c08c74b5c7091ba3108110139ba` |
| 11 | `ufo_tune_nfmMix.mod` | `2b5b26521d5dc5b909bd32b97922d67d60378d6d0978c265b9fce493ee8b9d28` |
| 12 | `ascender_-_overscan_nfmMix.mod` | `a6f79930be0f20be0980981a3601237950dab334b7e1c0e2f93afaa1084cef66` |
| 13 | `ability_nfmMix.mod` | `56085440d8e55208d11b9c407ca8297401b53abbe6a67c08a3e865f80b04d847` |
| 14 | `einstein_-_music_nfmMix.mod` | `1473a6535eb046c02501a11fcef2f371d760be63a2c99f6fd8ca38aed51b3aa6` |
| 15 | `warez_by_night_nfmMix.mod` | `a9dd4043eeb2eb7c2288dad727e0d73144346a43456a89a308ed35ea39fd9f38` |
| 16 | `gina_nfmMix.mod` | `f57d15194cd6c89bea2bfa6c49ef5b9617648b17ce6cd56b9a2ef65c9e6ba069` |
| 17 | `UPRISING_nfmMix.MOD` | `2c3d945a0cb0390fb003b0edc244793a48f73f6ebfafb5d7ce9a517e68f7af17` |
| 18 | `k7_game_nfmMix.mod` | `c8fe13aa3253cf978e81d501e1e16e68b1f1f19cf6d395866cc4bfd1ae415694` |
| 19 | `adrenochrome_nfmMix.mod` | `bb090d03367e3c790df40f6b10b3be5784d6f45640be4e4d4d5d5a47bbf58099` |
| 20 | `fleshbrain-sauron_nfmMix.mod` | `67a537a0f40fcd2001a84f64fdd9b04cffd3618d60fb31c2e9f9ee1a314e2453` |
| 21 | `hiredguns_static-05_nfmMix.mod` | `d7a4c00d505cadf23a98451353de706531fd6151397bae0f0d19be8d27de645c` |
| 22 | `winds_nfmMix.mod` | `8522514987a4f3065ac60a6b7728948558bab28af81702046d135718b283bab7` |
| 23 | `popcorn-12_nfmMix.mod` | `a272143bdacb37d0ad7c0874444c0122d57b7e9754a7fafd46e8a67144185e66` |
| 24 | `ultrabass_nfmMix.mod` | `182c0b0690ddc7e96e0e97c65f73e6a0455574deb5888a37594c5ae3657ee446` |
| 25 | `ektoplasmomatic_nfmMix.mod` | `98839c1ad42031a2da26d301c24d2e1acc57a338e9e4dfb29cf0a26082efad24` |
| 26 | `SHADOWRUN_nfmMix.mod` | `9d94f7b396af291c1068095912bc9a35ec3cf36f433e4acc836728ed9983b728` |
| 27 | `stage27.mod` | `0ca5dd076eff794f939225352d8c7cf3310646abfa31cbcdbed2697ee5485262` |
| 28 | `the_logic.mod` | `ad6b4749405a4246b78814a20dbf0ecb273199c8fd6f8a2bc6f03ec90072c311` |
| 29 | `jensz.mod` | `53b4fe6f41c144313695d1eb8e9365d47a03585abcdc296bdf33795813dda047` |
| 30 | `quake.mod` | `8a01a090661d07318ebb1e23d0d48828515f427503e4bf88e1e59cd107c67736` |
| 31 | `love.mod` | `108ae63cb2f08e7b70040a90a35709be7f274b8df931c97b877d85353cc0b7dd` |
| 32 | `ROZ_Shuffle.mod` | `cba2758b41d8b4e3c00ef33856d6708c866929ce6fb565ea7e9f253ecdb2b394` |

## Menu music

The original `xtGraphics.intertrack` uses `OBJ/music/interface.zip`. Its
`interface.mod` entry is extracted unchanged and is the default play-type screen
theme (`interface` in config).
Embedded title: `arcane`. SHA-256: `506389936c54c9b1ecfa82702a8ad2d122a6db119afb39423f67afaa47179b8a`.

The interface module retains its original silent opening pattern (about 6.4
seconds at the module tempo); the decoder does not trim or rewrite it.

The separate original selection themes are extracted unchanged from
[`edisontrent1337/need-for-madness`](https://github.com/edisontrent1337/need-for-madness/tree/411e14edf83db5fe876f78578d355041cc2e9212/src/resources/music).
That older game archive supplies the themes absent from the multiplayer archive;
its `GraphicsPanel.java` loads `cars.zipo` and `stages.zipo` for these screens.

| Screen | Source archive / entry | Embedded title | SHA-256 |
| --- | --- | --- | --- |
| NFM1 car selection | `cars.zipo` / `cars.mod` | `Select YO Caar` | `c25dc4b0c56d11e0dd60e434ae6cfed4d9e13ff79cf548e630c2237439da0040` |
| NFM1 track selection | `stages.zipo` / `stages.mod` | `Track Select` | `7e73ac49c429a849cc88426ec97945d7a542d981f046be001cf3d317f7985fd0` |

Address entry keeps the main-menu theme. Nickname entry keeps its parent screen's
theme. Changing the selected car or stage does not restart the selection music.

### NFM2 selection themes (defaults)

Extracted unchanged from the NFM2 modules retained in the Extended archive's
[`classicmusic`](https://github.com/HopeAero/nfm/tree/ff68e42fe48bf542d0a86531dca435ceb5364685/ext/data/Files/classicmusic).
This directory contains the original 17-stage soundtrack, separate from Extended's
career music. The NFM2 stage module also matches the copy in the S7 v1 archive.

| Bundled file | Source archive / entry | Embedded title | SHA-256 |
| --- | --- | --- | --- |
| `nfm2-cars.mod` | `cars.radq` / `cars_nfmMix.mod` | `Select YO Caar` | `8d96b2238e3d2e6a253e945dc3ea8529fa97597152744234a4643e839d8b7328` |
| `nfm2-stages.mod` | `stages.radq` / `red_dream_nfmMix.mod` | `red dream` | `51e1faff0b40e58afe2f1b171117d40c37fe281ad944bfc94680468bcd0c5ef1` |

The optional NFM2 Extended main-menu theme is extracted unchanged from the same pinned archive's
[`music/menu.radq`](https://github.com/HopeAero/nfm/blob/ff68e42fe48bf542d0a86531dca435ceb5364685/ext/data/Files/music/menu.radq).
Its entry is `rallychamp-start.mod`, embedded title `start`, bundled as
`nfm2-menu.mod` (config key `nfm2_menu`). SHA-256:
`98c3416c9244f9f3ee93bbe5eb2a119f54540366a053b334bd84e802cb4795cd`.
This is the NFM2 Extended main-menu theme; it is separate from multiplayer's
`interface.mod` and the original NFM2 car/stage modules.
All six bundled menu modules can be assigned independently to any menu screen
through `client.music` (see the project README).
