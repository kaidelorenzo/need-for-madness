# Windows DX12 investigation, 2026-12-26

The Intel UHD Graphics 620 on an i5-8350U used driver 31.0.101.2141 at
1920×1080, 60 Hz and 125% scaling. The game selected the hardware DX12
adapter. Windows also recorded two access violations in igvk64.dll from an
earlier release executable. The standalone reproduction is described below.

## Stage 1 measurements

These are single runs of the optimized development profile based on 46a393a,
with CPU and GPU tracing enabled. A temporary adaptation of the laptop replay
used local display settings, skipped live settings changes, waited six seconds
in the menu and drove for ten seconds before testing pause and return. It
used separate preferences and a 100-second overall limit. The standard laptop
replay expects different hardware. The shader cache was not cleared.

| Compiler | Scene | HDR | MSAA | Menu FPS | Driving FPS | Driving p95 interval | Median driving GPU time |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: |
| Static DXC | 1920×1080 | On | 2× | 43.5 | 38.7 | 38.7 ms | 23.4 ms |
| Static DXC | 1920×1080 | Off | Off | 58.5 | 44.9 | 35.8 ms | 20.0 ms |
| Static DXC | 960×540 | Off | Off | — | 57.2 | 22.1 ms | 11.4 ms |
| FXC | 1920×1080 | Off | Off | 2.8 | — | — | — |

FPS uses the reciprocal of the mean application frame interval. All reported
driving and menu samples had focus. The half-resolution comparison used the
original timeout and its menu lost focus. The native rows used the revised
timeout. GPU samples are grouped by collection time. These measurements do
not establish release performance or actual display presentation cadence.

## Findings

- A first DXC preview with defaults lost focus and failed at 30 seconds while
  pipelines continued to finish. Later focused DXC previews took 9.5 and 8.9
  seconds with the revised timeout. Both completed launch, pause, resume and
  return. A successful replay checks control flow but cannot verify every
  visible loading frame.
- FXC with defaults went 30 seconds without completing another pipeline.
  With HDR and MSAA disabled, compilation continued for 86.4 seconds before
  the preview was ready. The transparent pass alone exceeded 200 ms on
  several sampled slow frames. Both FXC runs hit the replay time limit.
- Keep DXC for this adapter. The comparison changes the compiler, so it
  cannot distinguish static versus dynamic packaging of the same DXC version.
- At native resolution, median GPU time exceeds the 16.7 ms refresh budget
  even with HDR and MSAA disabled. Main schedule work averaged 9.2 ms with
  defaults and 7.6 ms with both disabled. Investigate ground shading and
  overdraw first. Ground passes were prominent in slow-frame GPU samples.
  Compare each effect independently before changing graphics defaults.


## Ground and compiler follow-up

A second temporary probe timed the field and layer-zero GPU spans on every
sample. All rows below used native 1920×1080, HDR, 2× MSAA, DX12, a five-second
menu hold and ten seconds of Stage 1 driving. WGPU_DEBUG=0 allowed shader
optimization with validation left at its development default. Statistics
cover focused driving only. Each row is one run. The earlier runs used
different tracing and shader settings, so compare within this table.

| Compiler and change | FPS | p95 interval | Median GPU | Median field + layer zero |
| --- | ---: | ---: | ---: | ---: |
| Static DXC, normal | 33.4 | 40.2 ms | 27.04 ms | 10.25 ms |
| Static DXC, unlit field | 41.0 | 36.5 ms | 21.08 ms | 6.18 ms |
| Static DXC, unlit early track materials | 40.3 | 36.1 ms | 21.15 ms | 7.40 ms |
| Static DXC, both unlit | 40.8 | 30.4 ms | 18.66 ms | 5.75 ms |
| SDK DXC, normal | 34.4 | 39.2 ms | 26.37 ms | 11.47 ms |

The final column is the median of per-sample sums. Layer zero includes some
backdrop draws. The road paint span is separate. Two additional baseline
runs lost focus and were excluded. The unfocused debug run still verified
that preview preparation could complete after 36 seconds.

The field is one textured rectangle and four distant quads in a race.
The game bakes decorative patches into a texture at load time. Both the
field and early road batches use StandardMaterial. The probe only changed
the unlit flag on the field material or the early track materials in
track_geometry.rs. It preserved geometry, ordering and texture resolution.
The savings point to per-pixel shading cost. Unlit surfaces lose the sun,
sky fill and car shadows. The shipping renderer keeps those effects.
The next experiment should isolate shadow sampling from the rest of the
lighting, comparing near-car shadows, fog and the preview fade. Even both
unlit surfaces left the median GPU time above the refresh budget.

