# Broader qualification of direct wheel-pair rotation

**Archived transverse-only experiment.** The `"motion"` model and its evaluation
axis remain removed. The supported options are now `"compression"` and
`"compression_with_stretch"` (the default); see [current response](stretch-response.md).
Commands below describe the historical prototype.

**Historical experiment.** This describes the transverse-only prototype from
`cf25cd6` and its qualification at `cf62d8d`; its mode and example commands apply
to those revisions. The current option retains compression and
[handles its negative domain](stretch-response.md).

The direct-motion model improves the recorded delayed rebounds, but broader
checks find real recovery and AI regressions. It should remain opt-in. The
current compression default is unchanged. These observations use physics from
`cf25cd6`, with the test/evaluation extensions described below; no physics was
tuned or altered during this investigation.

## Existing suite with motion selected

A diagnostic run temporarily changed the default wheel model in `RaceDefinition`,
`PhysicsOptions` and `RaceOptions` to `Motion`, then ran:

```sh
cargo test -p nfm-sim -p nfm-content --no-fail-fast -- --test-threads=1
```

All three files were restored afterward. This is deliberately different from
running the suite under its usual compression default. Explicit compression and
`Step::SOURCE` paths remain source comparisons; passing those is not evidence
for motion-model behavior. Tests of constructors' default values predictably
fail in this diagnostic configuration.

The result was **635 passed, 24 failed, 155 ignored**. Twelve failures concern
default assertions, compression-specific equations/poses or an old alarm fixture
that no longer alarms. Twelve concern changed behavior or broader invariants
that need review. The latter are:

| Test / scenario | Observation with motion | Interpretation |
| --- | --- | --- |
| Checked Stage 17 partial jump | Forecast and actual execution/replay agree, but the resulting reward no longer reaches 98 power with reserve | AI stunt quality regression, not a forecast mismatch |
| Lead Oxide displaced pillar escape | Offset +400, heading 90° fails to clear within eight seconds | Navigation regression; the no-damage assertions still pass |
| Stage 7 first-checkpoint approach | Formula 7 at 21 Hz passes the gate without clearing it, tick 294 | Missed-checkpoint regression |
| Garden admitted repair approach | Tornado Shark at 98 power abandons an admitted repair | Repair execution regression |
| Exact side landing | Remains on its edge after six seconds | Confirmed geometric degeneracy; see the focused sweep below |
| Nearby-angle / heading recovery test | First failure is the same exact 90° pose | Duplicate exposure of that degeneracy |
| Exact vertical-pitch landing | Remains nose-on after six seconds | Same degeneracy on the other axis |
| Side rebound retains tilted partial support | First impact acquires full support instead | Changed contact/flattening behavior; needs qualification |
| First impact / mixed support response | A seeded full first impact changes roll from 25° to 0° | Changed contact/flattening behavior |
| Recovery counter-rotation balance | Accepted control keeps turning instead of reaching the old passive balance | Changed handling, not evidence of rejected input |
| Rebuild centroid preservation | A tested reconstruction no longer preserves the projected centroid within 0.002 cm | Needs separation of floor-clearance correction from inverse reconstruction |
| Strong unequal free channels | One 20 Hz step changes roll by −58.55° from a 20° start | Crosses flat; no longer obeys the source-specific no-overshoot expectation |

The other twelve failing assertions were:

- Default model checks in manifest and rollback tests (2).
- Exact authored weak-turn/strain/compression rules, angular targets and a
  recorded Nimi touchdown target (9).
- A historical ordinary-path fixture expected to reproduce a motion alarm (1).

These were not changed to pass the alternative model. The regular compression
suite remains the acceptance suite for those source contracts.

The motion-default run passes the real-track continuity tests, scheduled roughness
checks, mixed-car and cooperative rollback tests, all recorded-input/content
loading checks, and many other AI cases. The continuity scenarios include
ordinary driving, stage-1 ramp entry, oblique approaches and wall contact at
multiple rates. These results support numerical continuity, not universal
handling equivalence.

## Paired landing and ramp matrix

The existing descriptive report now explicitly includes `motion`, alongside
ordinary and experimental compression. It runs **29,232 rows**: 2,160 independent
Java reference rows and 9,024 rows for each Rust configuration. Each Rust model
covers Tornado Shark, La Vita Crab, Nimi and Masheen at 21/60/120/240 Hz:

- 8,640 controlled cases covering ten poses, different fall speeds/clearances,
  flat ground, both rough surfaces, a 15° slope and a finite edge.
- 384 real model-ramp cases, covering the medium ramp and table ramp, two entry
  speeds, center/edge lines and three starting phases.

All Rust configurations have **zero nonfinite states and zero shared abrupt-motion
alarms**. All authored-ramp cases launch and subsequently make landing contact.
That does not imply equal rebound or good recovery. In the three-second observation
window, experimental compression reaches the report's stable-upright condition in
384/384 ramp cases; motion does so in 243/384. The controlled counts are 5,296/8,640
and 3,692/8,640 respectively. These counts are descriptive: roof/edge cases and
long rebounds do not necessarily need to settle within that window.

### Isolating the recovery failure

A separate six-second sweep uses roll or pitch 85°, 89°, 90°, 91° and 95°,
three headings and 21/120/240 Hz. It reuses the existing stable-upright condition:
half a second near flat, grounded, with low vertical channels and supported
wheel heights.

