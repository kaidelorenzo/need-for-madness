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

## Seven-car frame pacing, 2026-12-28

The follow-up compared revision `50d395e` with the same shader extended to
raised road artwork and solid opaque track surfaces. Both used native
1920×1080 exclusive fullscreen at 60 Hz with FIFO, HDR off, MSAA off and the
default frame latency. Each build ran four 60-second offline races per backend.
The temporary release probe held accelerate on the human car and followed a
bot with the chase camera. It recorded elapsed time between consecutive
Bevy Last schedules in memory from GO, then wrote samples after the race
window. These are app intervals. They include scheduling jitter and do not
measure scanout or input-to-display latency.

The races used seed 42, 120 Hz physics, six racer bots and the car order in
`examples/races/casual-seven.toml` with no network section. Camera slots were
4, 2, 2 and 6 (zero-based) for stages 1, 19, 20 and 26. Each backend pooled
all four runs. Average FPS divides frame count by elapsed time. Lows are the
reciprocal mean intervals of the slowest 1% and 0.1% of frames, rounded up
to whole samples.

| Backend and shader | Average FPS | 1% low | 0.1% low | Frames over 25 ms |
| --- | ---: | ---: | ---: | ---: |
| DX12 flat ground | 59.06 | 25.26 | 22.76 | 1.91% |
| DX12 extended | 59.02 | 26.22 | 23.59 | 1.93% |
| Vulkan flat ground | 58.78 | 38.28 | 31.14 | 0.57% |
| Vulkan extended | 59.06 | 39.42 | 33.88 | 0.40% |

With at least two opponents projected into the camera view within 40 m of
the subject, the extended shader measured 57.92 FPS with a 25.12 FPS 1% low
on DX12 and 58.52 FPS with a 38.01 FPS 1% low on Vulkan. Each sample covers
about 38 seconds. This count does not test occlusion.

DX12 on Stage 20 varied considerably. Its first extended run averaged 57.06
FPS with 5.32% of frames over 25 ms. A separate back-to-back comparison
measured 58.52 FPS and 2.93% with the original shader, then 59.47 FPS and
1.20% with the extended shader. The table keeps the initial runs. These
results do not establish a consistent DX12 improvement or a 60 FPS lock.

In a separate instrumented DX12 Stage 19 run, 125 of 132 app intervals over
33 ms followed a render sample with more than 16.67 ms in surface preparation.
On Vulkan, GPU work and CPU render preparation were more prominent. Tracing
changes the workload. Borderless fullscreen, a three-frame queue, skipping
the DX12 wait and a CPU sleep limiter showed no consistent benefit, so the
game retains its existing presentation settings.

Windows recorded no Modern Standby transitions during the pooled runs.
Separate Stage 19 checks overlapped Modern Standby and are excluded. After
wake, a fresh minute on DX12 averaged 59.15 FPS with 26.92 and 23.59 FPS
lows. Vulkan averaged 58.96 FPS with 40.28 and 34.79 FPS lows. Both checks
kept focus throughout and are separate from the table.

## Seven-car CPU and GPU profile, 2026-12-28

The same extended-shader release probe ran one minute per row with
`RUST_LOG=error,nfm_perf=trace,nfm_game::display::performance::cpu=debug,nfm_game::display::performance::gpu=debug`.
All three races retained focus. Align the final app samples to the race
frame count and trim four samples at each edge to exclude shutdown.
Times are milliseconds. CPU and GPU work overlap. Surface preparation
includes waiting for the next image. CPU render readiness excludes that
interval and includes graph submission.

| Backend and stage | GPU median / p95 | GPU over 16.67 ms | Main p95 | Render readiness p95 | Surface p99 | App interval p99 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Vulkan 1 | 13.91 / 15.78 | 2.5% | 15.62 | 11.24 | 11.30 | 20.80 |
| Vulkan 19 | 14.06 / 17.41 | 7.2% | 15.59 | 12.57 | 11.89 | 22.29 |
| DX12 19 | 13.02 / 15.66 | 1.4% | 9.79 | 15.69 | 20.62 | 37.01 |

The fixed loop averaged 0.43, 0.52 and 0.39 ms respectively across
29 two-second report means per run. GPU diagnostics returned 3,562,
3,525 and 3,260 timings. App intervals here use the start of the main
schedule. The earlier FPS benchmark samples Last. Tracing changes the
workload and the spacing between these two points can vary considerably.

Each two-second GPU report lists only the four largest passes on its
slowest GPU frame. After skipping the first 125 app samples to avoid
startup overlap, the field or layer zero led 21/29 Vulkan peaks on Stage 1,
23/29 on Stage 19 and 22/29 on DX12 Stage 19. Where both appeared, their
combined median was 7.99, 7.96 and 6.56 ms respectively (29, 28 and 23
pairs). These are peak samples only. Layer zero includes backdrop scenery
and early track batches. Opaque solids led another 11/58 Vulkan peaks.