The SDK run loaded Windows Kits 10.0.28000.0 x64 dxcompiler.dll version
1.9.2602.17 via the process search path. The application still linked
static DXC. This checks runtime selection only. Both DXC options completed
the replay. FXC loaded d3dcompiler_47.dll and stopped making pipeline
progress for 30 seconds with 32 outstanding. The preview failed and the
window was closed. The earlier FXC replay logs show a test timeout panic
followed by a second panic during thread-local teardown. Those runs cannot
establish a DX12 driver crash.

## Lightweight shader trial

The retired `lightweight-ground` feature used diffuse sunlight, directional shadow
sampling and ambient light on the early ground batches. It kept the standard
material input, unlit paint, fog, display transform, texture, mesh, and depth
order. It omitted specular reflections and the general clustered lighting loop.
The blended preview fade and other scene materials kept their original shaders.

Four alternating Stage 1 runs used the same DX12 settings and temporary
measurement harness described above. All driving samples had focus.

| Run | FPS | p95 interval | Median GPU | Median field + layer zero |
| --- | ---: | ---: | ---: | ---: |
| Lightweight 1 | 43.8 | 37.5 ms | 19.94 ms | 6.41 ms |
| Standard 1 | 38.4 | 38.8 ms | 23.86 ms | 9.93 ms |
| Lightweight 2 | 43.8 | 37.0 ms | 19.85 ms | 6.70 ms |
| Standard 2 | 39.6 | 38.3 ms | 23.22 ms | 10.12 ms |

The trial saved about 3.6 ms of median GPU time on average. Slow frames
remained well over the 60 Hz budget. Following reports of visual artifacts,
the experiment was removed to keep ground lighting consistent with other materials.

Before explicit race warmup, the preview exercised most of the first race's render pipelines.
On the first lightweight run, 55 pipelines had finished before leaving the
menu. Three more finished during race startup, taking 1.88 s. The repeat
took 48 ms for race graphics. Preview preparation took 29.6 and 9.4 seconds
respectively. The driver cache was left intact. These are observations of
the whole pipeline cache, not counts of unique shader source files.
The UI reports current pending work, which can increase as assets arrive.

## Race pipeline warmup

Tracing the DX12 pipeline cache on Stage 1 showed 55 entries at menu readiness,
three more car shadow passes at launch, the navigation arrow at countdown and
an alpha-blended dust pass while driving. The covered preview now includes
the car in shadow rendering, draws one transparent dust mesh and queues the
arrow for the active UI target format. It restores culling and removes the
temporary mesh when preview preparation ends.

| Replay | Pipelines at menu readiness | Preview preparation | Race graphics preparation |
| --- | ---: | ---: | ---: |
| Stage 1, native HDR 2× MSAA | 60 | 8.0 s | 51 ms |
| Stage 26, native HDR 2× MSAA | 65 | 8.9 s | 55 ms |
| Stage 1, half-resolution SDR, MSAA off | 60 | 8.2 s | 35 ms |

No further entries appeared through launch, countdown, driving, pause and
return in these three replays. One ordinary UI pipeline appeared after the
SDR replay signaled completion. The driver cache was left intact. These runs
check when pipelines were requested. Cold startup cost and coverage for
other materials, effects and settings remain unmeasured.

## Native SDR shadow filtering, 2026-12-28

The release game ran `examples/races/offline.toml` (Stage 26, four bots)
for 110 seconds per run at fullscreen 1920×1080, 60 Hz, HDR off and MSAA
off. The player supplied no driving input. Both runs used DX12,
`WGPU_DEBUG=0` and `RUST_LOG=warn,nfm_game::display::performance=debug`.
The table uses the last twelve five-second FPS reports and the last thirty
two-second reports for each timing metric. Each p95 column is the median
of the reported window percentiles.

| Shadow filter | Median FPS | GPU samples over 16.67 ms | GPU p95 | App interval p95 |
| --- | ---: | ---: | ---: | ---: |
| Gaussian | 48.1 | 1114/2079 (53.6%) | 18.5 ms | 37.7 ms |
| Hardware 2×2 | 50.7 | 384/2446 (15.7%) | 17.1 ms | 37.8 ms |

The hardware filter keeps the existing shadow map, lighting and fog, with
sharper shadow edges. GPU budget misses decreased in this comparison.
Long app frame intervals persisted. One run per configuration cannot
establish sustained 60 FPS or performance on other tracks.