| Starting angle, either axis | Compression settled | Motion settled |
| --- | ---: | ---: |
| 85° | 18/18 | 18/18 |
| 89° | 18/18 | 18/18 |
| 90° | 18/18 | 0/18 |
| 91° | 18/18 | 18/18 |
| 95° | 18/18 | 18/18 |

At 120 Hz and heading zero, compression settles the exact side pose after
1.48 seconds and the exact nose pose after 1.30 seconds. Motion ends the six-second
window at exactly 90°, touching ground, not capsized, with no airborne-recovery
buttons available. This is not just a slightly different rebound endpoint.

The geometric reason is direct: at that exact alignment the vertical differential
is axial, giving zero transverse turn. Source compression and its minimum response
supply a way out; the replacement removed both. The result calls for understanding
the role of compression in the full response, rather than adding an unexplained
angle nudge or restoring landing-state bookkeeping.

Two explicitly ignored regression tests retain the original recovery requirement
with `WheelRotation::Motion` selected: `motion_model_exact_side_landing_should_recover`
and `motion_model_exact_vertical_landing_should_recover`. Running them currently
fails; they are marked as known experimental-model failures, not weakened to
accept the stuck state. The original compression recovery tests remain active.

## Actual AI races

The reusable evaluation suite now accepts an optional `wheel_rotations` axis and
records the selected model in every result. Absent that axis, each case keeps its
own configured choice. The checked-in evaluation contains **192 paired runs**,
each sixty seconds: two seeds, three rates, both models, eight mixed-pack stages
and eight solo car/stage combinations. This totals 3.2 simulated race-hours.
Both alternatives start with the same configuration, seed, grid, cars and AI.
Random-number consumption can diverge after physics diverges.

The pack stages are 1, 2, 3, 7, 16, 17, 26 and 27. Each has six bots with the same
mix of racer, focused-racer, aggressive and hunter profiles in both models. The
inactive human is placed away from the course. The following counts cover 96 bot
observations per model/rate, after sixty seconds:

| Hz | First lap completed, compression → motion | Total laps | Wasted | Active time below 90% power |
| --- | --- | --- | --- | --- |
| 21 | 62 → 54 | 96 → 81 | 5 → 9 | 52.4% → 56.9% |
| 120 | 62 → 53 | 89 → 77 | 12 → 11 | 55.2% → 46.6% |
| 240 | 39 → 45 | 65 → 63 | 44 → 36 | 51.9% → 47.5% |

Motion improves high-rate power maintenance and some survival counts, but does
not consistently improve pace. Among paired bots completing a lap in both models,
the median first-lap time changes by +1.24 s at 21 Hz, +1.25 s at 120 Hz and
+3.02 s at 240 Hz. This is a conditional comparison, not a whole-population score.

The largest pack completion loss is Stage 7: 19/36 complete a lap with compression,
versus 9/36 with motion. On stages 16 and 26 neither model completes a lap within
the sixty-second window, so those runs cannot establish which finishes faster.

### Solo controls

The solo cases remove traffic: Tornado Shark, Formula 7, Nimi and Lead Oxide use
the focused-racer profile on stages 7 and 17. All **48/48 per model** complete a
lap, and none are wasted. Across paired solo runs, the median first-lap time changes
by +0.69 s at 21 Hz, +1.63 s at 120 Hz and +3.11 s at 240 Hz. This distinguishes
traffic-sensitive failures from a universal inability to race the course.

Resource results remain scene-dependent. At 120 Hz the solo Stage 7 group spends
71.6% → 63.4% of active time below 90% power, but the Stage 17 group changes from
41.5% → 65.9%. Broadly claiming better stunt/power performance would be premature.

## Full-snapshot rollback controls

Eight additional thirty-second pack runs on stages 7 and 17 use seed 0,
120/240 Hz, both rotation models, and `verify_replay = true`. Every tick's
complete snapshot agrees with the GGRS save/load/replay simulation. These are
240 additional simulated race-seconds, separate from the 192 quality runs.
The observed navigation and resource failures are not accompanied by replay
divergence in these controls.

## Reproduction

```sh
# Both models, 192 sixty-second race observations:
cargo run -p nfm-tools -- ai-eval examples/ai/wheel-rotation.toml > ai-results.toml

# Explicit source/compression/motion landing and ramp rows:
cargo test -p nfm-content --test landing_matrix report_landing_comparison_matrix -- --ignored --nocapture

# Exact and nearby side/nose recovery observations:
cargo test -p nfm-sim report_wheel_rotation_edge_recovery -- --ignored

# Known failing motion-model recovery regressions (expected to fail currently):
cargo test -p nfm-sim motion_model_exact_ -- --ignored
```

Landing output defaults to the system temporary directory's
`nfm-landing-matrix.tsv` (and its Markdown summary); `NFM_LANDING_REPORT` can change
that path. The edge sweep writes `nfm-wheel-edge-recovery.csv` there. Race results
include lap times/progress, power, damage, stationary/recovery time, repair
requests, completed repair delays and unfinished requests. They do not impose
identical trajectories across tick rates.

No production default or physics rule was changed by this qualification work.
The next priorities are exact vertical recovery, the changed all-wheel touchdown
response, and the traffic/repair cases. These observations are evidence for
investigation, not justification to tune constants to a score.