First separate backdrop and early track timings, then compare field
lighting and shadow sampling independently at native resolution. Measure
opaque scenery separately from cars before changing visibility rules.
Track DX12 surface waits separately from GPU shading costs.

## Track lighting and the 60 Hz deadline, 2026-12-28

Three disposable copies of the seven-car Vulkan probe used the same Stage 19
camera, seed, settings and full minute from GO. Only the embedded track
shader differed. The field already bakes decorative patches into its texture.
The diffuse trial used 0.45 times sky fill plus Lambertian sunlight and kept
car shadows. The flat trial used the authored base color directly, dropping
light and shadow response on the affected surfaces. Both kept fog, texture
sampling and the display transform. The shader also covers raised artwork
and opaque track solids. This comparison does not isolate the field.

| Track lighting | Average FPS | p99 interval | 1% low FPS | 0.1% low FPS | Within 1/60 s |
| --- | ---: | ---: | ---: | ---: | ---: |
| Current | 57.29 | 23.16 ms | 40.22 | 35.69 | 32.37% |
| Diffuse | 59.40 | 22.39 ms | 42.56 | 37.96 | 47.98% |
| Flat | 60.05 | 19.43 ms | 45.57 | 29.42 | 51.90% |

The target is a nearest-rank p99 app interval at or below 16.67 ms.
The 1% low averages the slowest intervals before taking the reciprocal.
One 64.95 ms interval hurt the flat trial's 0.1% low. These are single
runs. Two Stage 1 comparisons lost focus and were excluded.

In a separate instrumented flat run, GPU p99 was 15.95 ms across 3,591
samples, with 0.4% above budget. The main schedule's start-to-start p99
was still 20.51 ms. In a diffuse trace, one 266.95 ms interval overlapped
159.83 ms of surface preparation and the next 100.87 ms of render
readiness. The main schedule took 4.50 ms. GPU timings alone cannot
account for app pacing. Actual display cadence needs presentation timestamps.

## Fog and track draw distance, 2026-12-29

Three consecutive one-minute Stage 19 runs used the same seven-car Vulkan
setup and the current lighting shader. All retained focus and avoided
Modern Standby. The camera initially uses a default track. Race setup
replaces that fog with Stage 19's 51.2–320 m range and 235/255 opacity.
Both short-range trials used 48–160 m and full opacity at the endpoint.

| Trial | Average FPS | p99 interval | 1% low FPS | Within 1/60 s | Pack 1% low FPS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Stage fog | 56.92 | 23.05 ms | 41.21 | 29.39% | 40.86 |
| Closer fog | 56.64 | 23.00 ms | 41.37 | 28.63% | 41.41 |
| Closer fog and culling | 58.03 | 23.07 ms | 39.87 | 39.09% | 39.16 |

The trial hid static track batches whose nearest world-space bounding-box
point exceeded 160 m from the camera. It left the field, raised relief,
sky, separate checkpoint artwork and cars alone. At the 3,000th update,
361,329 of 560,439 batch checks (64.5%) exceeded the cutoff. Some were
already outside the camera frustum, so this fraction does not measure
draw calls saved. With one run per configuration the small average gain
is uncertain. Neither change improved p99 enough to justify reducing
visibility. The game keeps its authored fog and existing draw distances.

## Which frames were slow on Vulkan, 2026-12-29

Per-frame trace output distorted the seven-car Stage 19 result. Even with
GPU queries disabled, 31 of the 33 worst Last intervals were followed by
an interval under 14 ms. The temporary release probe therefore buffered
timestamps on one monotonic clock until the end of each 60-second race.
It sampled main schedule boundaries, render preparation, graph submission
and the end of Bevy's Render set after the present call. No GPU queries or
per-frame logs ran. Both trials retained focus and avoided standby.

| Track shader | App FPS | App 1% low | App p99 | Render interval p99 | Render 1% low |
| --- | ---: | ---: | ---: | ---: | ---: |
| Current | 58.34 | 40.64 | 23.22 ms | 22.53 ms | 42.29 |
| Flat trial | 60.05 | 46.03 | 19.79 ms | 18.18 ms | 52.58 |

App intervals use Last as above. Render intervals measure consecutive
returns from the Render set on the CPU. Neither measures display scanout.
The last three app intervals lacked a complete following render sequence,
leaving 3,498 and 3,601 paired intervals. Each render interval was split
into consecutive regions. For each of the slowest 1%, identify the region
with the largest increase over its own median for that run.

* Current lighting: 33/35 led by the region bracketing prepare_windows.
  That region averaged 14.52 ms in the slowest intervals versus 9.13 ms
  overall, accounting for 5.39 ms of the 6.50 ms mean increase. The
  fixed simulation loop averaged 0.45 ms in those intervals.