A follow-up run with the hardware filter, `WGPU_BACKEND=vulkan` and
adapter logging enabled measured 56.6 median FPS, 160/3382 GPU samples
over budget (4.7%), 16.1 ms GPU p95 and 21.5 ms app interval p95 using
the same windows. The override applied only to the test process.

## Single-sun ground shader, 2026-12-28

The same Stage 26 setup and reporting windows were used for consecutive
release comparisons with adapter logging enabled. Both builds used hardware
2×2 shadow filtering. Each pair ran the previous executable first and the
specialized ground shader second. The driver cache was left intact.

| Backend and ground shader | Median FPS | GPU samples over 16.67 ms | GPU p95 | App interval p95 |
| --- | ---: | ---: | ---: | ---: |
| Vulkan standard | 57.2 | 472/3389 | 16.9 ms | 21.1 ms |
| Vulkan single sun | 60.0 | 33/3533 | 14.5 ms | 19.8 ms |
| DX12 standard | 50.0 | 303/2415 | 16.9 ms | 38.3 ms |
| DX12 single sun | 60.0 | 0/3432 | 14.0 ms | 18.7 ms |

The final DX12 five-second means ranged from 59.7 to 60.1 FPS. An earlier
DX12 run with the new shader measured 59.9 median FPS with a low of 55.1.
The first Vulkan run had a long startup interruption of unknown origin and
measured 59.1 median FPS in its final minute. GPU timestamps cover sampled
render work only. Occasional longer app frames remain, and this stationary
test does not cover active driving, other stages or display presentation.

The offscreen ground comparison passed on DX12 and Vulkan with a tolerance
of two byte values per RGB channel against the standard shader. See
[rough-road presentation](../rough-road-presentation.md) for the shader
assumptions and test coverage.

## Windows crash evidence

The two older 0xc0000005 faults were in igvk64.dll. The Intel adapter
reported Vulkan 1.3.215. A Vulkan replay of the current development build
also exited with 0xc0000005 immediately after adapter selection. Using the
Khronos validation and LunarG API dump layers from SDK 1.4.370.0, the last
call entered was vkCreateDescriptorPool. The preceding empty descriptor set
layout succeeded. No validation error appeared before the access violation.

A standalone Rust test using ash and validation reproduced this outside
Bevy and wgpu. Create a Vulkan 1.3 instance, an Intel logical device with
one queue and an empty descriptor set layout. Then create a pool with
FREE_DESCRIPTOR_SET, maxSets 64 and no pool sizes. This failed with the
same exception. Repeating in a separate process with one uniform-buffer
descriptor succeeded. Reserving one sampler instead, as in the upstream fix,
also succeeded. With Khronos validation enabled, both variants allocated and
freed all 64 empty sets. The extra descriptor was unused. This test changed
only the standalone pool.

The [1.3.215 registry](https://github.com/KhronosGroup/Vulkan-Docs/blob/v1.3.215/xml/vk.xml)
marks poolSizeCount optional. The [Vulkan specification](https://docs.vulkan.org/refpages/latest/refpages/source/VkDescriptorPoolCreateInfo.html)
allows a null pPoolSizes pointer at zero. This matches
[wgpu issue 9845](https://github.com/gfx-rs/wgpu/issues/9845) and the
[upstream workaround](https://github.com/gfx-rs/wgpu/pull/10124).
The published wgpu-hal 30.0.1 and 30.0.2 omit the reservation. The workspace
pins wgpu and wgpu-types to the [official v30 backport](https://github.com/gfx-rs/wgpu/commit/b658cd09d1bbf66c65bd7cdcbd74647982ed9930)
immediately after the 30.0.2 tag. Remove both pins together when a compatible
release includes the fix, refresh the lockfile and repeat the startup checks.

Both the initial local backport to 30.0.1 and the official Git revision
created a Vulkan device on the UHD 620, then created and dropped 128 empty
bind groups with Khronos validation enabled. Neither reported validation errors.

The patched development game reached the Vulkan menu preview and an offline
Stage 1 race on the UHD 620. With the backend override removed, the same
binary selected DX12 and reached racing. Each run used the existing local
display settings and `WGPU_DEBUG=0`, ran for seven seconds after graphics
readiness and closed normally. These short checks cover startup and frame
submission. They do not measure sustained performance or visual quality.

The older ucrtbase.dll 0xc0000409 event has no recorded cause here beyond a
[fail-fast termination](https://learn.microsoft.com/en-us/cpp/intrinsics/fastfail).