* Flat lighting: 6/37 led by window preparation, 28/37 by the region
  between window preparation and rendering, and 3/37 by graph submission.
  The middle region averaged 4.94 ms in the slowest intervals versus
  3.43 ms overall. It includes queuing, sorting and preparing resources.

The renderer overlaps game updates. Matching each app start with the
preceding Render return on the same clock showed that 30/35 of the
slowest paired app intervals with current lighting followed render
intervals over 20 ms. Only 4/37 did in the flat trial. This also explains
why app and render lows differ.

Window preparation includes acquiring the swapchain image and can overlap
other work. The comparison implicates GPU load and image availability,
but cannot separate GPU execution, driver scheduling and refresh waits.
Measure GPU completion and actual display times alongside these intervals
before changing presentation policy. The flat shader also loses track
shadow response and remains an experiment.

## Displayed frames and CPU preparation, 2026-12-29

Three one-minute Stage 19 Vulkan races used the same seed, camera, seven
cars and native 1920×1080 exclusive fullscreen at 60 Hz with FIFO, HDR off
and MSAA off. Each remained focused and outside Modern Standby. The release
probe buffered CPU markers in memory and wrote them after the race. It
loaded one track shader per process. No per-frame logging or Bevy GPU
diagnostics ran. The regular game retained its shader.

[PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1)
captured each probe PID with `--v1_metrics --qpc_time --no_track_input`.
The analysis matched QPC to the probe's monotonic clock using precise
Windows file time, checked the offset at both ends and selected presents
from GO through the end of the sample. The two clock offsets differed by
at most 0.001 ms. All three runs reported hardware legacy flip, sync
interval one and zero dropped presents. The table uses Windows-reported
[display change intervals](https://github.com/GameTechDev/PresentMon/blob/v1.9.2/README.md#csv-columns).
These differ from app intervals and do not measure physical panel latency.

| Lighting | Displayed FPS | Display p99 | Display 1% low | Over 25 ms | Mean GPU active |
| --- | ---: | ---: | ---: | ---: | ---: |
| Current | 56.65 | 33.51 ms | 29.78 FPS | 204/3399 (6.00%) | 15.91 ms |
| Matte with shadows | 59.33 | 33.27 ms | 29.94 FPS | 43/3561 (1.21%) | 14.24 ms |
| Flat | 60.02 | 16.93 ms | 55.89 FPS | 2/3602 (0.06%) | 12.19 ms |

At 60 Hz, 25 ms distinguishes a single refresh from a frame held for two.
It is a separate measure from the 16.67 ms p99 target. Display 1% low uses
the reciprocal mean duration of the slowest 1% rounded up. The matte run
still had more than 1% double-refresh frames, so its 1% low changed little
despite 79% fewer long intervals. In the flat run the two long intervals
were near 21.32 and 48.99 seconds. Both had five opponents projected into
view. That alone does not establish a cause.

The matte shader used sky fill scaled by 0.4524 plus Lambert diffuse
sunlight and sampled the game's single car-shadow cascade inside its far
bound. It omitted the view-dependent specular response and retained the
texture, fog and display transform. Flat used authored colors with no
track lighting or shadow response. The changes covered the field, road,
relief and solid track geometry together. No visual parity claim follows
from the timings.

With at least two nearby opponents projected into view, the long-interval
counts were 100/1130, 30/1198 and 1/1230 respectively. The count uses the
latest camera sample at each kernel present, so frames near a pack boundary
can change group. The matte shader still missed 2.50% in traffic versus
0.55% elsewhere.

### GPU completion and image acquisition

In the current run, the six-frame rolling mean of GPU active time was
above 16.67 ms for 145 of 203 long intervals with enough history, versus
688 of 3191 ordinary intervals. Averaging reduces sensitivity to work
being attributed unevenly to consecutive Vulkan presents. Of the 204
long intervals, 166 frames had reported GPU completion more than 0.5 ms
before the prior display time plus one nominal refresh, 28 completed
more than 0.5 ms after it and 10 were within that margin. This estimate
cannot identify a driver's actual latch deadline. Queuing and refresh
timing matter even when a frame is ready early.

Window preparation accounted for the largest increase above its median
in 33/34, 34/36 and 18/37 of the slowest CPU render intervals respectively.
It includes waiting for the next swapchain image. The final region around
presentation averaged only 0.20 ms with current lighting. A long wait
for an image can be a consequence of prior work elsewhere in the pipeline.

### CPU preparation detail

The probe inserted markers between Bevy's ordered render sets. These
wall-clock intervals include scheduling overhead. Work can overlap on
other threads. The last column counts which region increased most over
its own median in the 34 slowest preparation intervals with current lighting.

| Region | Mean ms | p99 ms | Largest increase |
| --- | ---: | ---: | ---: |
| Remaining view preparation | 0.108 | 0.256 | 1 |
| Queue | 0.140 | 0.305 | 1 |
| Sort | 0.066 | 0.156 | 0 |
| Prepare resources | 0.738 | 1.993 | 12 |
| Batch phases | 0.126 | 0.377 | 0 |
| Write phase buffers | 0.638 | 1.579 | 1 |
| Collect buffers | 0.150 | 0.410 | 0 |
| Flush resources | 0.488 | 1.264 | 11 |
| Prepare bind groups | 0.678 | 1.959 | 8 |
| Whole preparation interval | 3.131 | 4.967 | 34 |

Resource preparation, flushing and bind groups led 31/34 slow preparation
intervals. Optimizing sorting is unlikely to recover meaningful time here.
Each shader had one run on one stage. A follow-up should isolate shadow
sampling from material lighting and repeat the pack sections before
changing defaults.

## Track lighting in four seven-car races, 2026-12-29

The release probe selected the game's actual Full, Simplified and Flat
settings. Car shadows and sky scenery stayed on. Full used the sun's
shadow map. The two cheaper modes used projected shadows on all seven cars.
Simplified baked the diffuse light at load time. Flat used the authored
colors. The probe logged the rendering settings and shadow state in memory
and saved them on exit. An extra copy of the original mesh colors during
baking was subsequently removed. This happens before the timed window.

Each mode ran once per stage for 60 seconds from GO, with the same
PresentMon measurement as above. All 12 Vulkan runs stayed focused in
native 1920×1080 exclusive fullscreen with HDR and MSAA off. All reported
hardware legacy flip and zero dropped presents. The clock offsets agreed
within 0.0001 ms. Each offline race used seed 42, 120 Hz physics, six
racer bots and a local driver holding accelerate. The chase camera followed
AI slots 4, 2, 2 and 6 on stages 1, 19, 20 and 26 respectively. Stage order
was 19, 1, 20, 26 and the first mode varied across stages.

| Stage | Lighting | Display FPS | 1% low FPS | p99 ms | Over 25 ms | Mean GPU active ms |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | Full | 59.25 | 29.94 | 33.287 | 48/3554 | 14.67 |
| 1 | Simplified | 60.05 | 58.36 | 17.011 | 0/3604 | 10.41 |
| 1 | Flat | 60.05 | 58.63 | 16.986 | 0/3604 | 10.45 |
| 19 | Full | 58.68 | 29.92 | 33.340 | 82/3522 | 14.94 |
| 19 | Simplified | 60.05 | 58.54 | 16.957 | 0/3604 | 10.42 |
| 19 | Flat | 60.05 | 58.24 | 17.047 | 0/3604 | 10.37 |
| 20 | Full | 58.87 | 29.91 | 33.327 | 71/3531 | 14.77 |
| 20 | Simplified | 60.05 | 58.29 | 17.012 | 0/3604 | 10.46 |
| 20 | Flat | 60.05 | 58.75 | 16.920 | 0/3604 | 10.49 |
| 26 | Full | 58.87 | 29.96 | 33.310 | 71/3533 | 15.63 |
| 26 | Simplified | 60.05 | 58.32 | 17.079 | 0/3603 | 12.58 |
| 26 | Flat | 60.05 | 58.11 | 17.133 | 0/3603 | 12.53 |

Pooling intervals before computing the percentiles gives the following
results. Each low is the reciprocal of the mean of the slowest fraction,
rounded up to a whole number of intervals.

| Lighting | Display FPS | 1% low | 0.1% low | p99 ms | Within 1/60 s | Over 25 ms | Mean GPU active ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Full | 58.92 | 29.93 | 29.74 | 33.321 | 65.22% | 272/14140 (1.92%) | 15.00 |
| Simplified | 60.05 | 58.34 | 57.49 | 17.034 | 67.35% | 0/14415 | 10.97 |
| Flat | 60.05 | 58.31 | 57.80 | 17.057 | 65.04% | 0/14415 | 10.96 |

The strict 16.67 ms threshold splits small variations around a single
refresh. The longest Simplified interval was 18.10 ms. Neither cheaper
mode met a literal 60 FPS 1% low, though both eliminated double refreshes
in these samples. Simplified reduced mean GPU active time by 26.9% from
Full. There is no clear performance advantage to dropping baked shading.
The comparison combines lighting and shadow changes, so it cannot assign
the saving to either alone.

With at least two other car centers projected into view within 40 m, Full
had 96/2171 long intervals (4.42%) and a 29.81 FPS 1% low. Simplified had
0/2267 and 58.67 FPS. Flat had 0/2271 and 58.12 FPS. Stage 19 supplied
1230 Simplified traffic samples and stage 26 only 30. Projection does not
test occlusion. Repeat across seeds and longer sessions before inferring
a guaranteed minimum.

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
