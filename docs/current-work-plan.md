# Laptop performance and driving follow-up

- [x] Stabilize the chase camera at a crawl and through stops.
- [x] Suppress driving particles from stationary cars while preserving impacts,
  hard landings, repairs, and wreck effects.
- [x] Build and record a repeatable release performance suite for this laptop.
- [x] Remove the experimental Mailbox paths and test whether the Vulkan
  startup warmup can be removed.
- [x] Carry durable game performance practices into the shared guidance.
- [x] Reduce offline pause CPU and GPU use while keeping controls responsive.
- [x] Have AI aim for the power cap, including the benefit of stronger stunts.
- [x] Investigate wide AI turns and departures from the main racing line.
- [x] Use VSync with the display's adaptive refresh policy.
- [x] Audit preparation for frame-count-based work quotas. The live Settings
  and scene preparation paths use workers and wait for finished results.
  The HDR cover defers sized uploads until it can resume ordinary scene
  rendering.

The chase camera holds its last travel heading below 0.6 m/s and blends
back into motion tracking through 1.6 m/s. Driving effects use chassis
displacement between simulation snapshots. The regression cases vary
the motion heading during a crawl and inject spinning-wheel skid signals
into a stationary chassis.

AI recharge aims for the 98-point cap and prefers safely feasible
cap-reaching stunts with longer power protection when the active profile
considers the reserve. High-speed cars outside the racing corridor now
aim their initial merge using lateral error. Corners and checkpoints
still bound the target. In 60-second, six-bot simulations with the same
seed, p90 lateral deviation dropped from 15.6 to 11.2 m on Stage 17 and
29.9 to 19.9 m on Stage 26. Stage 17 collected 40 checkpoints instead
of 36, with higher aggregate damage. Stage 26 collected 19 in both
runs with lower aggregate damage. A wider, gradual rejoin threshold
raised Stage 17 damage further, so the narrower correction was kept.
These runs measured racing objectives during grounded motion. The
stunt-ranking change did not alter their sampled outcomes in isolation.

In a paired release Stage 26 run at native 120 Hz, the offline pause
submitted 93 frames in three seconds, down from 349. Sampled main-thread
work fell from 222 to 118 ms per second and GPU work from 593 to 264 ms per
second. Both runs resumed driving and returned to the menu. Online races
and active Settings retain continuous updates.

The pause action now wakes the event loop immediately. In the release
baseline, the update following Resume began within 1.8–3.0 ms and the
menu was ready 33.5–33.7 ms after choosing Main Menu. The prior Stage 26
release runs took about 31 ms and 75 ms respectively. GPU measurements
near Resume still include a few slow samples. The first render sample
reported after Resume includes a frame that began during the idle pause.

Two cold Stage 26 pairs compared the existing Vulkan command-pool warmup
with an otherwise identical release binary that skipped it. Peak menu
readiness was 3.32–4.67 ms with warmup and 7.70–8.36 ms without it. The
MSAA and race-launch windows met 8.33 ms in all four runs. Startup menu
readiness arrived 19–111 ms earlier without warmup. The startup reserve
stays in place for the live flow. FIFO replaces the two experimental
Mailbox overrides and uses the desktop's refresh policy.

The [laptop release baseline](measurements/laptop-120hz-baseline.json)
covers Stages 8, 24, and 26 with the Radeon 780M, Mesa 26.2.7, AC power,
2880×1920 at 100% scale and fixed 120 Hz. It runs menu browsing, both MSAA
and HDR changes, race launch, driving, idle pause, resume, and return.
Outside the pause and its immediate transitions, all 7,094 main-thread
and render-readiness samples and all 6,734 GPU samples met 8.33 ms. The
largest app, render-readiness and GPU samples were 5.79, 5.51 and
8.13 ms. Surface waits are tracked separately from game work.

The repeat recorded no main-thread or GPU overruns in those phases. It
flagged a 9.39 ms Stage 24 menu render frame. One of two focused rechecks
produced a 10.03 ms menu frame. Both arrived 155–159 ms after menu
readiness with no pending pipelines. Render preparation, excluding
surface acquisition, took 8.41 and 9.29 ms. The capture did not isolate
the responsible preparation system. The two focused rechecks recorded
one and five driving GPU samples above budget, peaking at 9.14 ms.
The ground field pass accounted for 3.20 ms of the peak GPU sample.

### Stage 24 timing follow-up

Four further native release replays used AC power and the same
presentation settings, with three shared-cache runs and one fresh-cache
run. One produced an 8.54 ms menu frame 128 ms after readiness. Graph
submission accounted for 6.86 ms and preparation for 1.68 ms. The
previous two menu spikes were in preparation, so timing alone does not
identify a single startup operation behind these events.

Four longer replays with added render-phase markers stayed within
budget from menu readiness through first Settings open. Eight
startup-only replays per build also met budget in that window.
The instrumented run set peaked at 4.41 ms over 710 samples, and the
stock run set peaked at 5.06 ms over 686 samples. These captures
leave the source of the intermittent menu spikes open.

One of 4,549 driving GPU samples exceeded 8.33 ms. That sample took
9.33 ms and was collected about 14 ms after a 74.58 ms surface wait.
Both nearby GPU clock readings were 800 MHz core with 2,800 MHz
memory. The terrain field took 3.55 ms on the slow sample. All
4,435 driving samples with at least one adjacent core reading above
1,100 MHz stayed within budget, with a 7.34 ms peak. The clock
readings bracket GPU sample collection, which is asynchronous.
In the earlier focused rechecks, all six slow driving GPU samples
were collected 11–53 ms after surface waits of 56.74–58.30 ms.
Four additional replays with render-phase markers produced five slow
driving GPU samples, all in one run. They arrived 25–82 ms after a
71.66 ms surface wait while sampled core frequency climbed from 800 to
1,117 MHz. Taken together, the three batches associate all twelve
recorded driving overruns with recovery after a long surface wait.

### Stage 24 render-thread waits and presentation feedback

A second investigation replayed the opening menu at the same native
settings. Sixteen uninstrumented launches recorded one 10.35 ms frame
in 1,445 samples. Sixteen launches with render-phase markers and
direct Vulkan tracing recorded zero in 1,443 samples. Moving Vulkan
events to a bounded in-memory trace reproduced three overruns in
2,395 samples. The moderate overruns spent 6.58 ms in asset
preparation and 7.78 ms in the later Prepare set respectively. An
isolated 92.10 ms frame spent 90.53 ms in the graph submission
interval, while its main native queue submit took 0.19 ms.

Adding render-thread sampling reproduced three moderate overruns.
The render thread was parked in a futex during the longer part of
each captured interval. A separate stack capture located a 6.06 ms
wait in Bevy's multithreaded executor under the camera driver. The
matching Vulkan queue submit took less than a millisecond. The
capture identifies where the render thread waited and leaves the
worker system responsible for the delay open. In a diagnostic run
under CPU load from a release build, two Bevy compute workers woke
the render thread after 5.33 ms in the outer render schedule and
4.52 ms in the camera schedule.

Eight ten-second driving replays also collected Wayland presentation
feedback and GPU core clocks. Fourteen of 9,403 GPU samples exceeded
8.33 ms. Eleven were collected within 110 ms of the end of a
presentation gap lasting at least 66.67 ms. For 9,156 samples, no
presentation interval above 12 ms intersected the window from
100 ms before through 25 ms after collection. Two of those samples
exceeded budget, both in the same replay, at 8.34 and 8.51 ms. The
largest named pass in the 8.51 ms sample was solid geometry at
2.27 ms. The frame samples and presentation feedback use different
reporting paths, so their time correlation is approximate.

A disposable release build can run the Core3d schedule on the render
thread for an executor comparison. Both executors timed out before
menu readiness in a headless compositor. After the display was
unlocked, the native comparison used the same release binary, shared
shader cache, in-memory Vulkan trace, wait probes, and display settings
for both executors. It ran two blocks of 12 launches per executor,
starting and ending with a control block.

| Core3d executor | Opening menu samples over 8.33 ms | Render readiness p99.9 / peak | Graph submission p99.9 |
| --- | ---: | ---: | ---: |
| Default multithreaded | 1 / 2,144 | 6.59 / 9.68 ms | 1.77 ms |
| Single-threaded | 0 / 2,128 | 4.59 / 6.62 ms | 1.83 ms |

The 9.68 ms frame spent 7.43 ms in the extraction-command interval
before the camera schedule ran. The longest graph submission
interval was 2.17 ms. The effect of the executor change on the
earlier long camera-schedule wait remains open.

Both full replays per executor completed Settings, race launch,
driving, pause, resume, and return to the menu. Driving CPU render
readiness met budget in all four runs, with p99.9 of 3.26–3.82 ms for
the default and 3.43–5.40 ms for the alternate. One alternate run
recorded three driving GPU overruns 18–34 ms after a 68.21 ms surface
wait. The comparison favors retaining the default executor until a
test reproduces the camera-schedule wait and demonstrates a reduction.

# Current playtest follow-up

- [x] Investigate AI slowing at the start of 4 Dimensional Vertigo; retain a newly verified approach when another policy changes its first input.
- [x] Fix the reproduced near-ground spinning-top/alternating-wheel behavior and verify the saved ramp and landing cases; playtesting remains.
- [x] Investigate the center collision in the paired half-pipe, including AI obstacle perception and Java behavior; test the supported join and exposed walls.
- [x] Label single-player restart directly and verify multiplayer wording.
- [x] Enlarge the navigation arrow and distinguish forward from backward bearings; verify its rendered silhouette.
- [x] Replace the missing middle-dot glyph before the navigation arrow's Behind hint.
- [x] Use Java's randomized brightness thresholds and asymmetric steps for the stage 26 storm sky.
- [x] Apply the original stage color snap to ordinary track faces, including Dr Monsta’s ramps.
- [x] Track source damage-paint phases and compare them against Java-generated damage fixtures.

Four Dimensional Vertigo opening trace: at 120 Hz several race-goal cars brake near one second. The obstacle policy detects the side of the first small ramp; removing it reduces braking but produces damage in some cars, so the policy cannot simply be disabled. When another driving policy changes a qualified plan's first input, the planning loop now forecasts that actual input and retains the checked prefix only if the original obstacle is cleared. The fast loop still invalidates it for changed motion or traffic. A focused real-track opening test and a passable-ramp/solid-wall pair cover the distinction; see the ignored `report_vertigo_policy_comparison` for comparative measurements.

Neutral flat-ground ten-second landing sweep: 15 Tornado Shark poses at 21 and 120 Hz all settled. A further 120 Hz survey held throttle, steering, or handbrake after landings at multiple speeds and with differing wheel velocities; none reproduced sustained rotation. The report was an actual jump followed by teetering on normal ground until another impact, so these synthetic cases do not rule it out.

Real-track follow-up: the Stage 26 opening produced a real Tornado Shark landing with partial wheel contact and rocking on ordinary ground. In an isolated neutral continuation from that exact 120 Hz state, the 21 Hz run and the 120 Hz run with contact history disabled were flat by the first half-second sample; the default 120 Hz run was still rocking at that sample and flat by one second. This is a lead concerning the accumulated contact probes, not a reproduction of indefinite motion or a direct Java comparison. See the ignored `report_real_track_landing_oscillation`.

The ignored `report_persistent_landing_oscillation` searches 12 seeds each on four original tracks, with a Tornado Shark driven by AI for up to 30 seconds. It found no five-second near-ground rocking episode once already-settled cars were excluded; this does not exhaust player-controlled jump and landing states.

The player has also observed AI cars stuck oscillating on Four Dimensional Vertigo. A 32-seed, six-bot pack survey included Mighty Eight and checked three-second near-ground rotation; the closest candidate moved in a broad circle on all four wheels. This did not reproduce the reported stuck bounce, and occasional contact or yaw changes must not be treated as proof of it.

Spinning-touchdown follow-up: 80 real Stage 26 ramp launches varied roll, pitch, combined trick inputs, duration, and releasing versus holding through contact. All reached contact with rotation underway; none remained in sustained wheel motion and rotation during the last two seconds of the ten-second observation. None were destroyed or race-finished. This narrows the search but does not rule out other jump trajectories or contact states; run `report_spinning_touchdown` for the survey.

Horizontal-spin follow-up: a synthetic Tornado Shark touchdown with a 20-degree pitch, yaw momentum, and opposing per-wheel horizontal velocities reproduced top-like motion on flat ground at 120 Hz for over ten seconds. The corresponding 21 Hz and 120 Hz history-disabled runs settled. The retained probe history previously included the heading difference between free probes and the independently yawed rigid body as though it were wheel deformation. Aligning the horizontal footprints by their best-fit rigid rotation before saving the residual resolves all 59 flagged cases in the 720-case survey, including inverted cases, and retains the previously recorded ramp and delayed-bounce behaviors. `spinning_top_landing_settles_with_contact_history` now checks 21, 120 and 240 Hz with rollback; `report_yaw_spin_landing_oscillation` and `trace_yaw_spin_contact_cycle` remain available for investigation. This is a controlled reproduction, not a recording of the player's exact landing.

Rechecking that exact starting state against the version before the yaw fix clarifies the feedback: the old 120 Hz run never reached the driving-ready latch in 20 half-second samples, and its four horizontal wheel velocities remained unchanged through 9.5 seconds. It rotated another 762 degrees between the seven- and 9.5-second samples. With the fix, the car was driving-ready in 18 of the 20 samples and its heading was unchanged over that same interval. These are sampled results from one synthetic state, not a measurement of all landings or proof that the player's particular spin had the same cause. The fit deliberately cannot distinguish actual deformation that resembles rigid yaw; ramp, landing, and player tests remain important.

Earlier experiments: retaining only vertical probe history removed all 59 flagged survey cases but caused genuine high-rate table-ramp flips in the saved ramp tests. Removing only the infinitesimal planar rigid-yaw component passed the ramp tests and resolved most cases, but left nine flagged cases, including inverted landings. Rotating the saved offsets with the body did not resolve the cycle. Those candidates were not retained; the exact rigid-footprint fit above preserves non-rigid horizontal history without those failures.

Partial-support traction experiment: the captured spin keeps the horizontal wheel velocities almost unchanged because Java's driving/grip latch rarely reaches full support. Applying the existing grip rate to the supported wheels' horizontal velocity differences eliminated all flagged survey cases, but changed multiple repair-race outcomes and invalidated the current rough-ground grip instrumentation. Restricting that response to the fitted yaw component left six flagged cases. These are changes to source logic rather than simple tick scaling; neither was retained. If pursued, partial-support traction needs an explicit design/configuration boundary, focused force and airborne counterexamples, and analysis of those changed race outcomes.

Damage appearance: source-based wear phases and the settled wreck palette are covered, but Java also flashes, jitters, and breaks up planes during destruction. Our transition goes directly to a settled palette, and the overall look has not been qualified by side-by-side rendering.

Loading investigation: Bevy asset loaders and soundtrack decoding run away from the frame loop, and race/preview track geometry is prepared on the async compute pool. Scene installation, car mesh construction, and render-world/GPU preparation still happen around the transition. The existing local flow keeps the preview visible; remote or config launches use a status overlay. A local single sample of `report_race_car_mesh_construction_cost` built seven cars' 26 surface meshes in 1.7 ms; this excludes scene setup, GPU upload and shader compilation, and does not characterize other hardware. Use the existing frame-pacing diagnostics to locate actual stalls before introducing an additional loading screen.

Loading follow-up: the single-player lineup, lobby succession packages and committed race packages are now prepared on workers. A host operation checks the complete room view again before using a package, and rebuilds against a newer view if necessary; a player's selection can change without advancing the room generation. Received lobby packages are decoded, materialized and indexed on a worker; a newer package or launch supersedes the earlier result. Configured multiplayer setup keeps polling its connection while a worker prepares its package. The camera waits for single-player preparation and Escape or the controller Back button cancels it. These workers do not alter the synchronized simulation; the selected seed and completed lineup are included in the agreed race data.

Dedicated rooms now prepare and validate initial content on the shared blocking pool, waking the room task when it finishes. The server checks the room view again before committing a race. When gameplay selections match the already validated options, the server reuses the prepared definition and manifest; otherwise it rebuilds the publication on the blocking pool while continuing to poll the connection. A room being drained waits for an in-progress start to resolve before migration.

Server verification: the game suite passed 326 tests (16 ignored), the all-feature networking suite passed 101 tests (one ignored), and the dedicated-server suite passed 13 tests. Separate held-worker checks cover responsive camera waiting, cancellation, failed loading, changing a room without changing its generation, a loading driver returning to the lobby, and keeping the runtime responsive while content work is blocked. Custom-content handoff was also retested end to end after the server change in both peer and dedicated modes. These checks use headless local sockets, not a physical GPU or cross-device wireless hardware.

Remaining loading considerations: network control channels still serialize and deserialize protocol frames on the polling thread; socket reads and writes themselves are bounded per poll. Bounded bulk-byte serialization replaces per-byte processing, and framing now writes directly into one buffer. For an 8 MiB lobby frame, the ignored `report_large_lobby_frame_codec_cost` diagnostic on the cloud server measured initial median encoding/decoding of 12.0/12.8 ms and later median framed encoding/decoding of 3.0/0.6 ms (10 runs each, optimized dev profile, variable server load). A 24 MiB frame still took 8.6 ms median and 13.3 ms maximum to encode, so very large custom music packages can cause frame drops; fully backgrounding that codec requires ordered, bounded asynchronous framing and careful disconnect/cancellation handling. Scene/entity and GPU asset installation must be profiled on actual graphics hardware. Reading initial settings and writing settings or progress are separate small synchronous filesystem operations; moving writes requires preserving ordering and durability on exit.

Half-pipe investigation: the previous Rust wall fix could catch an inner cap even
when a wheel was supported by the adjoining continuous surface. The correction
recognizes the actual shared support geometry; exposed wall faces still collide.
AI wall queries and wheel sweeps use the same distinction. A Java fixture, a
cap/no-cap comparison at 21 and 120 Hz, and complete-state rollback cover the join.
Diagnostics: `report_halfpipe_ai_wall_queries` and `report_driving_along_halfpipe_seam`.

Damage paint now follows per-face source impact wear instead of inferring it from
vertex displacement. A 36-event Java fixture checks the wear sequence, including
the delayed paint update after squash. Stage snap is applied in source byte-color
space before lighting. These visual changes still need play testing.

# Checkpoint recovery from either direction (driver v60)

- [x] Keep checkpoint collection direction-independent; leave source physics/rules unchanged.
- [x] On a final approach beyond an uncollected gate, aim back through the gate
  from the current position instead of following the authored outgoing road.
- [x] Use the actual collection axis to distinguish an overshoot from a lateral
  displacement on a diagonal incoming road; retain normal route/corner preview.
- [x] Cover both axes/directions, grounded starts, sideways/backwards-facing
  airborne landings and complete-state rollback at 21 and 120 Hz (32 scenarios).
- [x] Qualify simulation/content integration and strict Clippy.

The original predictive controller already recovered through the controlled
cases. This change removes the conflicting underlying route intent; it does not
claim an improvement in lap times. The airborne checks require actual collection
within a bounded ten-second observation, rather than identical paths or a tight
recovery-time target. No new persistent AI state or physics changes are needed.

Verification: **816 passed, zero failed, 230 ignored** across simulation/content
features and targets; the expanded airborne scenarios also pass separately.

# Tactical opportunity systems and behavioral tests (driver v59)

- [x] Base chase admission on current-power capability while retaining existing momentum.
- [x] Share combat aim generation between planning and live steering.
- [x] Require opportunistic ground attacks to have an open approach to contact;
  keep deliberate hunts, aerial attacks and ambush setup distinct.
- [x] Invalidate blocked cached attacks before the next planning application.
- [x] Test paired choices, counterexamples, input-driven moving targets and replay;
  use pack outcomes as comparative diagnostics rather than pass/fail targets.
- [x] Run simulation/content qualification and strict Clippy; record remaining limits.

Verification: **812 passed, zero failed, 230 ignored** across all simulation/content
features and targets. Strict Clippy passes. Reports retain pack/pool pace,
opening health, power exposure and tactical outcomes without quotas.
See [behavioral qualification and remaining limits](ai-tactical-opportunities.md).

# AI runway and outcome contracts (driver v58)

- [x] Keep captured power runways stable through the crest, with tangent continuation.
- [x] Separate staging from a completed/missed run-up and reject out-of-range entries.
- [x] Use existing actuator estimates to choose between equivalent stunt directions.
- [x] Replace incidental refill setup with a controlled pending award/reservation.
- [x] Split strategic pack admission, isolated committed routing and live traffic repair.
- [x] Combine high-/low-power repair episodes with actual awards and replay.
- [x] Verify zero exposure below 80% through a complete lap in all eight stock cases;
  retain common-window pace/damage observations separately.
- [ ] Investigate concrete repair, attack and navigation mistakes from pack traces;
  evaluate offensive effectiveness, progress and resource decisions together.

Simulation/content verification: **763 passed, zero failed, 224 ignored** across
all targets, including rollback. Strict all-target/all-feature Clippy passes.
See [the updated findings and test scopes](ai-outcome-investigation.md).

# AI outcome follow-up (v108)

- [x] Trace all five failures using actual simulation inputs.
- [x] Fix repair deferral after runway capture; verify standing/moving approaches
  and rollback, with a smaller ownership regression.
- [x] Separate remaining failures into optimistic launch admission, missed runway
  execution, first-landing death before repair, and an absent test setup.
- [x] Compare stable-runway counterfactuals without changing physics or thresholds.
- [ ] Isolate ground alignment/speed loss from ramp traversal in Nimi's repair.
- [x] Test runway ownership and crest continuation separately before changing
  the power controller.
- [x] Separate low-power pack admission from committed routing; retain landing risk reports.
- [x] Give the refill reservation test a controlled overlapping starting state.

See [findings and reproduction commands](ai-outcome-investigation.md).

# Production contact history (v108 / wire 147)

- [x] Add default-on shared `contact_history` race flag; remove negative compression
  and the old wheel-response setting without compatibility handling.
- [x] Store centered trajectory residual per car in integration snapshots, forecasts
  and digests. Clear it on repair, pose discontinuity or support-layout change.
- [x] Separate query/rigid wall sidedness; constrain eligible rigid crossings while
  preserving source surface ownership and traversable half-pipe joins.
- [x] Report rigid-wall contact to forecast/AI safety rather than only moving the car.
- [x] Verify runtime state replay/lifecycle, GGRS and all eight fingerprint policies.
- [x] Finish the full workspace and descriptive matrix qualification; compare AI
  failures against the preceding branch before classifying regressions.

The full workspace run reports **1,292 passed, five failed, 241 ignored**. All
five failures are active AI power/repair outcome checks: two already failed on
the previous branch, three newly regress, and one old failure now passes.
The 29,232-row landing matrix (9,024 contact-history scenarios) has no motion
alarms. All game/menu/rendering, GGRS, protocol, networking and server targets pass.
The eight replay fingerprints cover the new flag, and independent Java fixtures
remain unchanged. See the AI qualification table in the model notes.

See [the implemented model and constants](contact-history.md). The older sections
below describe historical experiments rather than current defaults.

# Probe candidate diligence (v107, diagnostics only)

- [x] Compare periodic/gradual/continuous history across walls, finite platform
  departure/partial landing, steering and trick-ramp boundaries: 170 runs per model.
- [x] Compare world-space history against body-frame transport.
- [x] Measure angular response from carried geometry as a separate counterfactual;
  retain its large small-fall rotation change and native multiple-rise differences.
- [x] Characterize channel reconciliation: it can reverse a pending channel without
  an impact. Review conventional rigid-body impulses as a larger model replacement.
- [x] Prove replay needs predictor state; restoring it alongside the sim reproduces
  the continuation exactly. Full active suite and strict simulation Clippy pass.
- [ ] Before runtime integration, choose contact-query versus shape-history semantics
  and qualify wall prior geometry, lifecycle transitions and multi-car collisions.

Gradual contact-history draining remains the narrow leading candidate, not a
proven source conversion. No runtime/default change. See
[candidate diligence](probe-candidate-diligence.md).

# Probe adaptation and regeneration alternatives (v107, diagnostics only)

- [x] Split discarded motion into rigid angular tangent and orthogonal deformation;
  qualify the projection independently of the solver.
- [x] Compare component carry and frozen-state rate budgets: no omitted travel
  multiplier identified; both components affect pending-contact progress.
- [x] Test source-step relaxation instead of periodic resets: saved cases retain
  one rise at 21/60/120/240 Hz, with no 721-grid alarms or 24 ramp overturns.
- [x] Preserve fresh-probe snapshots at one authored relaxation step; full active
  sim suite and strict simulation Clippy pass.
- [ ] Qualify geometry boundaries and frame/state semantics before any runtime
  candidate. Relaxation is an intentional model interpretation, not a proven
  missing time conversion or Java bug fix.

See [probe-adaptation investigation](probe-adaptation-investigation.md).
Runtime/defaults/agreement are unchanged.

# Bounded probe-reset clock (v107, diagnostics only)

- [x] Separate per-tick rigid pose reconstruction from probe regeneration.
- [x] Compare bounded and continuous history, including every reset phase.
- [x] Run 721-condition controls, unsupported flight, and nominal 20 Hz probe
  resets at 20/60/120/240 Hz; all 132 ramp approaches remain upright.
- [x] Preserve exact every-update baseline snapshots; full simulation suite and
  strict simulation Clippy pass.
- [ ] Audit steering transport, wall/platform boundaries and angular-predictor
  geometry before introducing persistent runtime state.

Both saved delayed falls have one rise across all high-rate reset phases.
Continuous carry drifts in free flight; bounded carry is promising but height
still varies. See [probe-reset clock investigation](probe-reset-clock-investigation.md).
No runtime/default/agreement change.

# Pending-wheel progress across rebuilding (v107, diagnostics only)

- [x] Isolate 25 ms from identical saved states: a coarse prediction reaches the
  surface, while repeated fine-step rebuilding discards the pending progress.
- [x] Separate shared translation, retained rotation, contact/inverse/floor terms;
  verify channels and gravity advance are not reset or double-scaled.
- [x] Qualify the same cancellation against independent Java phase fixtures.
- [x] Restore only discarded geometry in a bounded test handoff: normal contact
  then occurs within 17–25 ms, without stretch or a fabricated impulse.
- [ ] Define a consistent local motion/contact representation before persisting
  deformation, rewriting channels or changing the runtime solver.

See [rebuild progress investigation](rebuild-progress-investigation.md). No new
coordinate bug or ready runtime fix is claimed; source temporary/rigid paths can
differ. Defaults and agreement remain unchanged (v107 / wire 146).

# Opposing-channel scope for stretch (v107, diagnostics only)

- [x] Test negative strain plus opposing outgoing vertical channels; retain
  compression alone for all-upward/all-downward pairs and zero-speed boundaries.
- [x] Repeat the existing matched landing/ramp strength sweeps and broad grid.
  Quarter strength retains the nine saved single rises at all four rates.
- [x] Separate overturn counts from rotation severity: 120/240 Hz ramp counts
  improve, but dirt-ramp roll still reaches roughly 80–88°.
- [x] Trace remaining dirt-ramp roll: at 120 Hz it begins after takeoff when
  gravity makes a weak channel slightly downward while another still rises fast.
- [ ] Distinguish an unfinished rebound from this unsupported zero-crossing
  case before promoting a more selective response.

See [opposing stretch investigation](opposing-stretch-investigation.md). This
is a deliberately limited ground-frame heuristic, not a new strain definition.
No runtime/default change; agreement remains v107/wire 146.

# Stretch strength and ramp attribution (v107, diagnostics only)

- [x] Sweep only the signed addition to source compression across eight strengths,
  three curves and 21/60/120/240 Hz; verify zero-strength snapshots exactly.
- [x] Find quarter strength retains one initial rise across all nine matched
  landing controls/rates, with substantially less initial added rotation.
- [x] Qualify the broader grid and ramp controls: quarter strength is promising,
  but does not eliminate dirt-ramp overturns or establish a universal minimum.
- [x] Trace identical-input ramp pairs: unequal all-upward channels generate
  negative strain, and strongest-pair selection amplifies the front roll pair.
- [ ] Deliberately evaluate quarter strength as an empirical playtest compromise;
  distinguish useful mixed landings from the remaining ramp response.

See [stretch strength investigation](stretch-strength-investigation.md).
No runtime/default change; agreement remains v107/wire 146.

# Minimal stretch retest (v107, diagnostics only)

- [x] Retest negative compression with the mirrored source curve and with the
  current reciprocal curve, using the source direction/clock/minimum and no
  extra geometric restrictions or landing-specific logic.
- [x] Compare 72 matched-approach landings, 48 authored ramp approaches and the
  full 721-case grid at 21/120 Hz with identical repeated compression controls.
- [x] Retain both minimal candidates in scoped tests: useful delayed-rebound
  improvement remains, but excess rotation and ramp overturns remain too.
- [ ] Trace one excessive turn at identical pair/operator inputs before adding
  more response rules, adjusting gains or changing the runtime default.

See [minimal stretch retest](minimal-stretch-retest.md). No runtime/configuration
change; agreement stays v107/wire 146. Full simulation suite and strict Clippy pass.

# Three real contacts and chassis rebound (v107, diagnostics only)

- [x] Record actual horizontal responses and final support patches without
  inferring contacts from negative wheel channels.
- [x] Distinguish third historical arrival from three simultaneous contacts:
  the saved 120 Hz ghost controls have at most one current support before the
  fourth hit, so a three-current-contact trigger cannot resolve their wait.
- [x] Test a kinematic three-contact motion fit and 12 finite-platform footprints
  at two heights/rates; keep inference separate from collision events/impulses.
- [ ] Derive the transfer of actual contact impulses into shared chassis motion,
  including effective mass and the existing source compression response.

See [three-contact rebound investigation](three-contact-rebound-investigation.md).
No runtime response, history counter, new physics setting or agreement change.
A shared motion fit alone does not define the forces needed to produce it.

# All-wheel upward translation gate (v107, diagnostics only)

- [x] Test withholding shared upward free travel while any wheel channel is
  non-upward, preserving individual channels and contact corrections.
- [x] Compare matched delayed falls, simpler landings, unsupported flight and
  authored ramps at 21/120 Hz, without stretch in the candidate.
- [x] Separate reduced two-rise behaviour from remaining delay and later ascent
  pauses; retain the candidate only in a scoped test hook.
- [ ] Establish whether incomplete contact response can be distinguished from
  legitimate mixed-channel free flight before proposing a runtime policy.

See [upward translation gate investigation](upward-translation-gate-investigation.md).
The gate reduces the saved large-fall delay from 550 to 350 ms and avoids the
stretch ramp overturns, but can pause an already airborne rebound for about
242 ms. No runtime/default change or new agreement version is warranted yet.

# Reconstruction residual and contact locality (v107, diagnostics only)

- [x] Reproduce cancelled descent with no current contact contribution; compare
  identical states near the floor and translated 40.96 m upward.
- [x] Distinguish discarded deformation from exact current projection/channel
  changes, including one-ULP classification coverage.
- [x] Test a current-pass-only continuation from matched approaches: it restores
  two initial rises in both 120 Hz saved controls (383/525 ms final reflections).
- [x] Pass 632 simulation unit tests, 36 integration tests and strict simulation
  Clippy without changing runtime state, settings or response.
- [ ] Define the carried relative-motion/rotation transfer before introducing
  production interfaces or additional angular/elastic state.

See [contact residual investigation](contact-residual-investigation.md).
Residual alone is not a current-contact signal; current-pass-only response loses
needed inter-contact motion. This does not yet prove new state is necessary.

# Rebound phase attribution (v107, diagnostics only)

- [x] Separate approach, pre-last reflection, last-reflection update and later
  rotation; keep physical and followed model angles separate.
- [x] Compare independent Java timelines, 21/120 Hz modes and matched approaches.
- [x] Continue identical completed-rebound snapshots under both existing options:
  later angular differences occur without new contacts, impulses or channel changes.
- [x] Qualify observer/event/selection contracts; pass 630 simulation unit tests,
  36 integration tests and strict simulation Clippy.
- [ ] Investigate the free-motion interpretation of the virtual wheel channels;
  do not gate the runtime response on these diagnostic phases or fit angle caps.

See [rebound phases and controlled continuations](rebound-phase-attribution.md).
This research does not change physics/defaults; agreement remains v107/wire 146.

# Shared wheel-pair strain response (v107)

- [x] Audit the previous hybrid: compression uses normalized strain and an
  authored angular clock; stretch directly followed actual transverse travel.
- [x] Implement a reciprocal-length negative continuation using the same scalar
  and angular clock, retaining the existing geometric/contact limits.
- [x] Reproduce and prevent the finite chassis-angle switch at zero projected
  strain; keep positive-strain candidates bit-identical.
- [x] Preserve actual-travel coverage for the geometric limit and add independent
  constitutive-curve, clock, source-floor and four-wheel boundary contracts.
- [x] Pass 624 simulation unit tests, 36 integration checks, 29 real-content
  navigation/landing tests and strict Clippy; compare AI diagnostics against the
  unchanged v106 baseline (38 pass/3 fail versus 41 pass).
- [ ] Investigate the three active AI regressions: 21 Hz Garden Lead power
  maintenance, low-power Nimi repair on stage 3 and the Garden repair detour.
- [ ] Resolve dirt-ramp overturning and diagonal-warp rotation; the shared curve
  alone does not remove those known behaviours.

See [shared strain response](unified-wheel-strain.md). Race agreement is v107;
wire remains 146. The existing comparison setting/default is retained.

# Stretch rotation playtest investigation (v106 research)

- [x] Reproduce excessive rotation separately for neutral landings and ramps,
  comparing compression and stretch at matched source states and 21/120 Hz.
- [x] Attribute pair turns, channel modes and actual body rotation before
  choosing a correction; do not fit a global gain or angle cap.
- [x] Evaluate coherent-mode projection: removes false warp rotation and retains
  saved ghost-bounce improvement, but does not resolve ramp overturning.
- [x] Preserve paired reports and explicitly red warp/ramp regression goals.
- [x] Isolate reversed descending-corner motion in a terrain-free component test;
  compare five narrower response experiments and same-state source reconstruction.
- [x] Measure scope along both natural trajectories; keep sign-count filters as
  research rather than treating rising velocity as proof of a reflection.
- [ ] Resolve the additional stretched-domain response without restoring delayed
  rebounds, then qualify broader landings, ramps, repair and rollback.

See [stretch rotation investigation](stretch-rotation-investigation.md).
At that research checkpoint runtime physics and its default were unchanged; race agreement was v106.

# Repair alignment progress investigation

- [x] Trace the failed low-power Lead approach, including canonical attitude,
  physical support and obstacle-route changes.
- [x] Use a diagnostic-only timeout counterfactual: continuing the same detour
  repairs at tick 2151. Keep the production two-second guard unchanged.
- [x] Measure remaining owned route length, initialize from the first selected
  route, and keep missing-route observations from mixing distance metrics.
- [x] Cover useful detours, stale ownership, missing routes and non-improving
  loops in component tests, plus a real two-rate repair/replay regression.
- [x] Qualify sixty mixed Garden cases (60 repairs) and twenty-four broader
  stage/car/power cases (all repair, with stage-3 low-power Nimi faster).
- [x] Pass 616 all-feature simulation unit tests, 36 integration tests,
  41 active AI diagnostics, eight navigation tests and strict Clippy/formatting.
- [x] Isolate process-global tracing captures in fresh test processes; their
  work/replay assertions remain intact and concurrent suite repeats pass.

See [routed repair progress](ai-testing.md#repair-progress-follows-the-selected-obstacle-route-ai-v106).
Race agreement is v106; wire remains 146. Physics and AI cadence are unchanged.

# Rear-quarter resource departure research

- [x] Compare the target-chord prediction with measured acceleration and turning.
- [x] Test the existing linear screen; it misses the real urgent departure even
  though it handles an idealized crossing. Do not enlarge its clearance.
- [x] Screen existing resource steering trajectories against moving traffic.
- [x] Preserve coupled terrain qualification and height separation on ramp paths.
- [x] Compare all sixty mixed Garden episodes at 21/120 Hz, seeds 0–4:
  48 repairs before, 59 after. Record the slower Crab repairs and remaining
  low-power Lead failure rather than discarding those outcomes.
- [x] Add a real urgent departure/repair regression and opening rollback replay.
- [x] Complete sequential release cost reports and an identical-binary repeat;
  medians/p99 are mixed and isolated maxima remain unattributed. No 1 ms gate.
- [x] Pass 614 simulation unit tests, 36 integration tests, 40 active AI
  diagnostics, eight navigation tests, strict Clippy and formatting checks.
- [x] Investigate low-power Lead's repair abandonment: the subsequent routed
  progress correction keeps its useful wall detour alive.

See [trajectory screening and paired evidence](ai-testing.md#resource-departures-follow-predicted-steering-motion-ai-v105).
Race agreement is v105; wire remains 146. No physics or AI-clock change.

# Mixed-traffic repair investigation

- [x] Trace twelve Garden episodes at 21/120 Hz with healthy traffic active,
  varying one damaged subject's starting power and damage.
- [x] Record repair request, active objective, power prerequisite, grounded/airborne
  approach and outcome. Keep per-tick CSV and transition-state diagnostics.
- [x] Reproduce the missing parallel-traffic check in an isolated resource
  departure; share the existing check with repair and power movement.
- [x] Verify the real-physics lane-holding scenario and rollback at both rates.
- [x] Follow up urgent Lead Oxide's rear-quarter merge with trajectory screening
  and terrain qualification; see the subsequent investigation above.

See [mixed-traffic repair evidence](ai-testing.md#mixed-traffic-repair-departures).
Race agreement advances to v104; wire protocol remains 146.

# Reusing steering-model geometry in recurring tails

- [x] Capture original 1–2 ms ticks, separately from isolated larger spikes.
- [x] Trace the recurring planner waits and distinguish them from live-control
  spikes that do not reproduce at the same cost.
- [x] Reuse each sweep endpoint as the following sweep start; share the model's
  freshly calculated heading sine/cosine with its footprint.
- [x] Extend the actuator comparison to check reused rotation at initialization,
  steering and release across 21/120/240 Hz.
- [x] Match all 21,600 reference tick-state sequences on stages 7/17/26.
- [x] Complete sequential, isolated before/after timing; earlier overlapping
  timing runs are excluded from performance conclusions. Candidate median CPU
  is 9–12% lower, but whole-tick p99 is mixed and remains unqualified.
- [x] Complete simulation/content/rollback checks: 609 all-feature unit and
  36 integration tests, 39 active AI diagnostics, eight navigation tests,
  strict sim/content/tools Clippy, formatting and whitespace checks pass.

This is reuse inside one immutable-source model evaluation. It does not cache
plans across ticks, alter candidate search or scoring, shorten forecasts, or
change physics/AI cadence. No published simulation state or agreement changes.
See [recurring-tail evidence and limitations](ai-testing.md#reusing-steering-geometry-in-recurring-ticks).

# Repeatable performance tails after pillar navigation

- [x] Compare paced play and unpaced throughput before treating planner waits
  as visible stalls; preserve exact source/result states for repeatable tails.
- [x] Attribute Garden/stage-26 forecast costs with phase timing and GNU sampling.
- [x] Add only a source-equivalent no-contact tracker rejection, evaluated from
  current probes in authored tracker order.
- [x] Compare all 21,600 tick-state sequences before/after on stages 7/17/26;
  hashes match and instrumented replay matches every snapshot.
- [x] Verify the all-feature simulation suite, including legacy-oracle coverage.
- [x] Finish pinned-Java (100 fixture groups), content AI/navigation (39/eight
  active tests), the five exact recorded scenes and strict Clippy/format checks.
  All-feature simulation coverage is 609 unit plus 36 integration tests.

Forecast physics CPU per step is about 69–73% lower. Garden/stage-26 unpaced
capture p99 drops from 3.01/4.92 ms to 1.23/1.47 ms on this machine. The 1 ms goal
and non-reproducing original spikes remain open. No physics rule, AI decision,
planning cadence, flag or agreement version changes.
See [the measurements and exactness argument](ai-testing.md#rejecting-unrelated-terrain-work-without-changing-motion).

# Pillar navigation and compound obstacles

- [x] Trace the original displacement/damage and verify its initial front-wheel
  overlap instead of attributing all contact to steering.
- [x] Preserve that state as an overlapping-start escape/replay check; make the
  clear-approach matrix explicitly start outside wall volumes at both rates.
- [x] Reproduce `SearchBudget` on a small staggered-pillar track and distinguish
  physical obstacles from their individual directed collider faces.
- [x] Group faces with shared interior once in the immutable navigation index;
  retain eight search obstacles, original face visibility and deterministic A*.
- [x] Discover front-corner obstructions using the wheel footprint; retain exact
  qualification and narrow route widths.
- [x] Verify fourteen damage-free approaches at 21/120 Hz with GGRS replay.
- [x] Complete broader simulation, navigation, AI, agreement and lint checks:
  568 simulation unit tests plus integration tests, all eight active navigation
  tests, 39 AI diagnostics and 13 manifest/agreement tests pass; strict Clippy passes.
- [x] Compare the six-bot timing report with the preceding implementation:
  medians remain about 0.15–0.51 ms; Garden/stage-26 p99 remains about 3–4 ms.
  No portable timing guarantee or claim that the long tails are solved.

See [the geometry and reproduction](ai-testing.md#compound-pillars-and-footprint-discovery-ai-v103).
Race agreement is v103; wire protocol stays 146. No physics or gameplay gain
changes. Broader Garden pace/damage and playtesting remain separate qualification.

# Power-runway reservation lifetime

- [x] Rerun the current matrix and trace takeoffs, pending awards and power gaps
  at both rates; isolate the 120 Hz Garden/Lead case rather than assuming the
  historical low-rate Tornado attribution still applies.
- [x] Reproduce a refill canceling an unused runway while leaving its ID marked
  attempted for the rest of the checkpoint leg.
- [x] Release only that canceled reservation; preserve consumed attempts and all
  existing resource, steering, physics and award rules.
- [x] Verify all eight existing power-maintenance scenarios without relaxing
  their thresholds. Record the actual reused jump and max-power landing award.
- [x] Add component coverage and complete real-race GGRS replay of the handoff.

Garden/Lead's time below 80% falls from 3.56 seconds to zero over 45 seconds;
checkpoint count and damage stay unchanged. Mean power rises from 93.61 to 96.19
(maximum 98). See [the diagnosis and qualification](ai-testing.md#releasing-an-unused-power-runway-ai-v102).
Race agreement is v102; wire protocol remains 146. The broader displaced-pillar
navigation issue and Garden damage are separate follow-ups.
Validation: all 39 active content AI diagnostics, the standard simulation suite,
13 manifest/agreement tests, 21 loading tests, strict sim/content/tools Clippy,
formatting and whitespace checks pass. Navigation remains six passes and the
existing displaced Lead Oxide pillar-clearance failure (59 damage in its first
reported offset/yaw case). No failing check was weakened or ignored.

# Earned-refill banking qualification

- [x] Trace the actual Lead Oxide stage-1 flights, pending rewards and source
  awards before changing the stunt controller.
- [x] Confirm that the old failure occurs at a stale update-252 takeoff assertion;
  the actual second jump earns at 265 and banks at 314 in the 21 Hz run.
- [x] Locate the earned reward by airborne state and return-leg progress, retain
  the original five-second budget from actual takeoff, and reject a discarded
  stunt rather than allowing another jump to satisfy the test.
- [x] Check both 21 and 120 Hz with complete per-tick rollback comparison.
- [x] Investigate the separate usable-jump power-maintenance failure; see the
  reservation-lifetime correction above.

The focused banking test passes at both rates. The broad content AI diagnostics
now report 37 passes, one power-maintenance failure and 58 ignored diagnostics.
No AI, physics, award, default, race agreement or protocol behavior changes.
See [the banking workflow](ai-testing.md#banking-an-earned-refill).

# Moving low-power repair approach

- [x] Reproduce the failing 120 Hz, 40-power, speed-160 repair run-up and trace
  selection, strategic waiting, ground input, takeoff and ring interception.
- [x] Add a failing focused test for a nearby runway being deferred because
  the current steering target is its distant crest.
- [x] Use the approach's stable entry for strategic proximity and waiting
  revalidation. Preserve shared steering, investment checks and ground-ring waiting.
- [x] Verify the original entry-speed/power matrix with real repairs and rollback;
  the entire simulation suite passes (605 unit plus 36 integration tests).
- [x] Record broader content qualification: AI diagnostics 36 pass / two existing
  power-maintenance failures; navigation six pass / one pillar-approach failure.
- [ ] Continue the remaining power-maintenance and Lead Oxide obstacle work.

The reported 120 Hz case now takes control on update one instead of 109. Its
takeoff driving speed is about 136 instead of 70, and it repairs after 2.82 s at
about 39.4 power. The 21 Hz control repairs after 2.76 s. These are observations,
not replacement assertions or calibration targets. Physics, controller gains,
search cadence, flight budgets and power-preparation policy are unchanged.
No per-car or track-specific rule or new configuration was added.

See [the repair testing workflow](ai-testing.md#resource-planning-and-race-aware-repair-qualification).
Race agreement is v101 for the shared AI behavior change; wire protocol stays
146 because packet/settings formats are unchanged. Stretch remains the default.

Validation also includes all 13 content-agreement tests, strict all-target/
all-feature Clippy for sim/content/tools, formatting and whitespace checks.

# Stage-26 touchdown approach qualification

- [x] Trace both independent full-track approaches and compare each stretch
  update with a compression continuation from the same saved state.
- [x] Share the recovered flat-road snapshot to separate first-jump history
  from second-ramp behavior; both modes match through takeoff in this case.
- [x] Attribute the subsequent additional rotation to free flight, with unchanged
  wheel channels and no contact projection on the first differing update.
- [x] Reproduce the near-vertical grouped-contact turn independently in original
  Java and compare all 28 phase observations against the Rust source path.
- [x] Retiming of the identical pre-touchdown snapshot shows smaller increments
  at higher rates, rather than an increasing high-rate instantaneous turn.
- [ ] Playtest the selected stretch response's passive airborne rotation.

See [the stage-26 approach findings](stage26-touchdown-approach.md). No runtime
physics, default, option, agreement version or alarm threshold changes. The
existing broad alarm stays visible; this case does not establish a Java bug
or another missing time conversion. AI repair follow-ups remain open.

Validation: both active focused tests and both optional diagnostic reports pass.
The fresh pinned Java oracle verifies the new fixture and all existing fixtures;
existing fixture contents are unchanged. Strict all-target/all-feature Clippy
for sim/content/tools, formatting and whitespace checks pass. No claim is made
that the previously documented broader gameplay failures have all been resolved.

# Stretch response and ramp projection

- [x] Reproduce the low-rate Tornado ramp overturn and compare both response
  choices from identical snapshots on every update.
- [x] Add a failing real-car test for positive free stretch applied after ramp
  projection removes that movement; retain the original failure evidence.
- [x] Restrict the additional turn to contact-surviving transverse movement.
  Do not create contact-driven stretch, alter compression or add fitted limits.
- [x] Check the full ramp-entry matrix, components, saved-ramp rollback,
  recorded late rebounds, simulation suite, Clippy and pinned Java oracle.
- [x] Separate the near-vertical Nimi source compression/snap from the added
  negative-compression response; make no unsupported Java-bug claim.
- [ ] Investigate the remaining AI repair and low-rate whole-track failures.

See [the ramp-projection findings](stretch-contact-projection.md) for the direct
reproduction, correction and mixed broader qualification. The default remains
`compression_with_stretch`, and `compression` remains available for comparison.
Race agreement is v100, wire protocol 146. No additional flag is introduced.

# Default negative-compression playtest

- [x] Restore the earlier compression-with-stretch implementation, including
  its later free-motion-only correction, and make it the ordinary default.
- [x] Retain `wheel_rotation = "compression"` for direct comparison; restore
  content agreement, lobby/server ownership, rollback and AI cache wiring.
- [x] Keep the native Java oracle and diagnostic baselines explicitly on
  compression. The separating-contact guard remains withdrawn.
- [x] Provide matched stage-26 Tornado launch files for both responses.
- [x] Run automated qualification and retain the failures listed below.
- [ ] Playtest the new default; previous mixed measurements remain relevant
  and are not grounds for silently disabling it.

This supersedes the stretch-removal decision below. The option is now explicitly
requested for playtesting, with stretching response enabled by default. Race
agreement is v99 and wire protocol is 146. No compatibility aliases are added.

Automated qualification: game/test-target compilation, strict Clippy across
sim/content/net/server/game/tools, the fresh pinned Java oracle, all 36 simulation
integration tests (including default-model GGRS replay at 21/120/240 Hz), content
default/round-trip/hash tests and scheduled roughness pass. The simulation unit
suite has 597 passes and two failures under the new default. Saved compression
strain/minimum-turn and native-alarm diagnostics explicitly select compression;
general gameplay tests continue to exercise the new default.

Nine gameplay checks remain failing, without changed thresholds or ignored tests:

- A natural ramp jump is rejected for a detour in the 240 Hz obstacle scenario.
- The standard/table ramp-entry matrix overturns on ramp 26 at 20 Hz, speed 100.
- The throttle-only continuity sweep sees a 90.1-degree Nimi step on stage 26 at
  20 Hz. This accompanies the ramp-entry problem; it is not another fitted target.
- Tornado's on-route power maintenance drops below 80%, and the saved earned-refill
  continuation no longer reaches its expected airborne state.
- A short power launch misses its max-power award, and damaged low-power Nimi
  misses the stage-3 repair window.
- The stage-7 power approach misses its required gate, and displaced Lead Oxide
  pillar approaches no longer all remain damage-free.

These are qualification follow-ups, not reasons to change the selected default
without player feedback. The race-start log names the actual wheel response.
Real-UDP match/content convergence passes with serial test execution on both
routes (nine tests); the physics-choice ownership check and all eleven dedicated
server unit/integration tests also pass. Parallel test load produced
input/deadline-sensitive comparisons, and
one broader successive-lobby-recovery run timed out; these timing observations
are recorded rather than presented as all networking tests passing.

# Physics policy and current cleanup

- [x] Preserve Java's separating-contact exchange; remove the approach guard.
- [x] Remove the speculative stretch implementation, race/lobby/server setting,
  protocol field and dedicated evaluation/demo configuration.
- [x] Retain independent native contact fixtures and source/rate diagnostics.
- [ ] Continue investigating rate-dependent manifestations without treating
  unusual native mechanics or physically implausible results as automatic bugs.

Speculative handling models belong in temporary experiments or explicit demo
builds, not permanent optional product features. Source changes need a concrete
timestep problem or an explicit gameplay decision. This supersedes the earlier
experiment/repair recommendations below.

Validation: 747 simulation/content/tool tests and 108 networking/server tests
pass. The game and all its test targets compile; strict Clippy passes across
sim/content/net/server/game/tools. The pinned Java oracle verifies the retained
fixtures, including the separating-contact episodes. Race agreement is v98 and
wire protocol 145 after removing the setting; no compatibility path is retained.

# Wi-Fi Aware

Mobile nearby networking is paused at the user's request. Keep the SDK findings
for later; current work is collisions, dense-pack traffic and delayed rebounds.

- [x] Inspect public Android/Apple SDK interfaces and current Linux NAN data-path
  implementation; distinguish actual data paths from discovery-only support.
- [x] Record platform prerequisites and integration boundaries in
  [Wi-Fi Aware implementation scope](wifi-aware.md).
- [ ] Set the initial implementation scope: mobile builds/adapters, Linux's new
  NAN stack, or both. Existing desktop transports remain available.
- [ ] Implement and qualify selected native adapters before adding them to the
  nearby menu. Wi-Fi Aware is not currently a playable transport.

# Cross-platform Bluetooth and native Wi-Fi Direct

- [x] Replace incompatible RFCOMM/L2CAP bearers with one BLE GATT protocol.
- [x] Use library discovery/central writes and small safe native server adapters.
- [x] Exercise minimum-MTU framing, duplex traffic, old-epoch rejection, bounded
  ingress, native acknowledgement and restarted client identity.
- [x] Replace NM P2P activation with direct wpa_supplicant group creation,
  negotiation, explicit existing-group join and WPS enrollment.
- [x] Keep NetworkManager for normal Wi-Fi/hotspot and other physical radios.
- [x] Serialize handoff/cleanup, retain canceled mutations until native completion,
  and pin daemon identities to avoid object-path reuse after restart.
- [x] Complete native three-device and existing-group virtual-radio qualification.
  Debian 13 / Linux 6.12 / NM 1.52.1 / wpa_supplicant 2.10: sequential enrollment,
  wireless owner/client and client/client delivery, scoped IPv6, and NM restore pass.
- [x] Linux native/tools tests, actual menu regressions, strict desktop API checks
  and documentation. Branch push follows review.

## Current collision investigation

- [x] Add moving Java collision episodes with original car geometry and damage
  vertices, separating collision response from the following drive/contact pass.
- [x] Trace short episodes at 21/120 Hz and qualify 290 source phase observations.
- [x] Gate the independently reproduced reverse-heading roundoff repair under
  `java_bug_fixes`; retain exact source comparisons without the repair.
- [x] Test and remove the full-lift-on-transfer candidate: continuing contact's
  small transfers are not fresh impacts. Keep collision forces unchanged.
- [x] Share automatic campaign/Freeplay role matching, preserving the boss and
  explicit profiles; honor ordinary cars' excluded roles.
- [x] Qualify stronger-traffic/wreck passing and opportunistic exchange admission.
- [x] Screen passing sides against additional traffic/walls without weakening
  Garden-grid health or head-on evasion tests; bound queries by the traffic horizon.
- [x] Recheck cached combat eligibility every tick using its owning profile slot;
  test stale frozen plans, repeated goal configurations and snapshot replay.
- [ ] Continue dense Masheen opening-pack work. Improvements observed with the
  withdrawn separating-transfer guard are historical results, not the current
  behavior or sufficient justification for replacing the native exchange.
- [ ] Establish a sound high-rate contact/launch adaptation from the overlap
  exposure evidence, without a fitted multiplier or arbitrary impact threshold.
- [x] Account for every directed probe-pair transfer, lift contribution and damage
  increment; verify observation leaves state/RNG unchanged and constant exposure
  integrates correctly under subdivision.
- [x] Compare campaign openings with combat goals removed while preserving the
  same cars and remaining profile settings; deliberate attacks alone do not
  explain the pack losses.
- [x] Include the primary obstruction in overtaking-space checks, while retaining
  improving oncoming escapes when full preferred clearance is unavailable.
- [x] Reproduce the delayed second rise as a late single-corner reflection and
  exclude a deferred reconstruction impulse with a focused active regression.
- [x] Independently reproduce separating car contact and retain 80 additional
  native phase observations. Withdraw the proposed guard and preserve the source
  behavior; evidence of origin does not establish an unwanted mechanic.
- [x] Investigate stretch, then remove it from maintained product code.
  Historical measurements remain available in source control and archived docs.

See [moving car-contact evidence](car-contact-episodes.md).

## New playtest reports

- [ ] Keep delayed/ghost rebounds open: current isolated tests have not resolved
  the remaining playtest reports. Trace complete landing/contact/rebuild episodes.
- [ ] Resolve early pack destruction on the Masheen stages (21/22), separating
  AI opening decisions from high-rate repeated collision damage.
- [x] Move position/lap/wasted counters to the top row, secondary HUD below.
- [x] Match Java look-behind acceleration, turn-speed cap and release behavior;
  verify the same timing at different display refresh rates.

- [x] Reproduce and fix the collision in the middle of the paired half-pipes on Ghosts
  and Magic (stage 20, Mighty Eight's second track); compare the shared model
  seam and original Java tracker behavior before changing collision logic.

- [x] Reproduce road/rough-ground flicker on Majestic Duty (stage 19, Mighty
  Eight's first NFM 2 race), using the actual track and original artwork.
- [x] Resolve the Majestic Duty coplanar flicker; keep the production capture as
  a regression rather than changing authored road heights.
- [ ] Compare car-to-car launch response with Java at the authored rate and
  120 Hz; distinguish discrete impulses, sustained lift and subsequent ground grip.

## Remaining integration and hardware qualification

- Install a narrow Linux permission broker using polkit and client bus-lifetime
  ownership before enabling native Direct in the game menu. In-process Drop cannot
  restore NetworkManager after SIGKILL. Do not run the desktop game as root.
- Align Windows ASP with basic Wi-Fi Direct before claiming Windows–Linux Direct
  interoperability.
- Validate BLE permissions/pairing, simultaneous peripheral/central roles,
  disconnections, latency, throughput and group capacity on physical desktops.
- Mobile builds/native adapters remain separate work.

---

# Earlier work record

Networking decisions below are historical; the current plan above supersedes them.
Other pending gameplay and performance work remains recorded here.

# Linux Wi-Fi Direct — NetworkManager first

- [x] Show current cross-play limits in nearby host choices and game details.
- [x] Add Windows Bluetooth Classic discovery/server/client streams through WinRT.
- [x] Add macOS Bluetooth-only discovery and encrypted LE L2CAP through safe
  CoreBluetooth bindings; share the Linux/macOS beacon and all stream framing.
- [x] Keep Apple nearby and Bluetooth ownership independent in the menu.
- [x] Cover bounded discovery records, fair refresh, framing, identity rejection,
  duplicate invitations, stream generations and reliable queue overflow.
- [ ] Qualify Windows RFCOMM and macOS/Linux BLE on physical devices, including
  native consent, pairing, disconnection, capacity and latency. Windows Classic
  does not yet share a bearer with Linux/macOS BLE.

- [x] Consolidate Windows Direct/Linux hotspot setup into one IP connection
  lifecycle: timeout, per-attempt progress, lobby handoff and owned native lease.
- [x] Separate native host/discovery state from connection/session ownership;
  isolate retries and cancel before lobby handoff when leaving setup.
- [x] Make negotiate/join-existing intent explicit in the Linux adapter/probe.
  Reject unsupported joining before system service access, without fallback.
- [x] Add focused cancellation, unclaimed-result cleanup, retained-lease, timeout,
  stale-progress and Bevy Back/handoff regression tests.

- [x] Narrow the first radio-group version to lobby-time enrollment and a fixed
  participant list through the race; group re-creation after loss is acceptable.
- [x] Boot an isolated software-emulated guest with three virtual radios; exercise
  the actual Rust adapter against real NM/wpa_supplicant, not mocked services.
- [x] Verify initial formation, explicit third-participant admission, wireless
  owner/client and client/client delivery, native IP reads and lease cleanup.
- [x] Reproduce stock NM's existing-group join timeout and isolate the native
  `join=true` argument in a guest-only experiment. Do not ship interception.
- [x] Save and run the opt-in, unprivileged Docker/QEMU native lab end to end.
  Stock formation, wireless-frame and cleanup controls pass; existing-group join
  is explicitly reported unsupported, with a successful native-join control.
- [ ] Resolve the application's supported existing-group join boundary. A public
  NM join-mode setting is missing; the demonstrated native argument is not an
  application setting or a deployed OS fix.
- [ ] Investigate narrow discovery/WPS admission permissions while leaving NM in
  charge of association and IP. Fixed membership defers arbitrary leave/migrate.

- [x] Research Microsoft's basic Wi-Fi Direct sample, GNOME's NM implementation
  and current upstream NM/supplicant group enrollment/lifetime behavior.
- [x] Record source-backed findings and correct the implication that removing
  ASP alone proves a complete, persistent multi-player P2P group.
- [ ] Implement the recommended Windows/Linux hosted-Wi-Fi expansion after the
  transport direction is settled; native P2P remains a distinct investigation.

[Research and recommended design](windows-linux-nearby-wifi.md). No privileged
adapter-ownership helper or patched NetworkManager has been selected. Remaining
ASP items below describe that prototype's gaps, not an approved requirement to
build a custom network-management stack.

The opt-in [native Linux lab](../crates/nfm-nearby/tests/native_wifi_direct/README.md)
preserves the stock-stack experiment. Its participant controls use independent
native supplicants; they do not qualify eight full game clients, cross-OS radio
behavior, normal-user permissions or the still-missing in-game Linux Direct UI.

- [x] Align Windows/Linux native ASP service names and bounded ASCII ServiceInfo;
  no raw-binary compatibility path for the unreleased Windows announcement.
- [x] Add library-backed supplemental ASP discovery/announcement diagnostics,
  shared wire fixtures and real Unix-socket command/cleanup tests.
- [x] Trace native ASP provisioning against current NM ownership APIs. Record
  the missing handoff; do not replace it with external group creation or a
  racing/dummy NM activation.
- [x] Select NetworkManager as the primary owner; no switch to ConnMan.
- [x] Implement native P2P device discovery and negotiated peer activation using
  zbus, sharing the existing volatile/bus-bound connection lease and cleanup.
- [x] Separate game-host identity from Wi-Fi group-owner/DHCP roles. Native IPv4
  `auto` lets NetworkManager configure either side of negotiated formation.
- [x] Add API-boundary tests for discovery, stale peers, scan/activation exclusion,
  cancellation, native IP lookup, explicit close and external connection changes.
- [x] Add a config-driven native-link probe for actual hardware qualification.
- [ ] Qualify group formation and existing-group admission on real devices.
- [ ] Resolve the NM ASP provisioning/adoption API gap; choose a supportable
  permission/resource-ownership boundary for the production supplement.
- [ ] Implement incoming requests and existing-group enrollment once that native
  lifecycle is supported; preserve existing clients and independent radio roles.
- [ ] Integrate complete hosting/joining/spectating into Nearby and qualify
  multi-client groups and Windows discovery-protocol interoperability.

Verification: all 312 active game tests, 32 active nearby tests and 92 network
tests pass, including native menu cancellation after a listing disappears, shared
connection/stream lifecycle tests, private D-Bus lifecycle and real Unix-socket
ASP command/cleanup tests. Thirteen game tests and one optional multicast test
remain ignored. Strict Linux and Windows game/adapter tests Clippy pass. macOS
adapter Rust API Clippy passes with vendor Swift builds skipped. The full macOS
game cross-check stops at the absent Apple native C toolchain; native Swift
linking and radio operation remain unqualified. An initial four-worker game run
timed out in existing active-race recovery; its isolated repeat and the final
two-worker game suite pass without changing recovery logic or test deadlines.
The ASP probe was run outside the sandbox and reports an absent supplicant
interface socket. This environment also lacks the system NM bus and radios,
so Windows–Linux service visibility and third-device admission are not verified.
Linux Wi-Fi Direct is still not a playable menu mode; the connection foundation
and probe are implemented without exposing an incomplete host button.

[Implementation status, probe and upstream sources](local-casual-networking.md#linux-wi-fi-direct-backend-investigation).

---

# Nearby UI and windowed spike profiling

- [x] Separate the nearby browser from connection choices for hosting.
- [x] Explain each platform's connection choices using the existing keyboard,
  mouse and controller navigation; preserve back/cancel and initial focus.
- [x] Show transport details and actual Bluetooth-to-Wi-Fi setup progress.
- [x] Capture slow Stage 7 ticks with the profiler's raw-monotonic timebase,
  inspect only their sampled CPU stacks and retain exact replay assertions.
- [x] Distinguish sampler/clock limits, scheduler waits and actual computation;
  do not tune simulation behavior to hide an unexplained duration.
- [x] Run menu/adapter regression tests and platform checks; record results and
  push the existing branch.


Validation: all 305 active game tests pass with four workers, the four focused
nearby-menu tests pass, and the explicit real-LAN discovery/join test passes.
Three optional-counter parser/migration tests and all seven clean Stage 7 captures
pass with exact-state replay. Strict Linux game/content tests Clippy, Windows
game/tests Clippy, formatting and diff checks pass.

The host picker uses ordinary Bevy buttons, focus/hover and existing input hints.
Bluetooth-to-hotspot progress follows actual setup stages; canceled attempts own
separate status snapshots. Nearby hosting remains explicitly public.

[Windowed measurements](ai-testing.md#windowed-sampling-and-virtual-cpu-contention-2026-11-13)
reproduce 17.4/29.7 ms spikes alongside steal increments on the simulation vCPU,
without migration or cgroup throttling. Exact-state replays are fast. The original
72.94 ms sample remains unproven; no speculative simulation tuning was added.

---

# Five networking paths and CPU tails — implementation plan

- [x] Preserve LAN discovery and existing direct-IP joining.
- [x] Implement Bluetooth-only racing using an owned native Bluetooth link,
  sharing the message transport/lobby/rollback stack rather than another protocol.
- [x] Implement Bluetooth hotspot bootstrap: discover, establish an owned Wi-Fi
  group, exchange join details after connection, associate and switch to TCP/UDP.
- [x] Integrate all available modes into Nearby Games with explicit platform
  support, cancellation, private listing withdrawal and native resource cleanup.
- [x] Retain Windows Wi-Fi Direct and macOS Multipeer implementations; target-check
  changes and document missing platform adapters instead of presenting stubs.
- [x] Cover transport framing/teardown, setup state transitions, menu flow,
  actual simulation/rollback and malformed discovery data.
- [x] Attribute all remaining synchronous simulation phases and inspect CPU
  quota/scheduler counters alongside exact-state replay of large outliers.
- [x] Collect clean samples, verify unchanged simulation states, run appropriate
  suites and strict Clippy, then save to the existing branch.

Platform scope: native BlueZ/NetworkManager implementation first for the missing
Bluetooth and hotspot paths; Windows Wi-Fi Direct and macOS Multipeer already
exist. Radio hardware, permissions and cross-device qualification remain separate
from protocol and API validation. No mobile game build is assumed.


Validation: 70 network unit tests and 28 integration tests pass; 14 nearby tests
pass, including private D-Bus lifecycle/cancellation cases. The game suite passed
303 cases; its one failure was a test clicking the new host button before building
the screen. After correcting the fixture, that case passes separately (304 active
cases covered). The explicit real-LAN discovery/join smoke test also passes.
Strict Linux tests Clippy and Windows game/tests Clippy pass. The macOS adapter
passes its Rust API Clippy check with the vendor Swift build skipped; native
linking/hardware are unqualified. Formatting and diff checks pass.

Clean fixed-work and 21-phase simulation captures are recorded in
[AI testing](ai-testing.md#complete-synchronous-phases-and-fixed-work-control-2026-11-13).
Exact-state replay and prior final hashes match. Retained cases show no cgroup
throttling; late planner application and separate control/hash/schedule gaps
remain. The historical 72.94 ms tick is not reproduced or claimed fixed.

---

# Current implementation plan

## Navigation direction and wreck appearance

- [x] Inspect Java's seven-point perspective arrow; replace the flat UI strokes
  with a filled, outlined, perspective-projected UI material without another camera.
- [x] Verify forward/back/side silhouettes through actual offscreen UI rendering.
- [x] Include wasted state in background car-mesh appearance updates, use Java's
  settled wreck palette and switch off emissive/dynamic lamps independently per car.
- [x] Reject stale wreck/repair mesh work and test transitions without deformation.
- [ ] Reproduce Java's full destruction animation if presentation needs it;
  ordinary per-panel wear remains a deformation-derived approximation.

## Nearby implementation work

- [x] LAN DNS-SD browser/advertiser integrated with public casual lobby lifecycle,
  privacy, IPv4/IPv6 scopes, address fallback and in-game join/spectate navigation.
- [x] Linux Bluetooth-only adapter and Bluetooth hotspot setup with in-game
  discovery/joining, bounded library framing and cancellation-safe native ownership.
  Physical peripheral/central roles, permissions and latency remain unqualified.
- [x] Windows Wi-Fi Direct Services host/discovery/session leases with in-game
  joining, cancellation and I/O-owned teardown; Rust API target check.
- [x] Linux native BlueZ/NetworkManager radio setup.
- [ ] Mobile adapters, mixed-device association and physical Windows Wi-Fi Direct
  qualification.
- [x] macOS Multipeer native adapter with bounded messages and a target Rust API
  check. Native Swift linking, permissions, hardware and iOS remain unqualified.
- [x] Native message transport/lobby integration using explicit node/service routes,
  Yamux reliable streams and best-effort GGRS packets, including actual menu flow.
- [ ] Physical Windows/Linux/Apple and mobile interoperability qualification.
- [x] Validate 304 active game tests with four concurrent test workers, all 97
  networking tests, seven nearby tests and the I/O readiness test. Check strict
  Linux/game and Windows/game Clippy, plus macOS adapter Rust API Clippy.
- [x] Spike follow-up: compare original captures with and without internal tracing,
  separate late batch readiness from computation, and preserve exact state replay.

## Nearby offline casual networking

- [x] Clarify scope: nearby devices without internet or an existing router.
- [x] Compare device-hosted Wi-Fi, native Wi-Fi Direct, 802.11s, Apple nearby
  sessions and Google Nearby against Windows/Linux/macOS support.
- [x] Document discovery/transport boundaries, bandwidth/airtime and the difference
  between application host migration and losing the physical access point.
- [x] Require entirely in-game creation, discovery and joining; manual system
  settings are not the product flow. OS permission/pairing prompts are permitted.
- [x] Extend radio research to Android/iOS; distinguish room ownership, AP
  ownership, Apple Multipeer sessions, IBSS, hotspot joining and iOS 26 Wi-Fi Aware.
- [x] Review Nearby's Swift SDK/current Apple sources and Steam-independent
  GameNetworkingSockets; neither is a qualified five-platform radio solution.
- [ ] Prototype BLE discovery/data and Android Wi-Fi Direct with Apple station
  clients; qualify mobile builds, permissions and physical-device interoperability.
- [ ] Qualify native Windows/Linux/Android network creation and all five client association
  paths, including cancellation and restoration of the previous connection.
- [x] Integrate macOS Multipeer and Windows Wi-Fi Direct Services discovery/setup
  with the casual lobby, including pre-association native discovery.
- [ ] Qualify physical-device interoperability and complete the remaining mixed-platform
  association adapters; native Mac execution still needs Apple hardware.

See [nearby offline networking](local-casual-networking.md) for implemented
platform boundaries, packaging requirements and outstanding hardware checks.

## Repair and power reliability

- [x] Re-evaluate damaged racers on real tracks, separating repair admission,
  power preparation, ground approach and flight interception.
- [x] Reduce a recurring failure to a short deterministic scenario and identify
  its cause before changing planning or controller policy.
- [x] Fix the shared behavior, verify actual repair and rollback, and compare
  time below 80/90% power and decision-to-repair time on the same scenarios.
- [x] Investigate low-power Nimi on stage 3 and initially full-power Tornado on
  stage 7. Ordinary power-maintenance results remain mixed; preserve both gains
  and losses rather than infer general success from urgent-repair capability.
- [x] Reproduce and fix each remaining repair case with short navigation/flight
  tests, then rerun the complete urgent-repair matrix and rollback controls.
- [x] Trace the Stage 1 Tornado and Garden Lead Oxide power-maintenance losses;
  distinguish missed launches, insufficient tricks and missed landing awards.

- [x] Correct reward estimates for the controller's completion band, keep
  incidental yaw out of promised future rewards, and renew protection on selected
  power flights.
- [x] Align on-route takeoffs with the intended racing line instead of the car's
  displaced sideways offset. Keep direct-runup and flight-obstacle checks.
- [x] Add active 120 Hz controls requiring zero time below 80% on four known
  jump-equipped racing scenarios; retain a jump-free negative control at 21/120 Hz.
- [x] Trace 21 Hz low-power flights and isolate Stage 1's lost landing award.
  Partial scoring estimates no longer qualify complete navigation loops when
  the resource objective is already covered; actual award and rollback are tested.
- [x] Reduce Garden Lead Oxide's 21 Hz ramp miss to finite-face clearance and
  forecast steering tests. A captured physical run-up now takes the ramp and
  banks power through full GGRS replay.
- [x] Make flat/full forecast qualification agree on source contact anchors;
  retain thin-wall sweeps and refresh flat-model steering/velocity observations.
- [x] Preserve driving intent in checked plans: race guidance may preview corners
  while requiring checkpoint collection; resource approaches must reach their
  launch crest before turning toward the onward target.
- [x] Attribute the eight-case matrix's Garden damage increments to completed
  tick states; every measured increment coincides with wall contact.
- [x] Replay all eleven Garden impacts with recorded controls, matching complete
  body/dynamics before ablation; identify the responsible ramp, spikes, rails or
  checkpoint support by removing one tracker per counterfactual.
- [x] Preserve the planner's lift and selected control window when installing
  a stunt; test actual controls and verify the old handoff fails the regression.
- [x] Qualify brief airborne corrections against actual gate openings, including
  input release and diagonal incoming routes, without vehicle rollouts.
- [ ] Reduce airborne impacts to short corridor cases, preserving required gate
  collection while composing obstacle clearance with stunt/landing control.
- [ ] Investigate the remaining pace/damage tradeoffs in broader Garden runs.
  Power maintenance is now above 80% in all eight fixed cases; that does not
  establish reliable high-speed landings and repairs in every race state.
- [ ] Broaden power-maintenance coverage across seeds, traffic and long races.
  Zero avoidable time below 80% is the target; genuinely long gaps between usable
  jumps are an explicit exception, not missed run-ups or insufficient tricks.

See [driver v57 handoff qualification](ai-repair-investigation.md#airborne-plan-handoff-and-checkpoint-corrections-driver-v57)
and [driver v56 run-up qualification](ai-repair-investigation.md#finite-wall-and-forecast-control-qualification-driver-v56).
Eight fixed short controls establish zero below-80 exposure. Pace and damage
remain measured separately; this is specific coverage, not a general race guarantee.

## Tick-spike follow-up

- [x] Reproduce simulation starvation with a single occupied asset worker. Move
  the simulation actor to the existing I/O runtime, preserving its deterministic
  schedule. The regression passes and all 303 existing active game tests pass
  concurrently, including the previous queue-overload cases.
- [x] Add planning dispatch/source-preparation attribution to cover the gap
  between measured control work and the complete tick.
- [x] Capture a clean 21,600-tick inventory with dispatch timing. The Stage 26
  dispatch gap is 4.50 ms of run-queue delay with 0.019 ms dispatch CPU.
- [ ] Attribute the remaining 72.94 ms original outlier outside the measured
  phases; its exact-state replay median is 0.25 ms. Do not call the tails solved.


- [x] Capture paced original outliers and compare nine exact state replays,
  separating simulation-thread CPU from planning-application waits.
- [x] Attribute contact-proof time between production vehicle updates and
  post-step safety queries; retain every tick's state-sequence hash.
- [x] Remove repeated material scans, proof-anchor construction and planar
  timestep/pitch calculations without changing any decision or physics result.
- [x] Check source-order material equivalence, the complete 21,600-tick sequence,
  active AI/repair/power contracts and a clean release full-grid sample.
- [x] Profile local planar wall scans and fixed corridor scoring; batch wheel
  obstruction queries and cache fixed geometry with exact result/state checks.
- [ ] Qualify remaining instruction/worker-queue outliers on target hardware;
  the approximately 1 ms whole-tick p99 target remains open.

See [spike attribution](ai-testing.md#contact-proof-spike-attribution-behavior-preserving-optimizations).

## AI planning/control follow-up, 2026-11-11

- [x] Add original-run planning-batch attribution: queue, per-car lead forecast,
  decisions, completion and readiness at the fixed application tick.
- [x] Measure full-minute paced batches on stages 7, 17 and 26 against complete
  untraced states; identify whether late work is queued, computing or returning.
- [x] Replace the batch's blocking scoped coordinator with awaited owned car
  tasks on the same pool. Verify unchanged states, lower typical completion
  costs and preserved deterministic application ticks.
- [ ] Attribute the remaining rare worker queue, lead-forecast and ready-task
  application transients with target-device instruction/scheduling profiles.
- [x] Isolate the two Garden repair failures using every-tick versus six-tick
  planning on the same damaged-car fixtures.
- [x] Keep fast obstacle feedback on the planner's corridor while preserving
  immediate escape from an overlapping obstacle. Verify repairs, displaced
  pillars, narrow approaches, missed gates and GGRS replay.
- [x] Add Linux thread-CPU attribution, identified slow invocations, active-bot
  counts, a full-minute paced sample and repeated late-tick snapshot reports.
- [x] Capture original before/after snapshots for slow ticks and replay them
  directly, preserving pending planning sources and RNG. Add an uninstrumented
  sampling control to distinguish tracing overhead from simulation work.
- [x] Resolve the low-power Tornado's brief repair-goal handoff. Departure accepts
  partial footprint overlap at the crest; the full repair/replay test is active.
- [x] Isolate the repeatable steering case: short wheel sweeps were repeatedly
  testing the entire forecast window. Add exact wall rejection and last-material
  lookup; preserve complete replay results and boundary/tie behavior.
- [x] Capture a three-stage inventory with original scoped stage clocks, Linux
  task counters and exact replays, alongside an untraced sampling control.
- [x] Separate ready-result collection from actual application waits; split source
  preparation into snapshot, digest and observation-copy intervals. Capture again
  without overlapping builds/tests and retain the per-case replay measurements.
- [ ] Cover the remaining dispatch/ECS gaps and reproduce simulation-worker queue
  saturation under concurrent game fixtures without weakening backpressure.
- [ ] Identify the instruction-level cause of nonrepeatable tails. Original
  costs move between perception, control, physics and unmeasured work; replaying
  a state does not recreate job readiness, allocation or host scheduling.

See [AI testing](ai-testing.md#ramp-edge-repair-handoff-and-original-state-capture-driver-v51)
for outcomes and measured limits. Keep added AI work directed at reproducible
navigation/flight weaknesses rather than expanding all forecast horizons.

The project is a Rust/Bevy Need for Madness multiplayer port. The presentation,
menus, AI and networking use native Rust/Bevy architecture; deterministic physics
retains the Java structure for comparison. Simulation ticks are independent of
display refresh. Server-hosted and casual P2P races share agreed content and
physics settings. See the README for launch, content and campaign configuration.

## Matched Java / 21 Hz / 120 Hz manifestation comparison

- [x] Generate fresh original-Java phase-grid summaries and selected trajectories;
  verify every native summary and selected frame against the source Rust path.
- [x] Compare frequency, contact-relative delays, response strength and physical/
  followed targets across seven clock/source-repair modes (5,047 runs).
- [x] Record per-contact angle and restitution: the source impulse law is unchanged,
  but front channels hit at flatter poses in the strong high-rate example.
- [x] Plot actual Java and Rust trajectories; retain bounded-study caveats.
- [ ] Improve the steep/faster high-rate family while preserving legitimate
  staggered responses. The current tests show materially weaker separated arcs;
  they do not justify eliminating the source mechanic universally.

See [matched manifestation findings](landing-manifestation-comparison.md).
No runtime physics, flag defaults or protocol changes.

## Third-contact and pending-channel trace

- [x] Account for centroid, projection, relative angular motion and reconstruction
  through the third reflection and final pending-wheel response.
- [x] Verify a real upward/downward mean trajectory while the final channel
  remains downward, without intervening contact or rebuild impulses.
- [x] Test centroid-preserving pose controls: earlier authored pitch does not
  remove the contact split; a level-roll control groups the front reflections.
- [x] Classify the same qualitative sequence in the independent native Java
  phase fixture, without declaring a source defect or equating unlike timings.
- [ ] Justify any change to the source's retained relative-channel behavior before
  adding another contact model, alignment rule or impulse policy.

See [third-contact findings](initial-landing-compression.md#third-contact-through-the-remaining-channels-rebound).
The long pending response is traced; runtime physics and default options remain
unchanged, and the player's exact incident still lacks an input recording.

## Saved landing contact boundary

- [x] Restore the independently Java-verified post-second-update state and
  partition exactly one authored interval, without rounded-rate comparisons.
- [x] Solve the pending probe's skin-entry time and isolate the first contact
  classification before pair rotation or body reconstruction.
- [x] Check that Java's kick-then-drift gravity and the adapted predictor give
  the same first-contact grouping across the tested partitions.
- [x] Reproduce late contact with only two subdivisions: approximately 385 ms
  versus 48 ms for the native update. Large high-rate turns are not required.
- [ ] Justify any further contact adaptation from source mechanics; these
  observations establish timestep sensitivity, not another missing multiplier
  or an independently demonstrated Java defect.

See [the contact-boundary findings](landing-contact-boundary.md). No runtime
physics, option or supported experimental model is added.

Validation: 607 simulation unit/integration tests pass, as do the targeted
partition test/report, strict all-target/all-feature simulation Clippy, formatting
and the fresh pinned Java oracle. The reference fixtures are unchanged.

## Free-compression clock factorization

- [x] Derive A−B*h from the saved post-impact state and reproduce the curve's
  exact saturation crossing, without changing runtime physics.
- [x] Separate frozen-pose timestep dependence from repeated pose feedback.
- [x] Match the independent scalar model to production turns across subdivision
  counts, with an identity tolerance for f32 arithmetic rather than bounce tuning.
- [x] Test authored-duration and instantaneous-limit measurement controls in
  diagnostics only; neither is an established source-preserving fix.
- [x] Trace the resulting third-wheel contact and remaining unreflected channel;
  pose controls do not support blaming the earlier pitch difference alone.

See [clock-factor findings](compression-clock-factors.md). The strong early
response is explained; no missing multiplier or new Java bug is established.

## Initial landing compression investigation

- [x] Trace measured/normalized shortening, all candidates, arbitration and
  reconstruction through the initial contacts and later weak-turn phase.
- [x] Reproduce strong compression on the update after the first capture; retain
  an active component test proving that this turn reaches the physical pose.
- [x] Isolate identical post-impact state over one authored interval without
  further contacts: more subdivisions turn farther, with essentially unchanged
  centroid travel. Initial insufficient compression is not the explanation here.
- [x] Reproduce negative shortening in the later stretched-pair phase, before
  angle conversion and arbitration; preserve source/native fixture controls.
- [ ] Qualify the nonlinear free-compression clock's finite-interval response,
  including saturation and the weak-turn transition. No runtime change yet.

See [initial compression findings](initial-landing-compression.md).

## Retained-body contact experiment: removed

- [x] Remove the alternative runtime solver, option, room/config plumbing and
  model-specific tests. Existing source-shaped physics is unchanged.
- [x] Keep a diagnostic reproduction separating temporary-probe contact from
  retained-corner clearance, and retain the solver/display reports.
- [x] Archive the measurements and explicitly withdraw the claim that this
  disagreement alone proves a faulty airborne impulse. No play-tested issue was
  demonstrated fixed; delayed rebound remains unresolved.
- [ ] Continue investigating the original late response against Java and the
  authored-rate control before proposing another contact-model replacement.

See [archived contact experiment](retained-contact-prediction.md). Content
identity is v89 and the wire protocol is 139 after removing the option.

## Latest AI cost work

- [x] Capture both the protected-navigation (~11 ms after the earlier fix) and
  genuine resource-search (~390 ms) physical states, including replay regressions.
- [x] Replace default exhaustive stunt admission with one-axis estimates,
  ballistic lift windows, shared source reward arithmetic and live feedback.
- [x] Remove seven full-physics repair-interception probes per tick; compare
  short ballistic holds against the actual current state instead.
- [x] Preserve explicit full-physics reference mode and its checked-command tests.
- [x] Verify captured full-power jumps, repair prerequisites, actual awards and
  GGRS replay; retain complete-track navigation checks.
- [x] Run simulation, AI, navigation and loading suites (494 active tests), strict
  Clippy and game/server checks. Captured tick medians are 0.055–0.057 ms versus
  8.4/369 ms in explicit full-physics reference mode on this workspace.
- [x] Isolate remaining goal-selection costs: 30 ground routes per power scan,
  including scans finding no eligible ramp. Share exact directed visibility
  within that query and let petgraph A* evaluate visibility/distance lazily.
  Both 60-second reference trajectories remain unchanged; fixed goal-query
  medians improve from about 10.5 to 4.8 ms (21 Hz) and 8.0 to 4.5 ms (120 Hz).
  Validation: 496 active tests, strict Clippy and game/server checks pass.
- [ ] Investigate remaining ground steering cost separately: one 120 Hz case
  still takes about 7 ms. Goal queries no longer dominate that case.
- [ ] Continue qualifying partial-reward jumps. The new low-power capture lands
  upright without damage but earns only about 30 power; the reference mode also
  falls short of full power there. Removing search does not solve every stunt.

## Current remaining work

- [x] Correct the body follower's per-tick speed-up using the fractional iterate
  of Java's authored smoothing recurrence. Add native landing visual angles and
  duration/subdivision/flag tests; retain source-step narrowing and physical snaps.
- [x] Repair display-introduced floor overlap after interpolation using the
  current model and physical reference pose. Actual physical burial remains
  allowed; a continuous bound avoids a pose jump at the floor. Move the old
  ignored qualification to active Bevy tests driving the same real side falls.
  See [render-pose clearance](model-clearance.md).
- [x] Compare physical/model tilt and each wheel's rebound across four native
  Java timelines and runtime 21/60/120/240 Hz. Straight tilted landings align
  closely; pitch-only timing did not establish a uniform physical speed-up.
  See [the joint comparison](landing-rotation-comparison.md).
- [ ] Continue the combined-angle contact/rebuild investigation: the remaining
  falling corner and source velocity guard differ by event grouping.
  No new physical slowdown or wheel synchronization is added.
- [x] Isolate the near-flat split-contact drift with native equal/unequal controls:
  the captured ~0.023 rate difference produces +8° over eight Java updates.
  The same authored-time response holds with 1/2/6/12/24 subdivisions, so this
  is inherited minimum-turn behavior, not a missing time-scaling term.

- [x] Expand the ghost-bounce search beyond the first small rebound, including
  combined angles, unequal wheel velocities, held inputs and full car geometry.
- [x] Preserve a longer multi-contact case and an independent native Java phase
  fixture: last wheel reflects at ~145 ms in Java versus ~433 ms at 120 Hz.
- [x] Isolate why a descending wheel channel survives after the chassis becomes
  nearly flat: temporary probe reconstruction discards relative position travel
  while retaining the channel velocity. An equal-duration component test
  reproduces contact with one coarse step but none with 6/12/24 subdivisions.
- [ ] Determine a justified contact-model adaptation for this remaining delay;
  no missing elapsed-time factor was found in the isolated probe travel. The
  exact quiet-landing-then-rise playtest symptom remains unqualified. See
  [the longer-delay evidence](high-fall-ghost-contact.md#longer-delay-search-2026-11-04).
- [ ] Investigate intermittent empty tracing capture in the existing
  `checked_ground_commands_do_not_repeat_contact_forecasts` AI diagnostic.
  It failed once in a parallel suite, passed in isolation, and passed in the
  serial simulation/content suite (610 tests). No runtime AI or physics behavior
  was changed by the landing investigation.

- [x] Use feasible on-route jumps to maintain full power before a large deficit,
  preserving deliberate-detour thresholds and safe stunt/landing admission.
- [x] Prioritize useful power opportunities before advanced attacks, and verify
  real power awards, no unnecessary off-route top-ups and exact rollback.
- [ ] Continue opportunity-aware power/pace qualification across complete packs;
  v34 fixes a reproduced under-rewarded Tornado jump with pitch tabletop choices.
  Track-wide average power alone does not distinguish absent jumps from weak tricks.
- [ ] Qualify lateral-tabletop ground run-ups before adding them to defaults;
  earlier ramp admission exposes a misaligned Stage 7 Nimi launch.

- [x] Investigate whether the remaining Garden pillar cases are actual traps,
  slow passage, or unavoidable last-second contacts; use small controller
  ablations before changing navigation again.
- [x] Move the tick-rate UI to main Settings, reuse native text editing, persist
  the validated preference, and remove rate steppers from track/lobby screens.
- [x] Review spreading AI planning work across ticks/background tasks without
  making task-completion timing part of deterministic race decisions.

- [x] Reproduce Lead Oxide trapping on the Garden of the King's pillar/rail
  sections (NFM 2 stage 7, content track 17), including displaced approaches.
- [x] Verify damaged attackers disengage while a higher-priority survival repair
  lacks a route or is cooling down; preserve explicit custom goal priorities.
- [x] Qualify the fixes against real tracks, resource decisions and rollback,
  retaining the pulled rendering/prediction performance improvements.

- [x] Qualify predictive ground steering: isolate the Stretch/Nimi obstacle
  regression, then check stage-1 pace, mixed traffic and bounded computation
  cost. Enable advanced presets after the existing full-track tests pass.
- [ ] Improve repair selection/interception beyond the corrected run-up path
  contract; three speed/power cases and the stage-3/7 observations remain weak.
- [ ] Improve stage-7 race-pack navigation/resources using saved goals and
  component tests; a 60-second evaluation still has no lap finishers.
- [ ] Resume isolated physics-extension investigations from the free-rotation
  and contact-reconstruction evidence below. Preserve source behavior unless a
  clock conversion or independently reproduced defect justifies a change.
- [ ] Playtest recent road-clearance and HUD changes on a graphical client.
  Recovery behavior and its hint are intentionally unchanged.

Completed feature checklists and earlier findings follow as an implementation
history; their passing checks do not close these remaining qualification items.

## Physics policy

The base port contains deterministic arithmetic, fractional state and obvious
elapsed-time conversions. Experimental scaling covers additional numerical clock conversions and
discrete-operator adaptations justified by subdivision, not unrelated replacement
gameplay rules. Intentional source-rule fixes
need an independently reproduced Java defect and the smallest justified repair.
Remove unsupported replacements rather than label ordinary Java mechanics bugs.
For remaining rate differences, investigate the cause before proposing another
behavior change. Preserve local Java fixtures and same-rate rollback checks.

## Work items

- [x] Remove unsupported physics replacements identified by the native evidence
  review: broad support fitting, weak-turn replacement, saved grip handoff and
  other policies without a demonstrated source defect. Review repair scope and
  record any remaining high-rate problems without tuning to test endpoints.
- [x] Investigate occasional frame drops. Inspect work performed every frame,
  allocations/asset churn and existing timing diagnostics; fix concrete causes
  and distinguish verified improvements from laptop-only observations.
- [x] Investigate the Recovery hint appearing while rotation is unavailable.
  Align the hint with actual height, support, release-latch and controller rules
  without silently changing the original recovery mechanic.
- [x] Remove the active Trick state label; replace Trick ready with “Airborne”.
- [x] Give each screen a consistent initial focus on entry. Preserve focus only
  while interacting within that screen, including settings and list updates.
- [x] Pause soundtrack playback while the actual pause menu is open; resume it
  from the same position on return.
- [x] Audit baseline effects against Java and add missing effects simply,
  particularly sparks while scraping walls. Avoid a new effects framework or
  expensive visual polish.
- [x] Fix the dim final center-line dash on tall ramps.
- [x] Prevent tall-ramp markings from showing through the underside.
- [x] Add a speed bar normalized to the car's full-power level-ground speed
  reference, using measured horizontal movement rather than throttle demand.
  Subsequently removed at user request because it was distracting.
- [x] Investigate NFM 1 stage 7 bumper rails and fix obstacle handling generally,
  with no stage-number or model-name special case.
- [x] Allow Enter/controller confirm to continue after the local singleplayer
  driver finishes or is wasted, even while the rest of the race is still active.
- [x] Audit soundtrack titles and replace stage-number/file-name display with
  meaningful song metadata where known; support custom music through the same
  per-file metadata structure.
- [x] Track best lap and complete-race times on deterministic ticks and display
  them on the result screen, including partial/local results and restart reset.
- [x] Run focused regressions, relevant full suites, formatting and strict lint;
  update this plan with results and remaining playtesting, then commit/push the
  work to the existing branch and PR.

## Validation and results

Completed the listed code changes and automated checks. Hardware qualification
and the open physics goals below remain.

### Physics cleanup and changed contracts

Removed the broad shared-plane orientation fit, size-relative weak-turn minimum,
saved drive-grip budget/lifecycle, premature whole-car support-latch clearing,
approach-only ground skin and visual-follower preservation during physical
snapping. Their helper/state code is gone. Qualified floor clearance, per-wheel
grip support, stale flat-contact rejection and native-evidenced control/wall
repairs remain. Independent Java fixtures were verified without regeneration.

The initial cleanup restored the original five-centimetre skin for separating
probes. The v86 adaptation below now changes this under the experimental flag.
Its implied one-step recapture speed is about 1.04 m/s at source duration,
6 m/s at 120 Hz and 12 m/s at 240 Hz. This is a concrete clock-extension
investigation, not evidence of a Java bug. Immediate Java drivetrain handoff
also retains short-step demand loss; the removed saved budget is not a repair
supported by native evidence. Neither was replaced with a compensating rule.

At the initial cleanup, eight simulation acceptance goals and two content sweep
goals remained optional diagnostics: banked/angled/small-step rebound escape, outward momentum,
reconstruction escape, drive reacquisition, and the traffic-policy passing
scenario. They relied on removed policies or prescribed an unqualified gameplay
result. Their code and explicit ignore reasons are retained. Source eligibility,
impulse, phase, motion-discontinuity and rollback contracts stay active. Passing
the active suite must not be read as resolving those gameplay goals.

### Presentation and controls

Recovery controller mapping now follows the actual recovery state as well as
trick state; the subtle hint accounts for held/release-latched directions.
The active Trick label is removed; normal trick-eligible air reads Airborne.
Screen entry resets focus; same-screen label/list edits retain it. Pause/Controls
pages pause existing and not-yet-created soundtrack sinks without restarting.
Wall scraping emits simple sparks even without a damage event. Authored road
paint uses Java's bright color treatment and upward-facing, backface-culled
ordinary stage meshes, fixing inconsistent winding and underside visibility.

The speed bar was removed after playtesting; power, damage and the conditional
power-reserve bar remain. The result screen shows fastest completed lap and
race time, or elapsed DNF time. Simulation ticks exclude countdowns; restart
resets timing. No extra saved data is introduced. Offline confirm continues
after local elimination/finish, with the same hint shown on that result.

MOD headers explain the stage-number labels and apparent racing-stage names.
Optional per-file `title` metadata now overrides those headers for original and
custom audio alike. Known title overrides preserve original gains/audio bytes.

### AI and frame performance

Fixed a general safety-volume escape error: a horizontal probe inside a low
barrier's margin previously chose its top as the exit, making every horizontal
escape appear blocked. Nonhorizontal queries retain Y checks. Real rail/post
models have clear detours in all cardinal placements, and a driving bot passes
the actual compound bumper posts at 21/120 Hz without contact damage.

The full stage-7 pack observation is deliberately not a performance claim:
at seed 0 over 90 seconds, 0/6 cars completed a lap at 21 Hz and 2/6 at 120 Hz;
1 and 2 cars were wasted respectively. Cars progressed to different checkpoints
and locations. General racing pace, power management and recovery still need
improvement; the small reproducer does not establish that every observed
rail struggle is solved. `report_bumper_rail_pack` retains this experiment.

The detour graph now prefilters solid colliders overlapping its complete
origin/end height span once per search. Every candidate edge retains the same
face test and stable tie-break. Differential tests check exact selected collider
and distance against the full scan, including changing-height rays. The fixed
90-second stage-7 pack printed exactly the same 14 result rows before/after
pruning; its measured test runtime fell from 15.13 to 8.49 seconds in this cloud
run. This is a bounded CPU observation, not a laptop frame-rate guarantee. The
optimized stage-26 finishing check also passed in 40.16 seconds; its earlier
full content suite took 139.86 seconds and was dominated by that check.

Removed deep polygon comparisons when snapshot geometry shares an Arc; tiny
particles/stars now share low-resolution icospheres instead of dense UV meshes.
Degraded frame pacing logs slow-frame count, worst duration and largest observed
simulation frame advance (not replayed tick count), with no healthy-frame spam. These address concrete waste and
provide evidence for the laptop; they do not establish the cause of every
reported frame drop.

Later CPU/GPU phase profiling at 2880x1920 showed roughly 6 ms of GPU work but
long fixed-simulation tails from predictive bot replans. A dedicated four-thread
forecast pool preserves candidate scores and comparison order while reducing
six-bot 120 Hz predictive means by about 50-62% in the measured implementation;
stage-26 p99 fell from 16.14 to about 5.3 ms. Enable wall-clock phase logs
with `RUST_LOG=warn,nfm_game::display::performance::cpu=debug` or GPU pass timestamp
queries separately with `RUST_LOG=warn,nfm_game::display::performance::gpu=debug`.
The idle menu isolates the remaining native-display cost from simulation: at
2880x1920, HDR and 4x MSAA settle near 96-97 FPS (about 10.3 ms), while the same
native mode with HDR disabled and a 2560x1440 window with HDR disabled both hold
about 120 FPS. The HDR profile adds a floating-point scene target and a roughly
0.6 ms tonemapping pass; the ground pass also rises from about 2.4 to 3.4 ms.
This is not a fundamental Bevy/HDR or Radeon 780M ceiling: a temporary stock
Bevy control containing only a camera, light and cube held roughly 119.7-120 FPS
at 2880x1920 with 4x MSAA in both HDR and LDR after shader warmup. The remaining
cost therefore belongs to the NFM scene or custom render path. Mailbox
presentation and a third queued frame did not improve it, and making the broad
ground material unlit regressed it, so none of those experiments remain in the
product configuration.

Systematic scene subtraction then isolated the generated decorative ground:
the base alone approached 120 FPS, while the two overlapping patch layers
accounted for most of the remaining ground-pass cost. The previous adaptation
also diverged materially from `Medium.newpolys`: it used the mountain seed and
floating-point outlines, omitted tracker avoidance and patch brightness, and
covered approximate object bounds. The compatibility layer now reproduces the
Java RNG seed (object count plus final ground color), integer truncation,
in-place smoothing, tracker avoidance, brightness and painter traversal against
a direct Java fixture. Presentation precomposes the two Java polygon passes
once at stage load and draws one textured ground surface. At native HDR this
reduced the steady stage-1 ground pass from roughly 2.9-3.0 ms to 1.45-1.55 ms
and raised the menu from roughly 100 to about 117 FPS. Half-metre nearest-neighbor
texels retain the source's un-antialiased style; all built-in bakes take about
47-276 ms in the optimized development profile and range from 1.1 to 16 MiB.

A direct seven-car Four Dimensional Vertigo profile then separated raw scene
complexity from modern rendering overhead. At 2880x1920 HDR, the named GPU
passes total only about 4 ms, but 4x MSAA limits uncapped throughput to roughly
100-103 FPS. Disabling MSAA reaches about 157 FPS. The production compromise is
2x MSAA plus one 60-metre directional-shadow cascade used only by cars and
wheels. Static scenery retains its authored `gshadow` polygons and never casts
into the dynamic map. This configuration reaches about 137 FPS uncapped with
HDR after warm-up, leaving practical headroom for a 120 Hz FIFO presentation.
The persistent display menu defaults to 2x MSAA and can switch the active race
camera live between 2x and 4x for users who prefer the extra edge coverage.
A later FIFO verification attached to
the compositor's 60 Hz primary output and correctly capped at 60, so it does not
constitute a 120 Hz pacing measurement. Stage 26 also costs more fixed-loop CPU
than stage 1 with six bots, but the renderer remains the limiting pipeline stage
in the profiled configuration; the solo control did not account for the 4x-MSAA
gap.

### Verification

- Java oracle: all pinned fixture families verified unchanged.
- Simulation: all active tests, including source fixtures and rollback, pass
  after deliberate timing-state checksum updates. 359 unit checks pass;
  80 optional reports/goals remain ignored.
- Game/UI: 284 tests passed, with 8 optional hardware/report checks ignored.
- Content: library, loading (20 checks), landing matrix/sweep, manifest and
  continuity suites pass. The stage-26 finishing target remains active.
- Strict workspace Clippy, formatting and whitespace/diff checks pass.
- Network/config/server regressions pass sequentially, including host crash
  recovery, handoff and spectator serialization. The initial parallel run had
  one timed election failure; no networking behavior was changed to mask it.
- Final title-loader/playback checks pass (10 tests).
- The 549-step source recording reproduces every previous hash when encoded
  in the old layout. Its Rust checksum fixture was then refreshed for timing
  fields and removal of the budget tag; no Java fixture was changed.
- CPU tests verify ramp marking normals, culling and authored brightness. An
  optional real render readback test was added but cannot run here: no GPU is
  available. Road-paint appearance, sparks, controller feel and laptop stutter
  remain hardware playtesting items.


## Follow-up: isolated contact-skin investigation (v85)

The [contact-skin clock study](contact-skin-clock.md) adds 90 independently
executed Java cases and three focused Rust checks. Equal elapsed-time
subdivision after an actual impact isolates lost upward motion at the original
projection, with the same outgoing velocity, gravity and zero rotation.
A six-part update cancels all 16.5 cm of upward travel that a one-part update
retains. Ordinary and raised ground agree. This establishes a concrete
short-step mechanism without claiming every bounce discrepancy has one cause.

At this investigation stage, runtime physics was unchanged. Scaling the skin and excluding departing probes
both help the isolated case but have different semantics. The study documents
their native behavior differences and recommends testing separating-contact
handling as an explicit contact-policy experiment, rather than misclassifying it
as an established Java defect or an obvious time conversion.

Validation: all active simulation checks pass (350 unit checks plus integration
and replay suites); the Java oracle verifies the new 90-case family and all
previous fixtures unchanged. Focused strict Clippy and formatting also pass.

## Follow-up: experimental contact adaptation (v86)

Timestep extension includes adapting discrete operations that swallow small
motion, not just multiplying rates by elapsed time. The experimental flag owns
those demonstrated adaptations; no third flag was added. Java bug fixes still require independent native source-defect evidence.

A small `MotionStep` admission method retains the five-centimetre spatial margin
and leaves resting, approaching and penetrating probes eligible. Exterior probes
moving away from the plane retain their free travel. Both the ground and raised
horizontal tracker paths use it. Restitution, temporary probe geometry, source
comparison, slope feedback and the original ordered tracker pass remain intact.
There is no new state, timing cutoff or tuned coefficient.

The actual-impact component case now rises 16.5 cm over the same elapsed time
with 1/2/4/6/12 subdivisions, with zero erased travel and the same velocity.
Penetration resolves even while separating; return landings keep the source
restitution response. Four simulation rebound scenarios and two content sweep
scenarios are active again. Current simulation results: 357 unit checks pass,
75 optional reports/goals ignored, plus all source and replay integrations pass.
Content landing matrix/sweep, continuity and full loading suites pass, including
the stage-26 finisher. The remaining optional angled-clearance threshold, drive
handoff and traffic goals remain separate investigations rather than tuning
requirements for this change. Native weak-departure behavior may differ with
experimental scaling enabled; the exact source path remains available.

Content agreement advances to v86; no wire/snapshot fields change (protocol 129).

Validation also covers the actual game schedules (six offline/P2P/countdown
checks), scheduled rough-road continuity, strict workspace Clippy and formatting.
A controlled larger-bounce before/after report has 17/18 identical rows; the
240 Hz side bounce changes by about 2.6 cm. All saved 21/120 Hz rows stay
unchanged, including their remaining height differences from Java. The change
fixes the isolated short-step loss, not every staggered bounce. See the study
for the bounded observations and next investigation.

## Follow-up: saved pitched-landing investigation

The [60-degree pitch trace](pitch-landing-trace.md) verifies the full source
comparison before inspecting 21/120 Hz event timing. It adds 60 independently
executed Java free-rotation cases and small tests for the weak-response/rebuild
residual and the contact momentum budget. The source's weak response can retain
a rigid tilt even after virtual probes pass through level; reconstruction then
removes their relative deformation while preserving their common centre.

The saved 120 Hz front pair hits 91.67 ms after the rear reflection, versus about 48 ms in Java/21 Hz,
and at a smaller angle. Existing gravity and the source tilt bonus fully account
for its reduced upward momentum. No unexplained restitution multiplier was found.
The report distinguishes temporary-probe residuals from actual car teleportation.

Three disposable angular-clock/contact experiments did not resolve the coupling
and were not retained. Runtime physics, source fixtures already checked in,
model v86, wire format and the recent contact-skin adaptation remain unchanged.
The next component is weak rotation plus reconstruction/contact progression,
with airborne post-rebound controls, not bounce-strength tuning.

Validation: 361 active simulation unit checks pass, with 76 optional reports
ignored, plus all simulation source/replay integrations. The Java oracle verifies
all existing fixtures and the new 60-case free-rotation family. Focused strict
Clippy, formatting and diff checks pass. No game/network/runtime code changes
were retained, so this work does not require a physics/wire version increment.


## Follow-up: isolate free rotation from contact history

The [equal-state interval follow-up](pitch-landing-trace.md#equal-state-interval-follow-up)
adds a ballistic-centroid/channel invariant test across 60 free-flight intervals,
an optional evolved-rotation subdivision report and a report resuming identical
actual rear-release snapshots at 21/120/240 Hz. No final-angle or bounce-height
parity target was added.

The saved post-rear-impact pitch turns 52.59 degrees in one authored-duration
experimental step, versus 49.70 in six subdivisions. From identical complete
rear-release states, front-contact times differ by at most about 6 ms in the
measured cases. The earlier 44 ms difference was rear-relative; the original
120 Hz front reflection is only about 12 ms later than Java in absolute time.
Earlier first-rear reflection accounts for much of the longer inter-pair interval.
Temporary probe rebuilding is therefore not sufficient evidence of a new bug.

A disposable removal of the weak angular minimum left front-impact timing
unchanged and was restored. The existing fallback already advances in authored
time. Runtime physics remains unchanged; do not add rotation or restitution
solely to recover the saved coarse-step height. Further contact-phase comparison
should be driven by playtesting, with first-contact history kept explicit.

Validation: all 362 active simulation unit checks and 35 simulation integration
checks pass (78 optional reports ignored). Both new reports were also executed,
as was the saved pitch report after restoring the disposable runtime edit;
120 Hz clearance remains 110.23 cm. Strict simulation Clippy, formatting and
diff checks pass. No Java fixture, model or wire-format update is needed.


## AI movement foundation and automated evaluation

Implemented and qualified with the [AI testing workflow](ai-testing.md). Driver
agreement advances to v15 and protocol to 130; physics remains v86.

- Kept ordinary arcade steering; disposable steering-unwind/turning-circle
  replacements did not represent the source tyre slip and were removed.
- Path memory owns a goal/checkpoint/lap epoch, expires on airborne suspension,
  and keeps physical arrival waypoints distinct from steering offsets. A finite
  corner preview spends its lookahead reaching the incoming corner first, then
  may follow a clear outgoing shortcut. Visibility edges reuse a
  conservative local collider subset, with differential query tests.
- Retained displacement-based immobilized recovery. A signed target-progress
  trial made moving cars reverse during navigation failures; it was removed.
  Reverse steering now uses the active local path rather than a blocked final goal.
- Added bounded car-specific stunt rollout with both stored opposing actuator
  channels, source award-aware tabletops, and handling-derived stopping rotation.
- Shared finite ramp approaches support complete elevated repair and optional
  power-building goals, with bounded commitments/failure memory. Power detours
  and tabletops are available to profiles but not forced into the advanced default.
- Added real-input resource execution and rollback tests at 21/120 Hz, movement
  cache lifetime tests, capability gates and predictor-vs-solver checks. Existing
  content budgets remain unchanged. The old full-track claim that a higher
  cruise limit must always win was replaced by a valid straight-line pace
  contract, while both full-track profiles must still finish within 200 seconds.
- Added `nfm-tools ai-eval` with a config-driven multi-seed/rate real-race report,
  optional full-state replay verification, per-car pace/power/damage/stuck/goal
  metrics and content fingerprint. No mocks, GUI driver, network protocol or CI.

The measured packs remain mixed; new capabilities do not qualify the defaults
as expert drivers. Stage-7 completion/survival remains poor and regresses in
some cases. The testing document records the exact bounded before/after
comparison and next diagnostic target. No existing content budget was relaxed.

## User follow-ups after AI foundation

- [x] Recovery hint: reproduced the source height/release latch gates at 21/120 Hz.
  A shared read-only `AerialControl` query now serves AI and HUD. Unrelated
  residual angular motion no longer advertises permission for a held latched
  direction; balanced pitch has no Recovery translation. AI releases blocked
  directions and omits the handbrake that otherwise brakes in Recovery. Human
  input/physics rules are unchanged.
- [x] Last/top ramp dash: source `takeoff.rad` authors its lower centre marks
  at RGB 173, then 169, then 138 at the top; `uprise.rad` uses 173 on its slope
  and 180 on top. Java Plane's gr(-14) path multiplies the authored brightness
  by one rather than making all paint equal. Preserved those intentional asset
  colours and extended the unlit/upward-winding/backface-cull check to takeoff.
  No new material or shader was added. Visual GPU qualification remains local.
- [x] Automated AI testing: documented capability contracts, complete real-input
  goals and repeated race evaluation, with censored lap results, holdouts and
  separate pace/survival/resource evidence. Stage 7 is the next useful narrowed
  reproduction, not a reason to fit another stage-specific parameter.

Validation for this AI foundation: 371 active simulation unit checks and all
35 simulation integrations pass (78 optional reports remain ignored). All 20
active content-loading checks pass with their existing budgets. The full game
suite passes 270 checks (five opt-in GPU checks ignored). Config, tooling, server
and the complete serial network suite pass. A timing-sensitive UDP liveness test
failed under the parallel run and passed both in isolation and in the full serial
run; no network timeout or test budget was changed. Strict sim/content/tools/game
Clippy, formatting and diff checks pass. Two complete evaluation runs reproduce
all 18 final checksums and per-car results. No GPU playtest was available here.

## Car role preferences and racing-focused flight

- Added optional per-car TOML sidecars for all 16 built-ins and custom RADs,
  using one strict bounded schema. Neutral defaults preserve optional content;
  zero weights exclude automatic roles. Preferences leave physics unchanged.
- Automatic menu assignment uses weighted candidate matching with augmenting
  paths, preserving a feasible encounter mix without consuming the only suitable
  combat car for an earlier racing slot. Infeasible mixes use each remaining
  car's allowed roles. Explicit profiles and campaign assignments are preserved.
- Custom sidecars accompany host-bundled cars through validated/hash-checked
  lobby transfer and cache materialization. Final profiles remain the runtime
  agreement; no content reads occur inside the simulation.
- Focused racer now prefers a feasible forward flip through a reusable ordered
  maneuver policy, keeping one scoring maneuver per flight and the shared glide
  assistance. The ordinary 350 ms landing guard remains. Added actual forward
  flip/power reward and full-power glide/landing replay scenarios at 21/120 Hz.
- AI agreement advances to v16 and wire schema to 131. Physics stays v86.

Validation: all 372 active simulation unit checks and 35 simulation integrations
pass, including the new actual forward-flip/reward and full-power glide cases.
The full content suite passes, including custom sidecar transfer, hash/schema
validation, all original loading budgets, weighted matching and neutral defaults.
All 271 active game checks pass across the full run plus an isolated retry of one
regional migration timeout; five GPU checks remain opt-in. The complete serial
network suite passes on retry after the previously observed setup-liveness
flakiness. No timeout, budget or networking implementation was changed. Strict
sim/content/game/tools Clippy, tooling tests, formatting and diff checks pass.
These capability checks do not establish improved whole-race focused-racer pace.

## Queued after predictive AI work

- [x] Investigate rough-road patches along road edges visually overlapping or
  obscuring the car. Reproduce with current rendering before deciding whether
  the remaining issue is geometry, depth ordering or actual vehicle penetration.
- [x] Attribute wasting announcements: show “You wasted {name}” when the local
  player is responsible; retain “{name} was wasted” for other cases. Use the
  existing unambiguous car/player naming and confirmed wasting attribution.
- [x] Add compact UI status indicators for sound effects and music being on/off,
  driven by the actual audio state and kept in sync with controls/settings.
  Review other existing toggles for useful status feedback without cluttering
  the driving HUD or introducing unnecessary new settings.
- [x] Reproduce player recovery rotation failing while still above the recovery
  height threshold. Check actual input latches, opposed channels, contacts and
  coupled rotation rather than assuming the height gate explains the report.
- [x] Campaign selection: a fresh application launch opens the highest unlocked
  stage for that campaign. After racing, select the actual last-played stage on
  a loss/exit, or its next stage on a win, even when replaying an earlier stage.
  Preserve the existing car-selection transition and final-stage bounds. Runtime
  last-played selection remains session-only; saved campaign progress determines
  the initial stage next launch.

## Predictive motion foundation

- Added isolated, forkable production-physics vehicle forecasts, with copied
  integration/actuator/RNG state and shared terrain. Core tests check exact
  equivalence against actual isolated simulation ticks and branch independence.
- Advanced flight admission now evaluates actual coupled maneuver/landing
  outcomes, including ordinary Down lift and balanced Up+Down preparation. A
  low-power flight completes a real trick and gains power at 21/120 Hz where
  neutral-flight admission rejects it. Policy height/count/time limits remain.
- Initially added opt-in ground input-sequence search with actual corridor
  origins, per-tick steering pulses and feedback throttle. At this point it
  regressed some full-track detours/traffic and retained the direct default.
  The later qualification below addresses those regressions and enables advanced
  presets; see `docs/ai-prediction.md` for current behavior and measured cost.
- AI agreement v17, protocol 132, physics v86. Runtime physics is unchanged.
- Recovery investigation: a new sustained real-solver case at 21/120 Hz covers
  each single direction at banks 0/45/90/180 while remaining above the recovery
  gate. Rotation continues; a 90-degree bank couples pitch inputs into heading.
  Existing release-latch and controller Recovery mapping tests remain. This has
  not reproduced the reported lockup; no speculative physics fix was added.
- Campaign return selection is session-only and independent of unlock progress.
  Earlier-stage replays, win/loss/explicit exit, final stages and a fresh-load
  highest-unlocked selection have actual menu transition coverage. Reset clears
  the session return location as well as saved progress.

Validation: all 379 active simulation unit checks and 35 integrations pass;
79 optional reports remain ignored. All 86 active content checks pass, including
existing full-track loading/pace budgets. All 272 active game checks pass (five
GPU checks remain opt-in), including real campaign menu transitions and existing
controller Recovery mappings. Config/tooling and the full serial network suite
pass with localhost socket access enabled. The initial sandboxed network/game
runs rejected TCP/UDP binds; those permission failures were not treated as game
regressions. Strict sim/content/game/tools Clippy, formatting and diff checks pass.
No graphics playtest was available; the reported Recovery lockup is still open.


## Road clearance, wasting feedback and local status

- Tan dirt shoulders: reproduced displayed-tire penetration from decorative
  post-solve rocking (4.8 cm at 21 Hz; 2.0 cm at 120 Hz in the saved setup).
  Display poses now preserve the lowest physical wheel anchor's vertical clearance,
  with no fixed lift, new shader, depth change or simulation adjustment. Grounded
  upright cars retain their rocking; airborne/capsized poses are untouched.
  Real-solver geometry tests reproduce and reduce that overlap below 5 mm.
  See `docs/rough-road-presentation.md`; GPU appearance still needs playtesting.
- Wasting announcements use deterministic recent car-contact attribution.
  The most recent participant receives credit within Java's 70-reference-update
  window, expressed in elapsed simulation time. Elimination freezes the credit;
  repair/restart clear it. Confirmed snapshots drive “You wasted {name}!”;
  spectators never claim personal credit and also see slot zero's elimination.
  Collision response and damage are unchanged. Wire schema is 133; race
  agreement includes collision-credit rule v1; the movement model stays v86.
- Music/effects status now shares a compact vertical layout with the soundtrack
  title. It reads actual category mute/volume state after playback updates,
  distinguishes paused music, and reserves space above the race counter row.
  No new setting or saved state is introduced.
- Recovery is now reproduced with residual wheel momentum. Original Java also
  balances accepted Left/Right input at a nearly stationary angle, above the
  height gate with clear latches. Added 168 exact per-tick Java observations
  and modern 21/120 Hz characterization alongside the existing equal-wheel
  case that continues rotating. The earlier no-reproduction finding is
  superseded. The user requested understanding rather than a fix: recovery
  physics and the HUD permission cue remain unchanged. See
  `docs/recovery-controls.md`.

Validation: all 383 active simulation unit checks and 35 integrations pass;
79 optional reports remain ignored. All 86 active content checks pass. The final
serial game run passes all 277 active checks (five GPU checks remain opt-in).
The complete serial network/server, config and tooling suites pass. Parallel
game runs each hit a different lobby/migration timeout; the isolated lobby retry
and the complete serial game run pass without changing deadlines or test budgets.
The pinned Java oracle regenerated its existing fixtures unchanged and added
168 recovery observations; Rust compares these per tick. Strict Clippy,
formatting and diff checks pass. No GPU visual playtest was available here.


## Recovery release evidence

- Extended the original Java recovery runner with a hold/release scenario in both
  directions. Forty-two held updates establish an eight-update stationary balance;
  eighteen neutral updates then prove physical and displayed rotation reverse
  while the original input actuator is still fading. Height/contact/latch guards
  remain valid throughout; there is no mid-test pose or wheel-velocity reset.
- Added 120 per-tick Java fixture records and a Rust source-parity test, sharing
  setup/assertions with the existing 168-observation recovery fixture. The test
  distinguishes passive counterrotation from Java's later release-counter
  undershoot. Runtime recovery physics and its HUD remain unchanged.

Validation: the complete pinned Java oracle passes, including both hold/release
assertions. Rust passes all 12 active recovery-filter checks (two optional reports
ignored), including per-tick comparison with the 120 new observations. Strict
sim/tools Clippy, formatting and diff checks pass. No gameplay code changed.


## Ground steering qualification and Freeplay follow-ups

- Corrected the predictive path interface: arrival corners remain distinct from
  temporary steering refinements, and a pending checkpoint must pass the existing
  production predicate before its outgoing segment can count as progress.
- Separated safety stopping from racing-line cost. It can prevent a collision,
  but cannot park simply because starting a turnaround increases distance.
  Real-solver turnaround and barrier tests cover both sides of this distinction.
- Added monotonic safety-cost pruning with bounded/unbounded equivalence checks.
  Six 60-second race checksums remain identical before/after this optimization.
  Advanced presets now enable ground prediction; basic/custom defaults do not.
  AI agreement advances to v18; wire schema stays 133 and physics stays v86.
- Existing content-loading/pace budgets pass with prediction enabled, including
  the full stage-1 car pool, stage 26, mixed traffic and Stretch/Nimi. The new
  explicit predictive Stretch check uses the same 90-second bound at 21/120 Hz.
  See `docs/ai-prediction.md` for measured pace, mortality and release-build cost.
  Stage 7 remains unqualified as a strong racer; no thresholds were relaxed.
- Freeplay browsing now has a separate Multiplayer category for the five bonus
  maps (28–32). NFM 2 membership comes from its campaign data. The shared final
  party remains in both campaign categories; campaign progression is unchanged.
- Confirming Freeplay results returns to its track picker, retaining player
  car/paint, race settings and the session bot pool. Start chooses fresh opponents
  and a fresh seed, as requested. Campaign continuation retains its car-picker
  behavior. The continuation request is named for singleplayer and is not sent
  by online result handling.


Validation: all 423 active simulation checks and 87 active content checks pass.
The serial game run passed 278 checks and exposed a stale Custom-category test;
after updating its navigation and checking shared track identity before handoff,
that test passes in isolation with its original deadlines and post-handoff
content assertions. The regional-flow timeout from the first run passes both
in isolation and in the second complete run. Five GPU checks remain opt-in.
All 122 network/server/config/tooling checks, strict Clippy, formatting and diff
checks pass. No GPU visual playtest was available. Recovery and runtime physics
remain unchanged.


## Tan shoulder overlap follow-up

The reported overlap remains reproducible in the actual tan shoulder geometry:
`sideoff` and `bsideoff` have metre-high decorative relief over flat collision
trackers. The earlier tire-clearance test used a flat plane and missed this
separate source of occlusion. Extended the existing ground-art preparation to
include grade-4 mixed road/shoulder models, retaining colors/normals and solid
ramp geometry. No simulation, shader or per-frame correction was added. See
[rough-road presentation](rough-road-presentation.md) for scope and regression
coverage. Graphical playtesting remains open.


## Repair run-up path contract

- Reproduced weak repair execution across a 24-case speed/power/rate matrix.
  Ramp goals were passing a moving steering point as the route corner and
  omitted the continuation from the crest toward the ring.
- Repair and power run-ups now publish stable entry/exit waypoints through the
  existing driving interface. Repair goals include the ring as their outgoing
  waypoint. The driver owns steering refinement; the solver is unchanged.
- Actual repairs improve from 12/24 to 21/24 in ten-second capability runs.
  Tests cover fixed waypoint contracts, real repair outcomes at several entry
  speeds and exact rollback. The original stage-1 repair succeeds at both rates.
- Repair quality remains open: three matrix cases still miss, and stage-3/stage-7
  thirty-second observations still record no repairs. Preserve these diagnostics
  rather than claim general repair competence from one ring.
- AI agreement advances to v19; wire schema 133 and movement model v86 remain.


Validation: all 425 active simulation checks pass, including rollback through
real repair attempts. All 21 track-loading/pace checks and the active stage-1
repair test pass with unchanged budgets. Optional speed/power and six real-track
reports were executed. Strict sim/content/game Clippy, formatting and diff checks
pass. Runtime physics and ground rendering are unchanged in this pass.


## Repair willingness and shallow ground relief

- Negative repair searches no longer start/restart the failed-attempt cooldown.
  Ground searches have their own bounded 10 Hz cadence; airborne opportunities
  remain tick-local. Failed-attempt cooldown and power/progress inhibition remain.
- Repair reachability includes sustained balanced lift/boost and its resulting
  landing deadline. A formerly rejected flight is proven with actual ring capture
  at 21/120 Hz. Ramp width filtering reserves one radius per edge, with a test
  accepting a fitting lane and rejecting a narrower-than-body lane.
- A real stage-7 test distinguishes choosing a repair goal from succeeding at
  repair. The damaged Tornado Shark now selects repair in the first ten seconds
  at both rates. Stage-3 compound-ramp/auxiliary-road planning remains open.
  The optional admission trace records distance, height, ramp availability and
  query acceptance without treating zero repairs as proof of zero attempts.
- AI agreement advances to v20. Its search timer is part of rollback state/digest;
  wire schema remains 133 and physics remains v86.
- Ground artwork now has shallow real relief rather than being completely flat:
  at most 5 cm per source model, with colors and original shading normals intact.
  This is a simple visual prototype, not Java-height parity. It adds no render
  pass or shader; full-height artwork still needs a different rendering design.
  See [rough-road presentation](rough-road-presentation.md). GPU review is open.


Validation: 428 active simulation checks, both real-track repair contracts,
21 content-loading/pace checks and 116 presentation checks pass. The new admission
trace was executed on stages 3/7 at 21/120 Hz. A five-second release-build stage-7
report with six damaged Tornado Sharks measured 1.31 ms mean, 5.64 ms p99 and
7.62 ms maximum step cost here; these are local observations, not laptop budgets.
Strict Clippy, formatting and diff checks pass. GPU appearance remains unverified.


## Full-height non-solid road artwork

- Removed the flattening/5 cm cap from green rough-road and tan shoulder art.
  Source height, colors and lighting normals now survive mesh preparation.
- Draw genuine ground/background first, painter-ordered decorative relief next,
  then ordinary solids, within the existing Bevy opaque pass. Relief does not
  write depth, so it cannot bury cars; walls/cars keep normal mutual occlusion.
  Existing transparent rendering follows normally.
- Use Servo/WebRender's polygon splitter for intersecting artwork. A static BSP
  supports perspective eye-position and orthographic ordering, coplanar source
  layers, and menu overview visibility. Camera changes update indices only when
  order changes; they do not reconstruct the source geometry or tree.
- Reuse standard Bevy material shaders and prepared draw commands. Queues are
  restored after transparency and discarded for retired views. There is no new
  relief shader, camera, full-screen texture, depth copy or attachment round trip.
  The small custom opaque-pass integration is pinned to Bevy 0.20.
- Rejected support-plane fragment depth after a real grazing-view test exposed
  its undefined above-horizon projection. Explicit draw ordering handles this
  without a fallback depth policy. See [rough-road presentation](rough-road-presentation.md).
- All 32 built-in stages prepare successfully. The largest relief mesh (stage 18)
  expands from 2,293 source triangles to 8,524 split triangles. Its ordering-only
  traversal averaged about 0.17 ms here; this is an optimized-test local
  observation with other checks running, not a laptop performance guarantee.
  Index changes currently re-prepare the Bevy mesh, including its vertex data.

Validation covers all 283 active game checks, including menu/network flows,
and the focused presentation suite. Six offscreen graphics tests and two optional
geometry reports were executed using software Vulkan. New checks cover original
source height/attributes, intersecting geometry against an independent ray
oracle (including spatial partitions), low-angle silhouettes, real car and wall
visibility, HDR/SDR, MSAA, camera movement, hide/re-show and retained queues.
A stationary camera emits no mesh modification. The graphics harness compiles
pipelines synchronously to avoid capturing a scene before its car shader is ready;
runtime compilation is unchanged. Strict game Clippy passes for
all targets/features. Laptop visual/performance playtesting remains useful.
Physics, simulation agreement, AI v20 and wire schema 133 are unchanged.


## Next AI work: shared capabilities and hierarchical plans

The [AI improvement plan](ai-improvement-plan.md) records the agreed direction
and proposed implementation sequence: baseline failures, explicit objective/task
ownership, navigation qualification, proactive power maintenance, power/speed
prerequisites for repairs, then richer racing and combat. It preserves the existing
production-physics forecasts and deterministic ECS foundation, and replaces
selector paths incrementally. This planning update changes no runtime behavior.

## AI resource plans and strategic repair decisions

Implemented the objective/task slice of the [AI plan](ai-improvement-plan.md).
Sense → Think → Control → Act has one input writer; the car shares navigation
and power planning across racing, repair preparation and combat objectives.
Stable ramp origins and usable launch-lane bounds prevent repeated replanning
and point-target run-up stalls. Persistent plans/timers remain canonical rollback
state; derived task/control components do not enter snapshots.

Advanced racers deliberately seek route-compatible power opportunities, compare
forecasted landing rewards/protection, and can prepare Up/Down/combined inputs.
Focused racers allow three qualified maneuvers. Repairs can retain their objective
while waiting for a convenient approach or earning power first. Race-position
policy considers detour cost, remaining route distance, projected leads and any
opponent entering the final lap (including when the driver is lapped). Survival
roles retain a different investment preference. No physics or input bonuses.

The evaluator now reports active time below 80/90% of power maximum 98, repair
request-to-completion delays, waiting/preparation and unresolved requests.
[The comparison](measurements/ai-resource-v21.csv) includes 120 bot-runs per
version on stages 1/3/7/26/16 at 21/120 Hz. Power outcomes improve in several
cases, but pace/survival results are mixed. This does not qualify universally
stronger drivers. Stage 7 remains a navigation weakness, and two unchanged
stage-1 pace checks fail: Drifter's four-lap budget and the seed-1 mixed pack's
35-second front-pack count. Keep those budgets and investigate the moving loops
near the lower turn through `report_stage_one_resource_plans`.

Small tests qualify strategic versus urgent repair, a successful preparatory
trick followed by a real elevated repair, actual protection renewal, varied
run-up speeds and exact replay. Original Java-reference/physics tests remain
unchanged. Game/menu checks and network/server integration suites pass; the
latter required loopback access. A frozen-clock network setup test now permits
its real UDP retry timer to advance after an initial WouldBlock. Strict Clippy
passes. AI agreement is v21 and wire schema 134; the physics movement model is
still v86. See [AI testing](ai-testing.md) for qualification limits and measured
planning cost; episodic searches are not yet a laptop frame-time guarantee.

## AI v22: checkpoints constrain progress, route hints can evolve

Replaced the monotonic advisory-waypoint cursor with the existing tick-local
projection onto the route leading to the next required checkpoint. Removed its
capture-radius setting and outgoing-marker bookkeeping. Shared racing guidance
now follows collinear hints to a bend/gate, aims ahead on that segment, and
updates after displacement. All profiles default to the same 450 ms guidance
horizon. The first lap excludes the artificial finish-to-departure closure;
later laps can use it. This prevents a long stage's closing segment attracting
cars travelling along the outbound road.

Ground rollouts root racing corridors at the current car. They evaluate actual
gate collection even when a local detour replaced the immediate target, and can
compare three bounded rolling-slowdown sequences followed by acceleration.
Parking is inadmissible as a progress slowdown; the existing emergency stop
policy remains intact. Explicit power/repair run-ups retain their launch
alignment. A blocked intermediate hint no longer becomes the destination of an
obstacle detour; the current straight segment's bend/gate supplies that bound.
No physics, human controls or checkpoint capture rules changed.

Validation includes short missed-gate cases for both gate axes, four car models
and 21/120 Hz, with exact GGRS replay every tick. Additional cases isolate long
stage departure projection, collinear hints, blocked hint endpoints and a gate
hidden by a temporary detour. The original stage-1 four-lap and mixed-pack pace
budgets pass again, as does the real stage-1 repair contract. A focused Stretch
ramp/wall matrix passes across both physics modes and both direct/predictive
steering at 21/120 Hz.

Remaining qualification: three unchanged full-Stage Stretch/Nimi 90-second
checks fail. The focused traversal succeeds, but a longer predictive run can
park/retry before a ramp whose wall edge appears in the ground forecast. The
first-stop trace is `report_stretch_ramp_safety_stop`. A weaker wall-contact
classification also allowed a real barrier collision and was removed; do not
relax those safety or timing contracts merely to obtain passing counts. This
requires a separate ground/air handoff and feasible-approach investigation.
The v21 resource CSV is not a v22 quality claim. See [AI testing](ai-testing.md).
AI agreement is v22; wire schema 135 removes the unused waypoint-radius field.


Checkpoint-pole follow-up: the old v21 code reproduces a collected-gate pole trap
(Tornado Shark, 21 Hz, immediately against the left support). The v22 pole matrix
covers 56 opening/support cases across two car footprints, gate axes/sides,
21/120 Hz, immediate contact and already-collected gates, with exact replay.
This is part of general static-obstacle feasibility, not special checkpoint AI.
The driver also no longer bypasses configured motion prediction for point goals
such as combat interception. An absent incoming segment has stable `None`
identity, preventing the car's moving implicit origin from forcing searches on
every tick. The point-goal barrier scenario exercises the real driver/physics
boundary; tactical scripts use the same capability as racing.

Final qualification: 406 simulation unit tests pass (83 diagnostic tests remain
ignored), all three new navigation contracts pass, and strict Clippy and
formatting checks pass. The full content loading suite reports 18 passing,
three failing Stretch contracts described above, and one ignored diagnostic.
Game/menu, network/server integration, and evaluation-tool checks also pass.

## AI v23: qualify obstructed approaches through real motion

The three full Stretch tests retained above now pass at 21/120 Hz with their
original budgets. A flat, generously inflated obstacle probe was rejecting a
rising ramp approach. Disabling geometric refinement isolated the problem but
also allowed later collisions; that ablation remains an ignored diagnostic.
Instead, ray-blocked approaches can be validated through the production solver
using shared live/forecast drive feedback. Every forecast step also sweeps the
physical footprint against walls, and the endpoint must clear the same reported
obstruction. A safe prefix before a wall cannot discard its detour. Existing
emergency-stop scoring and all physics remain unchanged.

Small custom collision tracks cover low/high barriers with/without a ramp.
The full-track replay/pole matrix remains integration coverage. The blocker
contract now measures swept collision clearance rather than an arbitrary fixed
sideways band beyond its far edge. AI agreement is v23; wire schema and movement
model remain 135/v86. Additional obstacle rollouts are bounded by the existing
obstacle horizon and run only when a ray reports blockage; they are not free,
and no portable frame-time improvement is claimed.

Qualification: 408 simulation tests and the three focused navigation/replay
contracts pass; strict Clippy passes. Full content loading is 20 pass/1 fail/1
ignored. The retained failure is the 21 Hz seed-0 stage-1 mixed pack: 3/6 lap
finishers by 35 seconds against a budget of 4/6. The full-car-pool pace check
passes. Always retaining a valid saved detour restores that pack result but
regresses a full Stretch case, so the blanket priority change is not retained.
Next investigate detour persistence/admission through smaller traffic scenarios;
do not tune a stage-specific rule or relax either full-race budget.

Game/menu verification: 282 pass, eight ignored, one regional migration timeout
before race launch. Its isolated retry passes in 7.78 seconds. No networking or
menu timeout was changed to conceal that full-run failure.

## Shared navigation geometry (AI v24)

Build one immutable derived map per track: finite support polygons, physical
surface connections, cached walls and connected ascent features. Use its
connections for complete compound-ramp run-ups and share those runs between
power, repair and wall-jump queries. Expose full ordinary ground routes using
`petgraph` A*, replacing the special two-point detour API and handwritten solver.
Keep car-specific footprint, speed and actual-motion admission separate from
static topology. Physics and content formats remain unchanged.

Implemented: support clipping in X/Y/Z; spatially bounded pair discovery;
height-qualified passages; distinct opposing ascents; footprint-aware rising
runs; shared wall classification; full path/length results; distinct invalid,
unreachable and search-budget outcomes. Power memory uses ascent-feature IDs.
The support map is not yet a global mixed ground/air route finder. See
[AI navigation](ai-navigation.md) for the architecture and scope.

Review also found that generated rough-road artwork triangles fed AI landing
and support queries despite being absent from the movement solver. Removed that
obsolete `DriveSurface` list, generation, interpolation and hash payload. Terrain
queries now index the same physical support polygons as the navigation map;
roughness metadata and the original raised artwork are retained. A source-model
regression proves that 300 cm raised art does not become a physical landing
surface. Content agreement has a new physical-navigation-surfaces v1 tag;
physics and wire layout are unchanged.

Qualification: 418 simulation tests pass (83 ignored diagnostics), all three
focused navigation/replay contracts pass, and network/server libraries pass
58/9 tests. Strict Clippy and game/server all-target compilation pass. Full
content loading reports 19 pass, two fail, one ignored. The prior mixed stage-1
21 Hz seed-0 pace failure remains (3/6 instead of 4/6 lap finishers by 35 seconds).
The experimental non-predictive Stretch driver also misses its 90-second budget
at 21 Hz; its trace progresses through several slow power run-ups and reaches
z=273669 rather than the required 320000. The predictive Stretch contract and
full car-pool pace contract pass. Keep both failing budgets; investigate run-up
selection and approach completion rather than tune a track exception.

Measured one-time map construction for stages 1/7/16/26/32 is approximately
1.1/1.4/3.0/4.3/6.9 ms in this cloud's optimized test profile, with no portable
frame-time claim. The ignored `report_navigation_map_construction` reports
counts and timing. Cached support lookup and connection adjacency keep ramp
queries within their feature instead of rescanning the complete surface graph.

## Reachable run-ups and completed approaches (AI v25)

The Stretch trace exposed two lifecycle errors: a grounded driver could keep
pursuing a ramp exit it had already passed, and a car inside the usable run-up
lane could turn back toward its nominal entry while finishing heading alignment.
Derive completion from the exit plane, retire missed grounded attempts through
existing power/repair cooldowns, and advance inside the clear lateral corridor.
No power, repair, checkpoint or motion is synthesized.

Launch admission now uses the shared directed ground router. A convex goal
region lets the search find a reachable join point rather than require one
marker; first try the requested alignment segment to preserve repair-ring aim,
then the usable footprint-wide lane. Rebuild the selected ramp run, validate its
piecewise support path and rank launch approaches by found route length. The
same remaining-support helper serves wall-jump and ordinary launch queries.
Search remains bounded and geometric, not a global motion planner.

Focused tests reproduce missed power/repair attempts and incomplete alignment
through real controls at 21/120 Hz with exact GGRS replay. Geometry tests cover
blocked nominal entries, reachable alternatives, region winding, invalid regions,
zero-length joins and wall-clear route edges. Shared race observations already
include standings and cumulative course progress for every racer; targeting and
strategic repairs use them without introducing a parallel state representation.

Qualification: 423 simulation tests pass (83 ignored diagnostics); all three
focused real-track navigation/replay contracts pass; strict simulation/content
Clippy and game/server all-target compilation pass. Content loading is 20 pass,
one fail, one ignored: all three full Stretch traversals now pass their original
budgets, including the previously failing experimental non-predictive case.
The retained mixed stage-1 21 Hz seed-0 pace failure remains 3/6 lap finishers
by 35 seconds against a minimum of 4/6. The full car-pool pace contract passes.
No budgets were relaxed and no physics behavior changed. Next isolate mixed-pack
traffic and route admission rather than add a stage-specific rule.

## Mixed-pack recovery investigation

Added a repeatable same-roster/grid pack-versus-isolation diagnostic at 21/120 Hz,
with per-second route/control observations, first checkpoint/lap times and
elimination times. At 21 Hz all six isolated cars finish within 24.10 seconds;
the original pack has three finishers, two wasted cars and a delayed surviving
Nimi. At 120 Hz all six isolated cars finish within 23.10 seconds; five finish
in the pack and one is wasted. These are observed gameplay results, not new
acceptance thresholds.

Captured Nimi's actual state six seconds into the failing 21 Hz pack and forked
it with traffic removed, retaining motion, AI memory, damage and all clocks.
It captures the missed gate at 7.905 seconds instead of 15.381. Resetting its
AI memory does not improve that capture. Added an active regression checking
survival, checkpoint recovery and complete-state equality under four-tick GGRS
save/load/replay requests. It passes with existing behavior. No runtime AI,
physics, protocol or acceptance-budget change is justified by this evidence.

Qualification: all three active AI diagnostic/resource contracts pass, 13
optional reports are ignored by default; the paired 14-run experiment and
memory ablation complete; strict content all-target/all-feature Clippy passes.
The original mixed-pack failure remains open. Next investigate checkpoint
approach and exit planning under continued traffic with small reproducible
encounters, rather than assume a persistent navigation-memory fault.

## Moving-takeoff admission and Nimi contact trace (AI v26)

Recorded contact attribution, pre/post wheel velocities, heading change, wall
contact and damage, plus actual source power increases and time below 80%/90%
power in the existing solo/pack scenarios. At 21 Hz Lead Oxide repeatedly hits
Nimi while it returns to the first missed gate, reversing its mean source-Z
velocity at 7.190 seconds. At 120 Hz grid contacts launch it far sideways. Nimi's
lower mass-like `moment` affects collision dominance, but this engine is not an
inverse-target-mass rigid-body solver; the traces do not isolate mass as the cause.
Do not retune handling, damage or collision response from a full-pack result.

A separate solo trace exposed an overly restrictive stunt-admission prerequisite:
Nimi never became nearly motionless/upright enough at 21 Hz to try a scoring
maneuver on its first ramp. Removed that requirement only before the full coupled
motion rollout, which already starts from current pose, velocity and actuator
channels and validates the actual landing. Analytical fallback assumptions and
rollout safety, corridor, attempt, duration and cooldown limits remain unchanged.
No vehicle physics or car-specific policy changed.

Added a first-ramp reproduction that failed before the change and now passes at
21/120 Hz with actual power awards, no damage and complete GGRS replay equality.
Across the 35-second solo observation, time below 80% power at 21 Hz decreases
from 18.571 seconds to zero; time below 90% decreases from 30.857 to 10.429 seconds.
The analogous 120 Hz below-90% duration decreases from 8.625 to 4.867 seconds.
These measurements explain an improvement, not a tuning target. More moving
states can now request a rollout, so no CPU-cost reduction is claimed.

Qualification: 423 simulation tests pass (83 ignored diagnostics), all four active
AI diagnostic/resource contracts pass (15 optional reports ignored), all three
real-track navigation/replay contracts pass, and full content loading is now
21 pass/one ignored with no failures. The previously failing mixed stage-1 pack
passes its unchanged 4/6 budget at both rates and all three seeds; all full Stretch
and full-car-pool pace contracts pass. Strict simulation/content all-target,
all-feature Clippy passes. AI agreement advances to v26; physics and wire schema
remain unchanged. Returning through oncoming traffic remains a useful next
scenario to improve; these results do not establish that every contact is avoidable.

## Checkpoint approach foundation (AI v27)

Added a 32-scenario solo discovery report and a short Stage 7 approach trace.
Separated raw infinite-plane crossings from actual missed gates. Reproduced
Tornado Shark missing Stage 7 gate 0 without car contact: a source-awarded power
plan could be safe at landing while bypassing the required checkpoint.

Implemented a shared forecast passage tracker using the unchanged game collection
predicate and the authored incoming route direction. Earlier circuit legs and
travel along a gate's thin plane are not bypasses. Exposed the incoming gate
direction as a derived TrackView query; checkpoint-only guidance reports it
unknown and passage tracking falls back to the gate axis.

Ground prediction now prioritizes avoiding an uncollected pass over short-term
route distance and may brake before that loss. Scoring rollouts reject such a
pass on the final approach. Constraint ownership follows TaskPlan.objective,
keeping repair preparation distinct from racing. No physics rule, handling,
AI setting or source compatibility path was added or changed. AI agreement is v27.

Six real first-approach states (Tornado Shark/Nimi/Lead Oxide × 21/120 Hz) now
capture the opening gate without a missed pass and replay identically through
GGRS. Four unit contracts cover gate geometry, collection timing and decision
priority. Nimi's 120 Hz gate time is 12.233 seconds: the first-pass check does
not establish strong pace. Existing full-race budgets remain separate.

Formula 7 still exposes an independent free-air drift problem at the same gate.
An extension of the point interceptor was rejected because it introduced a bad
landing; no such controller changes remain. The next substantive work is a
bounded aerial correction plan qualified through landing, followed by early
versus unavoidable late-displacement scenarios. Do not hide the unresolved case
by changing car stats, adding stage exceptions, or counting eventual recovery
as a successful first approach.

Qualification: 427 simulation tests pass (83 ignored diagnostics); active AI
resource/diagnostic contracts are 4 pass/17 optional reports ignored; all four
real-track navigation/replay contracts pass; full content loading is 21 pass/one
ignored. Stage-1 mixed-pack and full car-pool pace, all Stretch variants and the
existing repair/stunt tests pass with their original budgets. Strict simulation/
content all-target/all-feature Clippy passes. The parallel-gate geometry unit also
passes separately after its added assertions. No vehicle physics changed.


## Checked checkpoint continuations (AI v28)

Closed the reproduced Stage 7 Formula 7 first-pass gap at both 21 and 120 Hz.
The 120 Hz scoring planner had admitted a safe landing whose following ground
approach bypassed the gate. Admission now continues with shared ground/landing
controllers and private production checkpoint progression. Completed routes
retain the exact checked commands through the gate and upright settled contact.
Motion/progress mismatches invalidate execution; immutable command storage is
shared by rollback snapshots. Free-air bypass correction uses the same route
completion code, existing timing budgets and ordinary inputs.

Kept incomplete forecast horizons separate from actual bypasses. Repair-owned
preparation remains separate, and profiles retain configured roll availability.
No car coefficients, physics behavior, checkpoint envelope, track exception or
new tuning setting changed. The checkpoint/lap step and motion digest primitives
were extracted without changing their production behavior. AI agreement is v28;
movement v86 and wire 135 remain unchanged.

Expanded the real Stage 7 test from six to eight car/rate cases and continued
checking after gate capture until upright settling. Added source/live race-aware
forecast parity and checked-command displacement/exhaustion tests. See
[AI testing](ai-testing.md) for qualification. Further work should address Nimi's
slow approach and recovery after early traffic displacement, without treating
late unavoidable hits as evidence that every original plan was wrong.

Qualification: 429 simulation unit tests and 35 simulation integration tests pass
(83 optional simulation diagnostics ignored). Content navigation/replay is
4 pass; resource/traffic diagnostics are 4 pass/17 optional reports ignored;
content loading and real-race pace contracts are 21 pass/one report ignored.
Strict all-target/all-feature simulation/content Clippy passes. The original
Stage 1 mixed-pack and full-car-pool budgets, repair contracts and Stretch
variants remain unchanged and pass.


## Nimi post-landing navigation (AI v29)

Investigated the reproducible slow Stage 7 approach without new play data. Nimi
lands in the equivalent upright half-turn pose with a poor heading, then a short
predictive search can repeatedly suppress its necessary turn. Paired branches
showed ordinary steering could resume sooner; simply extending the horizon
introduced another stall. Preserving an entire short ground command sequence did
not resolve the captured case, so that prototype is not retained.

Recorded the old physical landing state and reproduced the trap independently of
upstream AI. The optimizer now yields to ordinary policy feedback when it cannot
improve the racing-path cost and that feedback is itself qualified as physically
safe and not bypassing a checkpoint. Resource alignment retains its separate
constraints. Original steering fails the captured test at its recovery takeover;
the new arbitration collects the gate in 3.408 seconds without damage or recovery.

Separated shared driving-policy feedback from optional predictive steering.
Checked maneuver continuations keep private motion qualification available without
recursively searching for another steering plan. A dedicated inflated-clearance
fixture verifies both the previously lost capability and actual live motion.
Added a reusable physical-state test sample and 24 flat-ground pose/rate cases.
No physics behavior, handling, tuning setting, search horizon, stage exception,
wire schema or movement-model tag changed. AI agreement advances to v29.

Remaining: full Nimi opening pace is not solved; the 120 Hz first gate is now
13.583 seconds versus v28's 12.233. Keep the captured-state result separate from
whole-race pace. Future work should inspect the changed maneuver/landing choices
and arrival cost through the gate instead of tuning a duration to one lap time.

Kept the restored qualification affordable with a candidate-local rolling cache.
It validates motion/RNG/timing and every remaining control before reuse, extends
the full horizon rather than shortening it, and also retains unchanged failed
prefixes. It never becomes live AI/rollback state. Live calls retain their
uncached path. Exactness/invalidation tests and deterministic physics-step counts
qualify the optimization; planning bursts remain a separate performance target.

Qualification: 433 simulation unit tests and 35 integration tests pass (83 optional
simulation reports ignored). Content is six navigation/replay contracts, four
resource/traffic contracts and 21 loading/real-race contracts passing; 19 optional
content reports remain ignored. The clean content run returned exit code zero.
Strict all-target/all-feature simulation/content Clippy passes. Original Stage 1
mixed-pack/full-pool, Stage 3, Stage 26, repair and Stretch budgets still pass.

## Following path corners during clearance qualification (AI v30)

Found the next cause of the slow Stage 7 opening: clearance feedback continued
steering at a passed guidance point, predicting a U-turn and damage against the
opposite rail. The resulting braking trapped a valid approach. Forecasts now
advance onto the existing outgoing leg after crossing the incoming corner plane.
Literal point goals retain point feedback; the horizon and safety checks remain.
The rolling cache validates the same path controls as fresh forecasts.

Added a small real-physics two-rail reproduction, including cached/fresh parity
and outgoing-leg invalidation. All eight existing Stage 7 first-pass cases now
also prohibit stall recovery before gate capture. Nimi's opening improves from
9.190 to 7.048 seconds at 21 Hz and 13.583 to 8.408 at 120 Hz. The old isolated
landing state improves from 3.408 to 2.742 seconds. No physics, handling, stage
exceptions, numerical tuning, movement-model tag or wire format changed.
AI agreement advances to v30.

Qualification: 434 simulation unit tests and 35 integration tests pass (83 optional
reports ignored). All six navigation/replay contracts, four resource/traffic
contracts and 21 loading/real-race contracts pass; 19 optional content reports
remain ignored. Stage 1 mixed-pack/full-pool, Stage 3, repair and Stretch retain
their existing budgets. Strict simulation/content all-target/all-feature Clippy
and formatting checks pass. The added first-input/cache assertion also passes
separately. Planning bursts and overall expert driving remain further work.

## Pillar clearance and damaged attackers (AI v31)

Pulled the native-rendering/prediction performance changes in `8994afb` before
investigation. NFM 2's seventh campaign stage is content track 17, not track 7.
Solo Lead Oxide racing did not reproduce a permanent trap; displaced pillar
approaches exposed overlapping preferred-clearance envelopes and zero-distance
momentum braking against that extra space.

Geometric detours now prefer configured extra space, then try the physical
footprint plus the existing waypoint-capture allowance if no preferred route
exists. A retained segment records its selected clearance. Momentum braking uses
the footprint; shared production-motion qualification also checks selected
detours. Actual collision/damage checks remain. There are no car/track exceptions,
new tuning settings, physics changes or alterations to the pulled performance
implementation. AI agreement advances to v31; movement and wire tags do not change.

Added a small two-pillar geometry/drive contract at 21/120 Hz and six real Garden
approaches at 120 Hz with zero damage and exact rollback. The optional 60-case
near-pillar matrix improves from eight failures to three within its eight-second
observation window. Six states improve and one previously passing fast angled
approach regresses. Remaining: one stationary angled approach and two fast
displaced approaches still miss that window. Escaping is not expert navigation;
some passing cases still use reverse recovery.

Reproduced committed attackers resuming combat at 70% damage when survival repair
could not supply a movement plan. Ordered survival requests now veto later
combat/ambush goals while allowing racing and power tasks to continue. Existing
repair thresholds, timers and pursuit memory remain; no extra rollback state.
Real-simulation tests cover aggressor/hunter/ambusher repair searches, retry
cooldowns, healing and exact replay at 21/120 Hz. Explicitly higher-priority combat
and opportunistic repair retain their configured semantics.

Kept independent candidate-local direct/detour clearance traces and skipped
detour qualification when no braking limit could be changed. Alternation tests
prove exact endpoints and no repeated physics work for unchanged queries.

Qualification: 439 simulation unit tests and 35 integration tests pass (83
optional reports ignored). All seven content navigation/replay contracts, four
resource/traffic contracts and 21 loading/real-race contracts pass; 21 optional
content reports remain ignored. The original Stage 1 mixed-pack/full-pool, repair,
Stage 3, Stage 7 first-pass and Stretch budgets/assertions remain unchanged.
Strict all-target/all-feature simulation/content Clippy and formatting pass.
The navigation suite took 370 seconds while other checks ran; it is a behavior
and rollback qualification, not a frame-time guarantee. Planning bursts and the
three remaining near-pillar stress cases remain further work.

## Pillar departures and main Settings tick-rate editor (AI v32)

The stationary Garden case previously counted as failing the eight-second window
actually escaped after roughly nine seconds. Narrow controller ablations and
per-tick traces exposed repeated steering-plan invalidation at an unchanged
corner, plus preferred-space requirements imposed on an already-overlapping
start. Plan identity now follows the corner; static occupancy derives when only
physical clearance is currently available. Preferred spacing resumes outside the
same planning envelope, including capture allowance. No timer, car/stage rule,
physics adjustment or fitted coefficient was introduced.

All 60 near-pillar report cases now clear within the unchanged eight-second
window. The active real-track test adds the previously slow stationary pose:
seven 120 Hz approaches require zero damage and exact rollback; that added pose
clears in roughly two seconds without reversing. Geometry and identity component
tests cover height, directed-ray versus static-overlap semantics and real corner
transitions. The capture-tolerance fixture now actually requires a turn through
an obstructed diagonal; it retains its selected clearance/capture contract.

Main Settings owns the default tick rate through native text entry (20..240 Hz),
including selection/cursor editing, validation, save and cancel. The default is
saved in menu.toml. Track and room rate steppers and their actions are removed.
Explicit launch files keep their configured rate; editing the default does not
replace that session's rate. Without a launch file, it applies to new local races
and hosted P2P rooms. Guests use the host's agreement. Existing rooms and dedicated
servers retain their own rate. Native menu tests exercise these boundaries.

Background AI is a design review, not a runtime migration. Prefer fixed-work
incremental searches across simulation ticks while cheap control runs every tick.
Async snapshot jobs require deterministic commit/rollback semantics or agreed AI
inputs; local job readiness must not decide behavior independently on peers. The
stable-corner fix preserves the current planning cadence and removes unnecessary
restarts first. See AI prediction documentation for the proposed boundary.

Qualification: 441 simulation unit tests and 35 integration tests pass (83 optional
reports ignored); content is seven navigation/replay, four resource/traffic and
21 loading/real-race contracts passing, with 21 optional reports ignored. Config
is 25 tests passing. Game validation covers 285 retained tests, eight ignored,
using the full serial run plus the updated interactive-lobby recheck. The obsolete
room-stepper test is replaced by native-editor, host-default/guest-agreement and
read-only room checks. P2P crash recovery also passes separately; an initial
parallel run timed out under contention. Strict all-target/all-feature Clippy for
simulation/content/config/game and formatting pass. Planning bursts and expert
AI skill remain further work; timing reports are not frame-time guarantees.


## On-route power maintenance (AI v33)

Ground launch selection now shares the stunt controller's desired power for
ramps whose usable lanes contain the racing line. Its lower power threshold still
controls whether leaving that line is worthwhile. Advanced attackers replenish
before fighting when a feasible opportunity exists. Full-power protection,
landing safety, checkpoint bounds, repair priority and physics remain unchanged.

The new real-input resource tests cover 21/120 Hz, exact rollback, actual full
power awards, detour restraint and all three advanced attacking presets. The
45-second solo report records normalized low-power exposure, protection,
checkpoint progress and damage; see ai-testing.md for before/after measurements.
This is a policy improvement, not a claim that every car now maintains full power
or can safely trick on every hop. No background AI scheduling was introduced.

Validation: the default simulation suite passes (409 unit and 31 integration
tests; 82 optional reports ignored), as do all seven content navigation/replay
cases, four resource/traffic cases and 21 loading/real-race cases. Optional
content reports remain opt-in. This includes the unchanged 108-opponent Stage 1
evaluation and mixed-pack pace budgets. Strict all-target/all-feature Clippy for
simulation/content, formatting and diff whitespace checks pass.


## Code health and responsibility boundaries

Reviewed manifests, major module responsibilities and existing library use.
Removed the unused explicit Bevy gizmo-rendering feature. Separated menu screen
specifications from widget/focus/dispatch systems and consolidated active-layer
selection. Moved CPU polygon conversion/ordering into presentation::model_mesh
and presentation tests into their own file. Updated stale UI/rate/recovery/protocol
architecture notes. No gameplay, physics or protocol changes are intended.

See code-health.md for evidence, retained boundaries and prioritized follow-up
reviews (audio cues/voices, lobby lifecycle ownership, geometry sub-boundaries,
AI forecast duplication, test/document navigation). File size alone is not a
reason to add crates, replace working libraries or delete regression coverage.

Validation: all 285 active game tests pass in a serial headless run; eight
optional rendering tests remain ignored. This includes real local TCP/UDP lobby
flows, native focus/buttons/text editing, scene initialization and mesh checks.
Strict all-target/all-feature game Clippy, formatting and diff whitespace checks
pass. The moved polygon-conversion implementation is unchanged after visibility
and formatting normalization. No rendered-frame/FPS improvement is claimed.


## Follow-up cleanup: audio, lobby lifetime and AI work

- [x] Separate pure cue selection/history from audio sink/entity lifetime;
  retain predicted-loop and confirmed-one-shot snapshot ownership in the adapter.
- [x] Replace entire previous-car audio snapshots with only required event counters.
- [x] Give address entry a mutually exclusive Idle/Pending/Ready connection state.
- [x] Isolate the retained reliable-session owner and race/menu handoff; preserve
  graceful departure, rejoin, spectator flow and migration behavior.
- [x] Remove only provably identical forecast proposals with stable ordering;
  preserve existing candidate-local proof cache validity and deterministic scheduling.
- [x] Add solver selection/work-count and real-input stunt/replay contracts.

See code-health.md and ai-testing.md for boundaries and the narrowly measured
rollout reductions. This pass changes no physics, race policy, public configuration
or network agreement version. It adds no new framework, dependency or async layer.

Follow-up validation: 411 simulation unit and 31 integration tests pass (82
optional reports ignored), including the new exact solver-selection and real
stunt/RNG/rules/replay contracts. All 285 active game tests pass in serial, with
eight optional rendering tests ignored. Seven content navigation/replay and four
resource/traffic tests pass. Strict all-target/all-feature simulation/game Clippy,
formatting and diff whitespace checks pass. No graphical/FPS claim is made.


## Pitch-tabletop power replenishment (AI v34)

Traced Stage 17 Tornado flights and captured a takeoff that landed at 93 power
from 78 despite a safe full-power tabletop option. Advanced repertoires now offer
front/back tabletops through the existing controller and coupled forecast; focused
racers keep their ordered full-turn preferences with these additional fallbacks.
No physics, stunt rewards, safety limits or timer tuning changes.

The captured scenario restores full power, stays within the existing 2% damage
allowance, collects the next gate and matches GGRS replay at 21/120 Hz. A no-ramp
contract preserves progress without expecting free power. Lateral tabletops remain
custom-only after the original Nimi first-checkpoint test exposed a run-up issue;
that test is unchanged. See ai-testing.md for fixture scope, traces and test-policy
clarifications. Whole-track measurements remain observations, not tuning targets.


Validation: 412 simulation unit + 31 integration, 25 config, five content resource/
traffic/captured-jump, seven navigation/replay and 21 loading/real-race contracts
pass, including unchanged full-car-pool and pack pace budgets. Strict simulation/
content/config Clippy, formatting and whitespace checks pass. The broader 45-second
measurements and remaining partial awards are documented in ai-testing.md; no
claim is made that all low-power time or incomplete rewards are solved.


## Power-to-the-Max countdown consistency (AI v35)

Ground on-route jump selection and airborne admission share one power/protection
predicate. A full bar with no countdown remains a resource need, while full power
with healthy protection is sufficient. Deliberate-detour thresholds are unchanged.
The 21/120 Hz attacker resource contract now includes missing and expiring protection
at 98 power. Landing success continues to require a real source award and active
protection, not just a high bar. No physics or timer change.

Validation: the simulation suite (412 unit + 31 integration tests), five content
resource/traffic/captured-jump contracts and strict all-target/all-feature
simulation/content Clippy pass. Formatting and whitespace checks pass.


## Partial-reward jump follow-up (AI v36)

Added two fixed physical Stage 17 takeoff scenarios and causal comparisons. Longer
Up/Down/balanced preparation holds, bounded by the existing maneuver budget, solve
the 21 Hz shortfall. Comparing safe navigation proposals rather than accepting
one early, together with lateral tabletops, solves the 120 Hz shortfall. Both now
require an actual Power-to-the-Max countdown, upright landing, unchanged damage
allowance, next checkpoint and exact rollback replay. Physics is unchanged.

Power maintenance reuses an authored racing path when it already traverses the
usable entry/crest lane. Bare checkpoint targets and off-route ramps retain their
explicit run-up. This independently fixes the full-repertoire Nimi first-gate
regression, qualifying lateral tabletops in the default advanced/focused presets.
No new flag, setting, dependency, reward adjustment or per-track runtime rule.
See ai-testing.md for evidence, fixture limitations and the increased finite
search budget. Further whole-race power management still needs observation.

Validation: 414 simulation unit + 31 integration tests, 25 configuration tests,
seven active AI diagnostic contracts, seven navigation/replay cases and 21
loading/real-race contracts pass. This includes the unchanged mixed-pack and
108-opponent pace budgets. Strict all-target/all-feature simulation/content/config
Clippy, rustfmt and diff whitespace checks pass. Optional reports remain opt-in.

## Jump execution diagnostics and race-aware aggression (AI v37)

- Compare checked airborne commands with actual execution and source landing awards,
  including neutral isolated execution and collision-induced invalidation.
- Measure useful flights ending without Power to the Max separately from road
  sections without jumps; retain reproducible physical takeoffs.
- Make ordinary aggression an opportunity while racing, preferring threats ahead;
  permit a bounded off-route pursuit of the sole surviving rival when behind.
  Reassess intent without swapping profiles or resetting navigation/resource memory.
- Centralize the default encounter mix, favor racers and opportunistic attackers,
  and retain deliberately authored hunter/ambusher encounters.
- Validate state/strategy transitions, survival, checkpoints, rollback and existing
  pace budgets. Keep physics unchanged and document planning-cost limitations.

Implemented a shared racer-majority fallback, race-threat engagement admission
which is rechecked throughout pursuit, stronger resource/health requirements for
ordinary aggression, and preserved specialist hunter/ambusher behavior. No profile
swapping, model-specific runtime rules, or physics changes.

The execution review found checked flight commands being discarded when checkpoint
continuation exceeded the horizon. Keep the verified landing prefix instead;
known unsafe/bypass continuations still reject it. Added immutable flight views,
exact forecast/execution and displaced rollback tests, plus a real-race diagnostic.
Goal satisfaction ends search when power/protection is sufficient with zero damage;
partial or damaging outcomes retain comparison. See ai-testing.md for scope and
shared-RNG limitations. Validation and final real-race measurements follow below.

The El King encounters explicitly retain one hunter in stage 17/18 metadata;
ordinary fallback changes do not silently turn that campaign boss into a pure
racer. Other specialist metadata remains authored. The final fixed-seed Stage 17
60-second diagnostic has zero partial substantial-flight awards at 21/120 Hz,
versus two at 120 Hz before this work. See the comparison and timing caveats in
ai-testing.md; expensive unsuccessful searches still warrant optimization.

The same-grid Stage 1 tactic comparison reduces attacking intent substantially,
with lower aggregate damage, but one Canyenaro run misses its first lap by the
30-second observation point. It remains fully powered/undamaged in Race/Driving
near gate 1; preserve it as a navigation follow-up rather than call the new mix a
universal pace improvement. Exact paired measurements are in ai-testing.md.

Validation: 417 simulation unit + 31 integration, 25 configuration, 17 content
unit, nine active AI diagnostic, seven navigation/replay, 21 loading/real-race,
three menu opponent-selection and 86 networking tests pass. The real-race suite
keeps its mixed-pack and 108-opponent pace budgets unchanged. Strict all-target/
all-feature Clippy for simulation/content/config/game/network, rustfmt and diff
whitespace checks pass. Optional execution/pack reports are observational; no
universal pace, tactical-optimality or frame-time guarantee is asserted.

## Canyenaro checkpoint recovery and unsuccessful-search cost (AI v38)

Reproduce the Stage 1 mixed-role seed before changing navigation. Capture a short
pre-failure state, compare pack and isolated continuations, and distinguish gate
approach from reacquisition. For jump-search cost, share identical preparation
prefixes across maneuver candidates, including failed-prefix proofs. Preserve
candidate order, solver/RNG/progress/controller state and all safety checks; verify
cached and uncached outcomes with focused tests before broader qualification.


Found and fixed the shared feedback controller's missing reverse-steering
correction, including backwards landings after a flip. Added a failing-before
real-solver component test and a captured Canyenaro touchdown/replay scenario.
The short capture clears its gate about a second earlier at both rates; the
original pack's Canyenaro now completes its first lap at 28.975 s.

Shared successful/failed preparation prefixes within one admission, preserving
complete motion/RNG/progress/controller/gate state. Moved the existing resource
and local-ranking rejection before ground-continuation work. Full-state sequence
hashes match the unoptimized search at 21/120 Hz. The sampled speedup is modest,
especially at 120 Hz; expensive legitimate searches remain. Detailed timings,
fixture scope and proof contracts are in ai-testing.md. No physics or config
changes, new flags, dependencies or asynchronous planning were added.

Validation: 419 simulation unit + 31 integration, 25 configuration, 17 content
unit, ten active AI diagnostic, seven navigation/replay and 21 loading/real-race
tests pass. Mixed-pack and 108-opponent pace budgets remain unchanged. The local
UDP mesh/relay replay smoke test passes. Strict all-target/all-feature Clippy for
simulation/content/config/game, rustfmt and diff whitespace checks pass. The
cache comparison also checks complete state-sequence hashes at both rates.

## Worst flight-search profile

Added opt-in standard tracing spans and an ignored real-race capture/replay
report. The report selects the slowest tick overall and without an active flight
plan, writes bounded per-capture traces, and compares complete replay snapshots.
Stage 17 state-sequence hashes remain unchanged at 21/120 Hz.

The 120 Hz slow cases are navigation baseline forecasts reaching their horizon.
Nested clearance proofs dominate cost (about 88–92% in captured samples). Moving
steering targets invalidate complete proofs despite a matching prefix: frame
6115 discards 2,388 matching steps across 54 changed-control invalidations.
This suggested common-prefix reuse; the subsequent implementation below removes
the nested prediction instead. No forecast checks,
search decisions, physics or scheduling changed in this investigation. Details
and replay recipes are in ai-testing.md.

Validation: 419 simulation unit and ten active AI diagnostic tests pass. The
optional profiling replay passes at both rates with unchanged sequence hashes.
Strict simulation/content all-target/all-feature Clippy, rustfmt and whitespace
checks pass. No frame-time improvement is claimed by this instrumentation.


## Single-pass navigation proposal and validation

Implemented direct/geometry-detour proposals with one real solver step per route
tick. Direct failures may try a detour; safety/progress/award guards are unchanged.
Removed the obsolete rolling proof cache. The three captured 120 Hz navigation
cases keep their 648-tick horizon and eliminate 7,359–14,882 nested solver steps.
The 60-second state-sequence hashes remain unchanged at both rates. No physics
changes or new approximate vehicle model. AI agreement v39; wire protocol 136.

Follow-up investigation: the existing route validator requires the brief
`trcnt == 10` award phase for settled success. An ordinary grounded car can
already have `trcnt == 0`, so some post-landing gate continuations still run to
the horizon. Keep this separate from eliminating nested prediction and qualify
any change against actual landing/award/gate states, rather than shortening the
horizon by guess. Full scoring searches also remain potentially expensive.


Validation: 416 simulation unit and 31 integration tests pass (four obsolete
cache tests removed, one route acceptance/rejection/replay test added). All ten
existing AI diagnostics, the new fixed-capture no-nesting regression, seven
navigation/replay tests and 21 loading/real-race tests pass. The latter includes
the unchanged mixed-pack and 108-opponent pace budgets. Strict all-target and
all-feature Clippy for simulation/content/config/game, rustfmt and whitespace
checks pass. The final uncontended execution report preserves both sequence
hashes; 120 Hz mean/worst tick samples are 2.270/130.984 ms versus the earlier
2.517/246.872 ms. Remaining scoring searches still cause large individual spikes.


## Whole-search cadence and redundant admission

Routine driving, power-retry and navigation checks now use stable phases spread
across both bot rank and check type. Keep first takeoff admission immediate, and
preserve resource run-up, detour and true route-segment transitions. An advisory
lookahead point moving along the same anchored segment no longer discards or
rebuilds the valid checked steering sequence before its regular refresh.

An explicit tick-local admission result prevents a navigation search after a
power search on that same tick. Failed scoring retries retain their cooldown and
wait for their routine phase. Navigation checks align subsequent retries to their
phase. Dead bots retain their phase slots, and human players do not consume them.
No new rollback state, split searches, worker jobs or wall-clock budgets.

Component tests qualify evenly distributed phases, short periods/large rosters,
humans, eliminations, retained advisory steering and immediate physical approach
changes. Real search-event tests verify that power and navigation do not stack.
A controlled straight airborne case qualifies full 648-tick navigation validation
and exact replay without tying the test to an obsolete naturally occurring frame.
AI agreement advances to v40; wire protocol remains 136. Physics is unchanged.


Validation: 420 simulation unit + 31 integration, 12 AI diagnostic, seven
navigation/replay and 21 loading/real-race tests pass. Original mixed-pack and
108-opponent pace thresholds remain unchanged. Strict all-target/all-feature
Clippy for simulation/content/config/game, rustfmt and whitespace checks pass.
The new input sequence replays exactly; cadence intentionally changes trajectories.

The uncontended 120 Hz sample improves mean tick cost from 2.270 to 0.509 ms,
but its new trajectory exposes a 365 ms scoring-search spike. The trace reproduces
it at Stage 17 frame 2980: 63 maneuver trials, 12 preparation prefixes and two
continuations, 23,982 solver steps total, accepting only a partial reward. Keep
this as the next single-search investigation; scheduling alone does not qualify
worst-case frame time. There is no claim that 120 FPS hitches are resolved.


## Expensive stunt-purpose investigation

Capture the v40 Stage 17 / 120 Hz frame-2980 physical scene independently from
exact whole-snapshot replay. Determine why its 63 maneuver trials and twelve
preparations are needed before adding ranking models or splitting any work.
The car is already at 98 power with 84 authored updates of protection (~4 s):
the admission is for airborne navigation. Restrict navigation-only admission to
its suggested maneuver and stop after its first safely validated route. Retain
resource search for explicit power tasks and actual power/protection deficits.
Qualify real inputs, landing, damage, checkpoints and rollback, and report the
remaining worst search separately from the fixed captured scene.


Confirmed a purpose mismatch rather than inherently necessary scoring work: a
protected navigation request explored unrelated reward styles and compared all
preparations even after a safe steering correction was found. The fix restricts
navigation-only requests to the suggested maneuver and returns its first safe
checked route. Explicit power tasks and real resource deficits retain scoring
search behavior. Trace kinds now say `maneuver`, with a separate `purpose` field,
so navigation admission is not mistaken for a power request.

The saved physical scene uses the existing vehicle-fixture format with fresh AI,
clocks and RNG; it is not presented as an exact restoration of the entire source
race. The controlled comparison falls from 63 maneuvers + twelve preparations
(23,982 forecast steps) to one maneuver + continuation (648 steps), about 359 ms
to 11 ms in one same-host sample. The new active test requires one maneuver
proof, checked command execution, exact GGRS replay, upright landing, full power,
remaining protection and unchanged damage. Physics, safety limits and search
scheduling are unchanged. AI agreement v41; protocol 136.


Validation: 420 simulation unit + 31 integration, thirteen active AI diagnostic,
seven navigation/replay and 21 loading/real-race tests pass. Original pace and
power/checkpoint contracts remain unchanged. Strict all-target/all-feature
Clippy for simulation/content/config/game, rustfmt and whitespace checks pass.

The new whole-race peak is still unacceptable: a genuinely resource-seeking
search at 120 Hz frame 5726 evaluates 84 maneuvers and twelve preparations plus
sixteen continuations. Its 20,438 solver steps accept only a partial reward.
The execution sample's maximum is ~390 ms; mean is 0.440 ms. Also investigate
frame 4846's navigation-pulse search (146 route trials, 8,401 steps). No claim that
all hitches are fixed. Detailed recipes and changed power/protection observations
are in ai-testing.md; do not discard the purpose fix to chase a whole-race metric.


## Whole-grid release tick target

Target approximately 1 ms p99 for the complete full-grid tick, with rollback
headroom. Replaced routine coupled-physics steering searches with a selectable
planar steering/grip estimate. Retained source-physics qualification for ramps,
lost support and all-estimates-blocked contacts. Flat-road clearance uses the
same cheap model; successful contact proofs reuse checked commands only until
the next ordinary steering replan and invalidate on actual motion/progress/goal
changes. Opportunistic power jumps use visible approaches; explicit repair
queries retain obstacle reachability. AI v43 / wire 137; source physics unchanged.

Release profiling covers six advanced bots on stages 1/7/17/26 for 60 seconds at
120 Hz, with independent exact-state instrumentation replay. Previous p99 was
2.29/5.01/6.96/9.31 ms. The first checked-prefix measurements are
0.58/1.99/2.33/2.96 ms. This is a major reduction, **not completion of the 1 ms
target**. Contact validation still dominates the tail. Gameplay contracts were
not relaxed to obtain these numbers. Final measurements and commands are in
[AI testing](ai-testing.md); real laptop measurements remain necessary.


Final qualification: 429 simulation unit + 31 integration, 42 content AI/loading
and 86 networking tests pass (588 active). Strict simulation/content/network
all-target/all-feature Clippy, game/server compilation, formatting and whitespace
checks pass. Successful checked-control reuse is tested for exact motion and
replan invalidation. Separate timing instrumentation produces identical final
snapshots. A second stock six-Tornado grid keeps all bots alive throughout stages
1/7/26 and for 36.6 seconds on stage 17. Its all-active p99 is
0.51/1.70/2.52/3.14 ms. The final mixed-grid p99 is 0.57/2.02/2.58/3.21 ms. The mixed grid loses a fragile car early;
its all-active opening is reported separately. The 1 ms full-grid target remains
open; contact-dependent qualification is still the dominant tail. See the saved
measurements and methodology in AI testing before comparing future changes.


## Clearance work attribution and static broad phase

Completed hardware-independent attribution of contact forecasts: trace lifecycle
reasons, proof outcomes, actual steps, original/detour paths and candidate-wall
counts. Most paired forecasts have different plans; failed or insufficient proofs
must not be cached as successful clearance. Stage 26's work is mostly triggered by
changed motion or no reusable proof, rather than scheduled replanning.

Reused the existing terrain cell grid for static wall rays, preserving the source
directed 3D narrow phase and deterministic tie-breaking. Giant geometry/queries
retain full coverage. The stage 7/17/26 workloads need 95–99% fewer wall candidates
with identical final state hashes and solver counts. Added work-count contracts
for zero rollouts during checked reuse, flat-ground steering without contact
forecasts, and the two intended original/detour alternatives. Spatial tests use
the full scan as the reference and bound local candidate work independently of
hardware. Source physics, AI behavior, horizons and wire format are unchanged.

All-active stock Tornado-grid p99 is now 0.43/1.57/2.29/2.89 ms across stages
1/7/17/26 on this cloud host. This reduces query overhead, not the amount of full
contact simulation. Do not claim the 1 ms target or frame drops are solved. Saved
work counts, timing distributions and recipes are in AI testing. Next useful
investigation: narrowly explain the changed-motion invalidations and safe-but-
insufficient forecasts before proposing another scheduling or caching change.


Validation: 432 simulation unit + 31 integration and 44 content diagnostic,
navigation and loading tests pass (507 affected active tests). Strict all-target,
all-feature simulation/content Clippy, game/server compilation, rustfmt and
whitespace checks pass. Indexed and full-scan wall tests include invalid negative
margins through full-scan fallback. No network protocol change was needed.

## Current playtest follow-up

Investigate NFM 2 stage 7 (global stage 17, Garden) at 120 Hz: La Vita Crab and
other cars miss turns/checkpoints/jumps, commit to flights into obstacles, pile
up immediately at the start, and drive damaged until wasted. Separate navigation
execution, launch admission, intentional aggression and failed repair access.
Use short reproduced scenarios and real landing/repair outcomes; retain the
recent work-count/performance contracts and avoid new full-physics search grids.
Also investigate the reported delayed upward float/kick after landing, bouncing
and touching down again. Treat that as a separate physics issue; record contacts
and vertical velocity rather than assuming every later rebound is a bug.
Damage presentation is also in scope: compare localized crumpling, paint damage,
glass, smoke and sparks against Java while retaining Bevy meshes/materials.


Implemented follow-up (AI driver v44):

- Turn preview derives from bend angle and steering response; wheel release
  accounts for pending yaw. The three-car Garden final-bend fixture collects
  its gate without an extra circle.
- Parallel cars keep a lane during side-by-side overlap. The Garden mixed-grid
  mixed and six-Tornado starts preserve every bot at both 21 and 120 Hz.
  Traffic paths reach the steering forecast, and short-gap following avoids
  rear-end pileups; intentional combat targets remain exempt. Existing displaced
  navigation, pillar clearance and gate-first power planning remain required.
- Opportunistic launches reject walls along their complete ballistic descent.
  Airborne point steering prefers an unobstructed path over a closer blocked one.
- Repair approaches survive unrelated hops, near-ramp contact gaps do not enter
  trick mode prematurely, and elevated repairs use flight reach rather than a
  ground-radius cutoff. The advanced profile uses an explicit 200-metre ramp
  search radius; attempt timeout does not silently enlarge that query. Qualified
  ramps rank by distance to the run-up rather than proximity to the ring.
  Selection gathers flight opportunities and valid targets; the shared driving
  layer plans the chosen ground route. It no longer constructs and discards
  a detour graph for every candidate.
  The real central-ramp test requires both ring entry and health reset for Crab and
  Tornado; it does not count selecting a repair as success. Long from-grid
  approaches remain unreliable; the aligned-ramp result does not establish
  reliable healing from arbitrary race positions.
- Damage paint follows local crumpling using the source HSV palette; impact
  particles originate at changed geometry. Glass/gray faces and lights retain
  their separate materials. Rendering uses existing Bevy meshes/materials.

The latest ghost-bounce investigation now includes Down-only assisted falls,
controls held through touchdown, and native Java floor/ramp landing fixtures.
The prior balanced Up+Down diagnostic was insufficient to cover this report.
See [current landing evidence](high-fall-ghost-contact.md). Source Java can
rebound in successive wheel pairs; the current high-rate case takes longer
between them. A late rise alone is not sufficient evidence of a new airborne
impulse. Production physics remains unchanged pending a causal fix.

Validation: 588 simulation/content checks and 122 presentation checks pass.
Strict all-target/all-feature Clippy for simulation/content/game (including
server dependencies), rustfmt and whitespace checks pass. Release profiling
retains identical state through instrumented replay. Six stock Tornados survive
all four full-minute cases; p99 whole-tick times are 0.49/1.55/2.32/3.75 ms on this
host. The performance target remains open. See AI testing for the mixed-roster
results and unresolved from-grid repair scenarios. No source physics behavior
was changed for the latest ghost-bounce report.


## Repair run-up alignment

Driver v45 shares outgoing-leg corner preview between obstacle detours and
explicit repair/power run-ups. Resource alignment points are advisory; the
steering controller can begin its turn before reaching them. Mandatory race
checkpoint aiming and literal point destinations retain their existing behavior.
The helper and its geometry test now live in the shared corner-planning module.

A new real-simulation/GGRS case starts the Garden Crab from the grid with 85%
damage and power 40, and requires actual health restoration. The previous driver
fails throughout the same minute-long window; shared preview heals at about 26
seconds and survives rollback. Three other recorded starts still fail and remain
navigation targets. Physics and player controls are unchanged.


Validation for this follow-up: 590 simulation/content tests and strict all-target,
all-feature simulation/content/game Clippy pass. The existing mixed-grid release
benchmark retains exact state through instrumented replay, with p99
0.74/1.22/2.83/3.02 ms across stages 1/7/17/26 on this host. Performance and the
other three recorded repair starts remain open investigations.


## Ground alignment and landing contrasts (driver v47)

Resource steering now evaluates the follower's refined path and anticipates both
wheel/chassis turning and tyre-velocity alignment. Material observations match
the source's horizontal ordered lookup, with 75% grip for bare ground. Prediction
samples material along its path through the existing spatial-cell utility.
Source physics only extracts the unchanged material lookup; its behavior is not
modified. Crest handoff distinguishes eroded planning clearance from actual span.

All four Garden damaged-grid cases now actually heal with exact rollback replay.
Three finish their first approach in 5–7 seconds; low-power Tornado still exits
the narrow ramp sideways and heals on a later attempt at about 22 seconds. Its
first-attempt regression remains an explicit ignored target. The planner needs
a required launch-passage constraint rather than another centerline cost tweak.
See [repair investigation](ai-repair-investigation.md).

Immediate and staged landing cases now have native-Java fixtures, paired 21/120
Hz phase traces and a bounded parameter sweep. They separately record contact,
wheel-velocity reversal and body rise, and retain physical/visual angles. A
near-flat landing reflects all channels immediately; a steeper one continues
settling while only one pair has rebounded. No physics response was tuned or
claimed to resolve every reported ghost bounce. Ramp behavior remains unchanged.
See [landing contrasts](high-fall-ghost-contact.md#immediate-versus-delayed-landing-contrast).

Validation: 608 simulation/content tests pass; native fixtures verify and strict
all-target/all-feature Clippy passes for simulation/content/game/tools. The known
low-power Tornado first-attempt miss remains explicitly ignored, with its original
assertion intact. Release profiling retains exact instrumented replay and records
whole-tick p99 of 0.82/1.56/3.02/3.34 ms across stages 1/7/17/26 on this host.
The 1 ms target remains open. AI fingerprint is v47; protocol and physics response
semantics are unchanged.


## Identical-state late-corner continuation

The combined-angle investigation now resumes four saved partial landings at
21/60/120/240 Hz. One saved state and its next source update match native Java.
From that identical native handoff, the remaining channel reflects after 48 ms
at the source rate versus 442 ms at 120 Hz. Temporary probe rebuilding discards
relative corner travel between fine updates while preserving its stored rate.
The body makes a first rise and fall in this interval; a stationary ground pause
followed by a kick is not yet reproduced. No new runtime physics or source-logic
replacement is introduced. See [state handoffs](landing-state-handoffs.md) for
the evidence, limitations and focused tests.

The late-corner cause is now qualified further: four independently integrated
vertical channels can leave a nonplanar temporary probe shape that no rigid pose
can retain. An active geometry test isolates the discarded component. Disabling
experimental scaling still leaves a delayed reflection; disabling Java fixes
also does not remove it. Independent native controls show the source mechanism:
raising the same partial-landing state by 70 cm changes the last reflection
from source update 1 to update 8 (385 ms), with complete timeline parity. These
are constructed source states, not proof of the exact reported gameplay fall.
The outstanding adaptation boundary is the pair-controller/rebuilt-pose coupling.
No runtime physics response, default or fingerprint changes in this follow-up.

## Pair-response audit before changing rebuilding

The angular/reconstruction audit now includes all 60 native free-rotation cases
at authored duration and a focused pair case demonstrating that Java discards
relative travel even without four-corner warp. Restoring fixed geometry after
measuring the arcade turn is a source function to preserve, not automatically
a defect to repair through velocity reconciliation. A temporary rate-only free
angular candidate did not remove the late rebound (120 Hz same-state timing
442→458 ms). It is not installed as a runtime change. The frozen-rate report
exposes the current nonlinear clock interpretation separately from reconstruction.
See [wheel-pair transfer](pair-rotation-transfer.md).

The compression-window follow-up isolates the saved lateral/longitudinal pairs:
their free predictions return from compression to their starting spans at about
13/12 ms, between a fine tick and an authored update. Phase checks establish
that the first source/fine contact decision already differs before rotation.
A separate reconstruction test explains why preserving the mean and chosen
fixed orientation can raise one anchor: anchoring that corner instead would
change the body's translation or replace the chosen rotation. No runtime
physics behavior changes. See the pair-response audit for the toy example and
sampling boundaries.

## Landing visibility and separate tire bounds

Paired solver/game reports now measure full-model steep, combined and high
combined falls at 21/120/240 Hz, with actual interpolated display transforms.
All 3,429 completed-state digests match. In the large 120 Hz fall, the physical
tires are 41 cm clear while lagging display tires still clip by 6 cm. The old
floor bound omitted separate tire meshes. A shared tire shape and analytic
cylinder bound fix this display-only omission, with real-fall interpolation
regressions and mesh-bound validation. Source physics is unchanged.

The late impulse remains real: at 1125 ms the virtual pending probe reaches the
contact band while physical/display tires remain about 39 cm above the floor.
The car rises and falls before that kick; a half-second stationary ground pause
is not established. Followed-body lag and the late virtual contact remain
separate from the corrected tire clipping. See [landing display layers](landing-display-layers.md).
Validation: 126 presentation and 474 simulation checks pass; paired diagnostics
and strict all-target/all-feature game/simulation Clippy pass.

## First response timing and the point-retention proposal

The same paired traces now separate first contact, first upward mean channels,
short display pulses and longer displayed-origin rises. In the large 120 Hz
case the longer origin rise starts about 133 ms after contact, not half a second;
the lower combined fall takes about 192 ms. The later last-channel kick remains
separate. Run-length sensitivity is documented rather than made a gameplay test.

A passive native-handoff calculation confirms that an independently continuing
pending point would enter the floor band after about 27 ms, versus its current
442 ms reflection. At the next sampled crossing the current rigid anchor is
still over 60 cm clear. The existing free angular formula assumes freshly
rebuilt geometry, so retaining arbitrary points without adapting that formula
would not be a coherent solver experiment. The earlier persistent-impact branch
remains historical; no state, release policy or runtime flag is reintroduced.
See the touchdown and point-retention sections of the display-layer report.


## Native phase sweep and corrected authored controls

Independent Java runs now cover 5,760 naturally descending clearance variations.
Adjacent 101/102 cm starts can change the last-channel delay by four authored
updates without changing the first upward-response update. Full native phase
fixtures and Rust parity tests isolate the five-cm contact branch and later
impulses. A separate origin-only transplant proves the existing source inverse
defect can group rear contacts and hide split response. Its correction stays.

Same-option authored controls distinguish deliberate source repairs from clock
effects. The high combined fall's first upward mean is close at authored/120 Hz,
while its last corner still differs by about 450 ms; the lower combined fall
also retains a first-response difference. No runtime change or new flag is added.
See [native impact phase](native-impact-phase.md); the testing workflow now
explicitly separates native, corrected-authored and configured-rate controls.

## Weak-turn and cross-axis motion transfer

Frozen modal controls now separate common motion, pitch, roll and diagonal
channel deformation. Independent finite geometry checks account for all roll,
pitch and cross terms; the largest cross term in the tested partial state is
0.021 cm. Large discarded travel also occurs in single-axis controls at authored
duration, where both source and adapted angular functions select the same weak
turn. Its elapsed-time multiplier is present.

The full-fall trace now separates source channels, free travel, centroid motion
and rigid-corner motion. Before the late impact, a contact-free step has channel
0 at 53.39 m/s, mean channels at 6.23 m/s and average rigid-corner approach at
6.70 m/s. The common gravity and angular contributions account for that movement;
no missing motion term was found. The open boundary is contact use of the retained
differential channels after weak angular response. No runtime physics change or
new source-bug claim is introduced. See the modal audit in the pair-transfer notes.


## Direct wheel-pair rotation experiment

Replaced the preceding landing-only fallback with `wheel_rotation = "motion"`.
One transverse pair calculation now produces angular increments during both
flight and contact, retaining the original four pairs and strongest-pair choice.
There is no compression maximum, sign gate, pending-channel lifetime or extra
rollback state. The default `"compression"` remains available and unchanged.
Agreement is v91/wire141; superseded option compatibility is not retained.

Both recorded fast falls lose their late second kick. Same-pre-contact snapshot
controls isolate the contact improvement from changed airborne attitude. The
banked phase group has more split rebounds, while steep/fast cases improve;
these outcomes remain visible, without special-case suppression. Fixed vertical channel differences also drive the body toward vertical; an
analytic component check explains that intentional handling difference. Component
geometry/subdivision tests, symmetric controls and pre/post-contact replay tests
qualify the mechanism. Slopes, ledges and player-driven contacts remain
playtesting work. See the [wheel-pair study](landing-motion-refinement.md).


## Broader motion-model qualification

Ran the existing sim/content suite with motion temporarily selected by default:
635 pass, 24 fail, including 12 changed behavior/invariant checks and 12
source/default-specific assertions. Restored the production defaults afterward.
No physics rule was altered to satisfy these observations.

Extended the reusable landing matrix with explicit motion rows (9,024 per Rust
model), added an exact/near-vertical six-second recovery report, and added a
rotation-model axis to the real-race evaluator. Completed 192 matched pack/solo
runs, plus eight thirty-second full-snapshot GGRS controls. The matched runs show
mixed power/survival changes and generally slower laps. Exact 90-degree side/nose
poses do not recover, while the nearby sampled angles do. Navigation, repair,
all-wheel touchdown response and compression's role in escaping this geometric
degeneracy need investigation before recommending the model. See the
[qualification report](wheel-rotation-qualification.md) for measurements and
reproduction. Keep compression as the default.


## Preserve compression, extend its negative domain

Replaced the transverse-only option with `compression_with_stretch`. The extension
runs inside existing pair selection, only for a negative raw compression scalar;
positive/zero compression, equal-channel suppression and the weak minimum remain.
Component traces prove bit-identical positive responses and a single elapsed-time
conversion. No new dynamic state, contacts or impulse-strength tuning was added.
Race agreement is v92/wire142. Compression remains the default.

The exact-side/nose regressions are now active passing tests, and all ninety
near/exact-vertical recovery probes settle. Both recorded fast-fall second kicks
merge into one rebound. A geometric crossing calculation restricts the extension
to the actual stretched portion of a predictor rather than counting earlier
compressed movement again. Broader qualification remains mixed: 658/11 under a
forced-default audit, including five behavior checks needing review; twenty-one
21 Hz slope/edge/ramp motion alarms; and more wasted bots in the sampled 120 Hz
packs despite improvement in some 240 Hz resource/survival metrics. The paired
192-race suite is retained and no coefficients were changed to fit its results.
Investigate the low-rate trace, repair approaches, rough support, and pack damage
before recommending the option. See the [stretch-response report](stretch-response.md).

## Ambush, chase camera and 120 Hz laptop follow-up

Campaign stages 21 and 22 assign Masheen the ambusher profile. On tracks
without authored spots, computed siting now gives a leading bot braking room
ahead of its own route position. A Masheen regression at 21 and 120 Hz covers
pulling over, waiting and attacking with exact rollback replay. In
straight-throttle six-bot campaign samples, Stage 22 seed 0 got farther into
setup with the new site, but full stops remained uncommon.

The chase camera keeps its Java-style movement-heading response and framing.
The reported flat-ground episode still needs a driving reproduction. The race effects use
procedural soft puffs, velocity-aligned streaks and tumbling fragments. The
worker now sends only confirmed snapshots the presentation thread has yet to
receive, while retaining a bounded window for skipped publications.

On the Radeon 780M laptop at 2880×1920 and 120 Hz, the Stage 26 release run with
six bots and a parked player averaged about 119–120 FPS in warmed five-second
windows with HDR and 2× MSAA. Slow frames still reached 40–49 ms in sampled
windows. With MSAA off the warmed windows averaged about 119–120 FPS, with
fewer slow frames in the observed run and one reaching 41 ms. Baseline phase
traces put the largest delays in swapchain image acquisition. These samples
establish typical throughput and show that intermittent frame misses remain.
The release samples preceded the final small flame-shape and plume-spacing
adjustments.

### Startup and individual slow frames

The previous warmup was an analysis cutoff for the first five seconds of
playback. The opt-in CPU trace now includes startup and pairs long frame
intervals with main and render schedule timings. Both schedules can overlap.

Release traces used Stage 26 with six bots and a parked player at 2880×1920
on the Radeon 780M laptop. With a fresh shader cache, one loading frame took
81 ms and ended with 40 render pipelines pending. Reusing the cache still
produced a 74 ms loading frame with 36 pending. A separate cold loading frame
spent 26 ms on the main schedule as the race scene became available. The
startup path still has scene setup and GPU pipeline preparation to reduce.

A 40 ms frame during the stable 120 Hz run lined up with 35 ms in swapchain
acquisition, 4.7 ms on the main schedule, and zero pending pipelines. The
lighter LDR and MSAA-off combination sometimes ran near 60 FPS even while
the compositor reported a 120 Hz panel mode. During that behavior it often
alternated a long acquisition with a short frame. Testing each toggle
separately kept the average near 120 FPS. HDR with MSAA off still recorded a
30 ms frame, and LDR with 2× MSAA recorded a 37 ms frame. The underlying
cause of the acquisition delays is open.

### Race reveal and Wayland presentation follow-up

Race startup hides the preview and holds the first scene behind an opaque
loading panel. Car body and wheel geometry now joins the track geometry on
the loading worker. The game installs the scene together, and the render
thread acknowledges the first scene after its queued pipelines settle. The
offline countdown waits for that handoff. A release run on the laptop reported
graphics ready 618 ms after content preparation with a fresh cache, and
386 ms on a subsequent launch with the same cache and protocol logging enabled.
Scene installation still took 27 ms on the main thread in the fresh run.

In the plain fullscreen release run, a focused 120 Hz race frame took 40 ms,
including 34 ms in surface preparation with zero pipelines pending. A separate
Wayland trace caught 50 ms and 46 ms frames, with 46 ms and 41 ms in surface
preparation. The application received no intervening presentation feedback in
those intervals. The feedback resumed within 1 ms of the corresponding frame
interval closing. Mesa was using explicit sync release points. The
[Mesa acquisition code](https://chromium.googlesource.com/external/gitlab.freedesktop.org/mesa/mesa/%2B/f037abac8a39fc91c77024682b48f79ac0f4547c/src/vulkan/wsi/wsi_common_wayland.c#2848)
shows that the explicit Wayland path waits for image release through DRM.
The trace records feedback delivery and reported presentation timestamps,
alongside the application wait. It leaves open which part of the release
path delayed progress.

Fullscreen feedback mostly set the zero-copy bit. In a windowed run with
that bit clear, a frame still took 34 ms with 29 ms in surface preparation.
This reproduces the symptom on both presentation paths. The FIFO/Mailbox
comparison lost window focus, so the brief traces did not establish a mode
effect. The game continues to use FIFO.

#### Focused presentation and fence traces

With Stage 26 at native resolution and 120 Hz, a 41.87 ms racing frame
included a 34.99 ms wait for a DRM timeline point. The client had
committed the queued buffers and the newest acquire fence completed about
31 ms before the release wait ended. The matching gap in Wayland's reported
display timestamps was 41.68 ms.

Two focused 12-second samples per presentation mode gave 7–9 estimated
missed refreshes in FIFO and 6–7 in Mailbox. The longest displayed gaps
were 41.68 ms and 42.57 ms respectively. Mesa requested presentation
feedback in FIFO. A temporary client probe requested the same feedback in
Mailbox. Both samples used the same fullscreen settings and stayed focused.

A standalone Bevy scene with a rotating cube had 41.68 ms gaps in both
FIFO samples. A separate Wayland EGL probe that just cleared its surface
also reproduced the gaps. The periodic long gaps often aligned to the
same phase of the host monotonic clock, ten seconds apart even across
independent program launches. These results localize this hitch to a
display path shared by the game and the probes on the GNOME Wayland session.

In a GNOME Shell 50.6 Sysprof capture, one EGL gap took 43.11 ms.
The KMS thread recorded the page-flip callback 41.59 ms before the
compositor's frame-clock presentation callback. No compositor frame
dispatch was marked in that interval.

A separate main-thread sample caught three 41.67–42.73 ms presentation
gaps, each ten seconds apart. During each gap, most samples were in
SpiderMonkey garbage-collector marking and GJS wrapper tracing or
finalization. The installed GJS 1.88.1 source schedules collection
through a ten-second timer. [GJS 1.88.1 timer source](https://github.com/GNOME/gjs/blob/1.88.1/gjs/context.cpp#L808-L851)

Fixing the periodic GNOME Wayland hitch is outside this game's performance
work. Keep it visible in presentation measurements and use the independent
probe and compositor traces to identify it. Continue investigating missed
refreshes tied to game work and swapchain waits whose cause is still unknown.

#### First presentation and frame pacing

Minimize time from process launch to the first visible frame. If the game
needs time to load, put up the loading screen as soon as possible. The
first visible frame ends the startup allowance for missed refreshes.
Keep presentation on cadence from then on, including the loading screen,
menu transitions, race reveal, countdown, and gameplay.

Use the normal player route as the primary performance test. Launch the
game without a race configuration, open the main menu, enter single-player,
select a car and stage, and start the race through the menu. Measure time
to the first visible frame, cadence while previews load and the camera
descends to the grid, and the first displayed countdown frame. Use
configured direct launches as a diagnostic for renderer startup. The menu
can preload and transfer its existing grid, so the direct-launch
scene-install timings do not establish the cost of the menu handoff.

Apply the same cadence target when changing cars or stages, applying
settings from the menu or pause screen, starting another race, restarting,
and returning to the menu. Include graphics settings that rebuild render
targets. Keep the current screen or a responsive transition visible while
the next view prepares in the background, then reveal it when ready.
Measure cadence during that preparation as well as on the reveal frame.

Measure launch-to-first-presentation separately from the gaps between
displayed frames that follow it. Record the longest displayed gap and
missed refreshes through the transition alongside time to countdown. Use
presentation timestamps where available. Prepare CPU assets and GPU
pipelines in the background and keep the scene handoff small enough to fit
in a frame.

For the native Wayland comparison, use the already-built release executable
and capture `WAYLAND_DEBUG=client` alongside the game's CPU and startup
logs. Check that `wp_presentation.clock_id` is `CLOCK_MONOTONIC`, log
that clock just before launching the executable, and read the first
swapchain `presented` timestamp and the subsequent presentation gaps.
Estimate missed refreshes from those gaps and the reported refresh interval.
The protocol timestamps identify when a game buffer reached the display.
The CPU log identifies where the game spent time during the same transition.

The following measurements record the renderer and prototype options used
at the time of each test. For the current renderer, see the
[native launch-to-race review](#native-launch-to-race-review-and-campaign-save-recovery).

#### Direct-launch startup timing recheck

The November 25 release build at `db3890e` plus the local wreck-effects fix
ran six configured Stage 26 launches on the Radeon 780M Wayland session,
with six bots, 120 Hz physics, fullscreen HDR and 2× MSAA. Each of three
pairs used an empty Mesa shader cache followed by a launch reusing that cache.
Temporary wall-clock markers split worker preparation and scene installation.

| Measurement | Fresh cache | Reused cache |
| --- | ---: | ---: |
| First loading render frame interval | 74–93 ms | 66–71 ms |
| Scene-install frame interval | 41–43 ms | 38–39 ms |
| Main schedules on the scene-install frame | 23–26 ms | 22–23 ms |
| Renderer acknowledgement, from pending presentation | 457–527 ms | 278–312 ms |

Across all six runs, the stage-install callback took 7.3–10.4 ms and the
prepared car install took 0.04–0.18 ms. PostUpdate alone took 8–13 ms on
the install frame. The first loading render ran before scene installation,
with 36–40 pipelines still pending when it ended. The main and render
schedule measurements overlap and cannot be summed as frame time.

The worker took 186–216 ms. Definition assembly accounted for 64–68 ms
and stage geometry preparation for 120–146 ms. Before the follow-up, the
offline menu could hand off a matching grid while the worker still built
a replacement. The graphical timings above cover direct launches only.

The menu preload now assembles the race during the camera descent and
reuses the displayed grid when its fingerprint matches the race. If the
grid is absent or mismatched, a worker prepares the replacement before
startup publishes the race. Direct launches prepare the geometry in the
initial worker job. The startup test checks each branch, including that
only the matching grid skips replacement preparation. The earlier direct
launch timings establish the size of the geometry work on Stage 26.

A graphical menu comparison used one optimized development test binary on
the same Wayland session. It drove the Stage 26 menu actions and alternated
forcing the old replacement preparation with reusing the grid, six launches
each with a warmed shader cache. Median worker time fell from 295 to 87 ms.
Median Start Race-to-countdown-state time was about 1.28 s in both cases.
Most runs were between 1.24 and 1.30 s. One run with forced preparation
took 3.11 s and its cause was not established. The preparation usually
finished during the camera transition, so the saved worker time did not
translate into a clear latency reduction in this sample.

#### First loading render frame

Stage 26 direct launches on the same Wayland session compared the normal
3D camera with a temporary 2D camera displaying the loading UI until the
race scene arrived. One optimized development test binary ran three fresh
and three reused Mesa shader-cache samples per camera. The countdown
measurement starts before graphics initialization and ends on the first
countdown state.

| Loading camera | First loading frame, fresh / reused cache (median) | Launch to countdown, fresh / reused cache (median) |
| --- | ---: | ---: |
| Normal 3D | 89.5 / 77.4 ms | 1.056 / 1.080 s |
| Temporary 2D | 95.5 / 79.4 ms | 1.060 / 1.077 s |

In the normal first render schedule, the view-preparation interval took
18–29 ms, including 7–20 ms in window surface preparation. Queueing, sorting
and render-resource preparation together took 11–29 ms. Asset and mesh
preparation through the first boundary took 13–17 ms. Pipeline queue processing
and rendering together took 5–11 ms, with 36–42 pipelines still pending at
the end of the frame. Pending-pipeline counts describe the cache state, and
do not attribute the measured stall to shader compilation.

A warmed-cache negative control ran the renderer with neither a 3D nor
2D camera active until the race scene arrived. The first render schedule
took 28–36 ms across three runs, versus 57–75 ms with the normal camera.
Assets and meshes still took 12–16 ms, surface preparation took 10–16 ms,
and 35 pipelines remained pending. Sorting and queueing took less than
0.3 ms in both groups. The subsequent render-resource preparation interval
fell from 14–23 ms with the normal camera to 0.6–0.9 ms without a camera.
That control left the window without a rendered loading view. It establishes
the size of the view-dependent work under this test configuration.

Three additional warmed-cache samples at each of two windowed sizes kept
the ordinary 3D camera active. At 1920×1200 versus 2560×1600 physical pixels,
median first render-schedule time was 41 versus 53 ms, and render-resource
preparation was 13 versus 24 ms. The ranges overlapped. Surface preparation
was 1.6–3.1 ms across both groups, so the size difference again appeared
primarily in resource preparation. The next attribution target is work
that prepares textures, buffers and bindings for the first visible view.
The 2D and no-camera probes were removed after measurement.

#### Color targets and the remaining first-frame resource work

Temporary schedule markers bracketed color-target preparation, the
`PrepareResources` and `PrepareBindGroups` sets, and selected depth, uniform,
mesh and UI systems. The markers measured wall-clock intervals and can
include neighboring systems when those run concurrently. One optimized
development build ran three warmed-cache fullscreen Stage 26 launches
per display setting on the same Wayland session.

| Display setting | Color-target interval, frame 1 | `PrepareResources`, frame 1 |
| --- | ---: | ---: |
| HDR, 2× MSAA | 9.3–13.3 ms | 17.7–20.8 ms |
| HDR, MSAA off | 9.4–13.4 ms | 11.6–19.0 ms |
| LDR, 2× MSAA | 8.1–12.9 ms | 13.2–23.5 ms |
| LDR, MSAA off | 0.09–0.24 ms | 14.6–22.6 ms |

On frame 2 the color-target interval was under 0.1 ms and the
resource interval was under 0.7 ms in those runs. On frame 1 all bind-group
preparation was under 1 ms. The depth and view-uniform markers bracketed
about 0.5–1.1 ms, with overlapping intervals. HDR and multisampling
therefore affect one startup cost, while a separate first-use cost remains
inside `PrepareResources`.

The Radeon 780M used GPU light clustering by default. Three more warmed
launches per mode temporarily forced Bevy's CPU path or kept the GPU path.
The median frame-1 `PrepareResources` interval was 17.5 ms in each group.
Switching cluster backends left the remaining spike present.

A second camera probe used LDR without MSAA only for the loading UI and
restored the configured HDR and 2× MSAA when the race scene arrived. Three
launches per variant and cache condition gave these medians:

| Cache | First loading frame, normal → lightweight | Launch to countdown, normal → lightweight |
| --- | ---: | ---: |
| Reused | 82 → 64 ms | 1052 → 1043 ms |
| Fresh | 79 → 75 ms | 1043 → 1019 ms |

The lightweight overlay removed the color-target cost in every sampled first
frame. Fresh-cache runs still overlapped on the overall first-frame and
countdown times, and the marker interval around `PrepareResources` was
still elevated. The camera and clustering experiments stayed outside the
driver.

#### Individual render-system timings

A disposable profiler timed the system bodies while keeping the existing
render schedule, dependency graph and access declarations. Across three
warmed-cache Stage 26 launches, the 36 `PrepareResources` systems that ran
on frame 1 took 0.61–1.17 ms in summed body time. The largest individual
call was 0.81 ms, in GPU cluster preparation. The earlier 12–24 ms marker
interval also covered work from systems in the enclosing `Prepare` set
that can run between those markers.

The broader trace resolved the dominant first calls to the linked Bevy
systems. The enclosing `Prepare` set spent **12.2–21.4 ms** in
`prepare_view_upscaling_pipelines`. That system specializes the output blit
and explicitly blocks on its pipeline before allowing a frame to present.
Elsewhere in the render schedule, `allocate_and_free_meshes` took
11.6–12.8 ms, `prepare_assets::<GpuImage>` took 3.4–4.7 ms, and
`prepare_view_targets` took 8.8–15.6 ms. These are individual body times
from three warmed-cache samples. They can overlap on the scheduler.

A prototype queued the same output blit as soon as Bevy acquired the
swapchain texture, ahead of view-target setup. The later blocking call
fell below the 0.08 ms reporting threshold in all six prototype runs.
The first loading-frame interval improved with both cache conditions
on the Radeon 780M with Wayland, fullscreen HDR, and 2× MSAA. Each row
compares three baseline runs with three prototype runs using the same
optimized development build.

| Shader cache | Baseline first frame, median (range) | Early blit, median (range) | Time to countdown, baseline → early blit median |
| --- | ---: | ---: | ---: |
| Warm | 85.9 ms (84.0–88.7) | 76.7 ms (69.7–77.7) | 1,108 → 1,112 ms |
| Fresh | 77.9 ms (70.5–99.3) | 63.5 ms (62.6–76.8) | 1,046 → 1,048 ms |

The countdown result was effectively flat in this sample. A separate
warmed-cache test reduced the initial mesh allocator slab from 1 MiB
to 64 KiB. Median time in the allocator rose from 12.3 to 14.3 ms, and
first-frame times overlapped. The profiler and prototypes were removed
after the investigation.

#### Track mesh preparation and displayed cadence

Track mesh transforms, merges, and layer material preparation now run in
the existing geometry worker for direct launches and stage previews.
Scene installation registers the prepared assets and attaches the scene
in one handoff. The menu continues to reuse its grid when it matches.

An interleaved comparison ran three launches per build and cache
condition on the 120 Hz Radeon 780M Wayland session with fullscreen HDR
and 2× MSAA. The race used Stage 26 and six bots. Game timings measure
the main schedule on the install frame. The Wayland numbers come from
compositor presentation feedback.

| Median | Fresh cache, before → after | Reused cache, before → after |
| --- | ---: | ---: |
| Launch to first displayed buffer | 284 → 267 ms | 256 → 259 ms |
| Main schedule on the install frame | 24.4 → 14.5 ms | 24.3 → 16.2 ms |
| Update on the install frame | 12.9 → 3.7 ms | 14.0 → 5.1 ms |
| Longest displayed gap through graphics readiness | 41.7 → 25.0 ms | 35.6 → 25.0 ms |
| Estimated missed refreshes through graphics readiness | 10 → 10 | 7 → 9 |
| Launch to renderer acknowledgement | 834 → 936 ms | 683 → 662 ms |

The change saved 8–10 ms on the install frame's main schedule. The
updated build displayed its first buffer at 248–268 ms, and every run
still missed refreshes during loading. Longest displayed gaps were
17–50 ms. Time to graphics readiness went up in the fresh-cache sample.
The experiment establishes a reduction in main-thread work on this
machine. A larger sample is needed to establish changes in first-buffer
latency, missed refreshes, or overall loading time. The cost to finish
the install, extract the scene, and prepare its GPU resources remains
on the path between displayed frames.

#### Offscreen race reveal

A direct-launch prototype kept the loading UI on a lightweight window
camera and rendered the race separately at native resolution with HDR
and 2× MSAA. The window camera composited the same race texture after
reveal. Countdown screenshots from the current path and prototype both
showed the race and HUD. The two cameras shared Bevy's render schedule
and GPU.

Each comparison used one optimized development executable, with three
baseline and three prototype launches per shader-cache condition. The
Wayland compositor reported the longest gap from the first displayed
buffer through graphics readiness.

| Prototype | Fresh cache, baseline → prototype median | Reused cache, baseline → prototype median |
| --- | ---: | ---: |
| Offscreen, ordinary pipeline creation | 41.7 → 308.4 ms | 41.7 → 282.4 ms |
| Offscreen, blit pipeline precompiled | 33.3 → 50.0 ms | 33.4 → 58.4 ms |

The first race texture triggered Bevy's synchronous wait for a newly
specialized output blit. In separate fresh- and reused-cache profiles,
`prepare_view_upscaling_pipelines` took 241 and 209 ms on that frame.
Precompiling the exact target-format pipeline before activating the
camera removed that long wait in all six retests. The first-display
timings varied, and the longest gaps during later loading were still
worse than the baseline. Median launch-to-renderer acknowledgement also
rose from 1.26 to 1.50 seconds with a fresh cache and from 1.34 to
1.52 seconds with a reused cache. The additional camera and target
were removed after measurement.

#### First window blit

The normal window path now starts compilation of the first output blit
as soon as Bevy has the swapchain's view format. View target preparation
can overlap compilation. Bevy still owns the final draw and its readiness
check. The change runs only for the first presentation of a single window
view, on builds where Bevy can compile pipelines asynchronously.

An interleaved Stage 26 comparison measured the compositor's first
displayed buffer with the optimization toggled in the same optimized
development executable. Three fresh-cache launches per variant gave
medians of **293 → 269 ms**, and three reused-cache launches per variant
gave **272 → 257 ms**. A normal menu launch also presented frames.
Visible gaps still occurred during race loading. Early compilation
reduces the wait for the first picture and does not establish smooth
cadence through the scene handoff.

#### Normal menu to countdown

The native probe launched into the main menu, turned HDR off and back
on through Settings, opened Freeplay, changed the track and car, and
selected Start Race. It used the native button actions and captured
Wayland presentation feedback on the Radeon 780M at 120 Hz. The race
was Contrary To Popular Believe with six bots. Each shader-cache
condition had three interleaved launches per optimized development
build. Countdown timing ends at the game state marker.

The menu had been assembling the grid's race definition on its own
main thread while the offline worker assembled the same definition.
The synchronous assembly took 42–49 ms in the interleaved baseline.
The preview now takes the worker's definition and continues drawing
while it is pending. The same definition goes into the actual race.

| Median from Start Race to countdown | Fresh cache, before → after | Reused cache, before → after |
| --- | ---: | ---: |
| Longest displayed gap | 43.4 → 43.2 ms | 44.2 → 11.0 ms |
| Estimated missed refreshes | 7 → 5 | 8 → 0 |
| Time to countdown state | 1,250 → 1,251 ms | 1,248 → 1,249 ms |

Two of three updated warm runs had zero estimated missed refreshes.
In two fresh-cache runs the longest app frames instead spent 29–43 ms
acquiring the swapchain image, with no pipelines pending. Opening
track selection and changing the track and car showed zero estimated
misses across the twelve interleaved runs. Timed HDR
preference writes took 1–30 ms on the main thread using an isolated
settings directory on the workspace filesystem. The longest writes
aligned with roughly 33–35 ms app frames. This is a separate source of
settings hitches addressed by background preference saves.

#### Background preference saves

Preference changes apply immediately and queue a snapshot for the I/O
pool. The store runs one atomic write at a time and keeps the newest
snapshot if more edits arrive before it finishes. On normal exit it
waits for the active save and flushes the pending snapshot. The settings
panel shows save progress and any file error.

Six interleaved normal-menu launches per build toggled HDR off and
restored it on the same Radeon 780M Wayland session. The twelve
synchronous saves spent 5.6–6.5 ms each on the frame thread in this
comparison. Queueing the save in the revised build took under 0.01 ms
each time. Display gaps still varied, including one 142 ms gap after an
HDR toggle with 2.5 ms on the main schedule and 162 ms on the render
schedule. The file-write stall is removed from regular frames. The
rendering work triggered by changing HDR still needs separate timing.

#### HDR render-target preparation

A disposable system profiler timed HDR toggles in the normal settings
menu at 2880×1920, 120 Hz and 2× MSAA on the Radeon 780M Wayland session.
On the HDR-off frame, Bevy's `prepare_view_targets` took a median of
43.1 ms with a fresh Mesa shader cache and 24.9 ms with a reused cache.
The respective ranges were 11.3–63.5 ms and 10.5–26.9 ms across five runs
per condition. Switching HDR changes the format of the two main color
textures and the multisampled texture, which Bevy obtains through its
render-thread texture cache. The instrumented runs attribute the
reproduced stall to that system. The original 142 ms displayed gap
predates these system timings. A window-size comparison was inconclusive
because the smaller window lost focus.

In a second probe, the HDR view kept drawing while a worker created
the three replacement LDR textures and their views. The worker took
12.2–19.1 ms over six runs, and the worst displayed gaps in the toggle
intervals were 13.9–21.5 ms. This covers allocation while the old view
presents. The probe did not install the textures or exercise the new
configuration's first draw. Bevy 0.20's public texture cache API does
not accept textures prepared by a worker, so the handoff needs a renderer
integration that can reuse them and verify first-use readiness.

For that handoff, keep the latest requested configuration as the
target. Accept a completed preparation only if its configuration,
viewport size and render device still match the request. Keep drawing
with the applied configuration until the replacement is ready. Clear
the pending change if the player returns to the applied configuration.
Verify rapid toggles and out-of-order completions before enabling the
handoff. Preference saves already keep the latest queued snapshot.

If keeping the current 3D view active uses too much of the frame budget
during preparation, test a lightweight loading view for the handoff.
It should keep presenting and accepting input while the graphics change
finishes, then return to Settings with the latest choice applied. Measure
the transition into and out of the loading view as well as the time
spent there.

#### Restart, return to menu, and a second race

Six focused Wayland sessions at 120 Hz drove the normal menu through
Freeplay on Contrary To Popular Believe with six bots. After the first
countdown, the probe opened Pause, restarted, returned to the main menu
from the restart countdown, and started the same stage again. Three
launches used a fresh shader cache and three reused it. Display gaps
include the first 120 ms after each completion marker to cover the
first frames rendered in the new state.

| Transition | Longest displayed gap across runs | Runs with zero estimated missed refreshes |
| --- | ---: | ---: |
| Restart | 8.3–16.8 ms | 5 of 6 |
| Return to main menu | 8.3 ms | 6 of 6 |
| Browse again | 8.3–42.0 ms | 5 of 6 |
| Start second race | 17.2–44.6 ms | 0 of 6 |

The restart countdown state arrived 25–34 ms after the restart action.
The return-to-menu state arrived 11–12 ms after the menu action.
There was no evidence of a recurring restart or return hitch on this
shared path. The two largest gaps while browsing again or starting the
second race coincided with roughly 39–40 ms swapchain acquisition waits
and zero pending pipelines. Other misses near the second countdown had
21–23 ms of main-thread work.

Follow-up phase timing put 16–19 ms in `PreUpdate` on the slow second
handoff frames, with under 0.4 ms in state transitions. Direct system
timing found several `Assets<T>::track_assets` calls taking 7–16 ms
together. Each call takes the same asset-server write lock, so their
elapsed times overlap. The traces locate the stall around asset tracking.
They leave open which asset operation holds the lock. The UI text
system also took 7–10 ms on the initial countdown reveal in three
profiled runs.

A fresh-cache and a reused-cache control retained the menu's preloaded
car handles through race start. The fresh-cache control still showed
an asset-tracking stall of about 10 ms in `PreUpdate`. The warm control
and its baseline both had zero estimated missed refreshes into the second
countdown. Retaining those handles alone did not resolve the stall.
The temporary instrumentation and retention change were removed.

#### Asset lock and decoded music cleanup

A disposable Bevy 0.20 build timed waits and holds on the asset-server
lock separately. In six focused normal-menu lifecycle runs, leaving the
menu released three decoded music assets per race launch. Their PCM
buffer cleanup held the write lock for 7.6–18.2 ms. On one launch, nine
car asset removals took about 0.08 ms of cleanup after waiting nearly
12 ms for the lock.

The soundtrack asset and its playback decoder still share one PCM
buffer. When the last reference goes away, the backing allocation now
goes to Bevy's I/O pool for deallocation. In four retests, the probe
reported no asset-lock waits or holds of 1 ms or more during either
race launch. The two interleaved baseline runs had longest displayed
gaps of 20–27 ms into the second countdown. The updated runs recorded
8–19 ms, with missed refreshes in three of four runs. Follow-up needs
to account for remaining render and presentation delays. The temporary
Bevy patch and diagnostic harness were removed.

#### Countdown glyphs and HDR cache handoff

A hidden startup label preloaded the countdown glyphs at their normal
size. In four baseline launches, Bevy's UI text system spent 5.1–7.5 ms
on the reveal. With the glyphs preloaded, three runs fell below the
4 ms reporting threshold and one took 5.7 ms. The displayed reveal
gaps overlapped across variants and time to first presentation varied.
The extra startup label showed no reliable gain in displayed cadence.

A separate HDR prototype prepared a replacement Bevy texture cache on
a worker while the old view drew, then installed it on the frame that
applied the new setting. It completed the HDR-off and HDR-on handoff in
four runs. The longest displayed gaps while turning HDR off were
15–108 ms. The slow frames appeared before installation, while the
allocation was running. Three rapid off/on trials deliberately held
the off request in flight. The renderer discarded all three obsolete
caches and kept the original setting visible.

Starting the worker after frame submission brought the HDR-off
allocation to about 13–16 ms in four follow-up runs. Three runs had
longest gaps of 15–17 ms and one had a 49 ms gap. The latter included
44 ms in swapchain acquisition before the cache was ready. Its display
gap aligned with the same ten-second host-clock phase seen in the
release comparison below. The staged
switch worked in this menu fixture, and the latest-request check
worked in the rapid-toggle trials. It still missed refreshes, and the
prototype replaced Bevy's entire texture cache. Both prototypes were
removed after measurement.

#### Release build frame pacing

The same source was compiled with the repository's optimized development
and release profiles. Release adds higher optimization, ThinLTO and one
codegen unit. A temporary action driver exercised the normal main menu
and Freeplay controls on the Radeon 780M at 2880×1920, 120 Hz, fullscreen
with HDR and 2× MSAA. Each profile had two runs with a fresh Mesa shader
cache and two with a reused cache. All eight runs completed without
losing focus.

| Wayland presentation time | Optimized development | Release |
| --- | ---: | ---: |
| Process launch to first displayed frame | 286–346 ms | 249–335 ms |
| Longest gap while toggling HDR off and back on | 12.9–32.7 ms | 8.3–17.5 ms |
| Longest gap from first Start Race through countdown reveal | 8–29 ms | 9–42 ms |
| Longest gap through restart | 8.3 ms | 8–26 ms |
| Longest gap through return to main menu | 8–9 ms | 8.3 ms |
| Longest gap from second Start Race through countdown reveal | 8–18 ms | 8.3 ms |

Release completed all four second launches at the display's nominal
8.33 ms cadence. First-frame times overlapped, and initial launch still
took about 1.23–1.27 seconds to reach the countdown state in both
profiles. The first race's 42 ms release gap coincided with an app
frame that spent 39 ms acquiring the swapchain image and 1.8 ms
on the main schedule. Both reused-cache release runs also recorded
roughly 21 ms of main schedule work on slow frames in the countdown
window. Use the release profile and presentation feedback for
frame-pacing acceptance. The temporary action driver was removed.

The HDR prototype's 49 ms gap began at monotonic time 60,839.940 s.
The 42 ms first-race gap in release began at 61,639.947 s. Ten gaps
across all eight release and development captures began within 11 ms
of the same ten-second clock phase. They lasted 42–55 ms and occurred
at different points in the flow. This matches the periodic compositor
hitch independently reproduced in the EGL probe and associated with
GJS garbage collection. These runs recorded client presentation
timestamps, so the attribution comes from the shared clock phase.

#### First countdown HUD work

In two release runs with temporary system-body timing, the first
countdown frame used 21.5–22.2 ms on the main world. The `PostUpdate`
schedule used 18.1–19.1 ms, of which Bevy's UI `text_system` took
7.1–8.8 ms. The gaps at reveal were 16.3 and 20.0 ms. CPU sampling in a
separate release run identified image initialization for new font atlases
and glyph hinting inside the text system. Timing deferred commands in
three more release runs found 3.8–8.4 ms across the UI systems that
initialize and propagate camera and render-target information to the
new HUD hierarchy.

The normal menu now prepares the fixed countdown and counter glyphs on
the compute pool during the camera descent. It registers the resulting
images and atlases ahead of the HUD reveal. They use the live font,
effective UI scale and the same hinting as the visible text.

Three interleaved release runs per variant on the same 120 Hz session
used a reused shader cache. On the reveal frame, text-system work fell
from 4.6–5.5 ms to 2.1–2.7 ms. Main-world work fell from 16.0–16.9 ms
to 13.7–15.7 ms. Longest display gaps in the reveal window were
11.5–18.1 ms before and 13.2–26.0 ms after. The 26 ms sample included a
later slow frame with 2.9 ms in the main world. The comparison confirms
the CPU saving and leaves the display cadence target open.

The remaining reveal work includes the deferred UI hierarchy setup.
One baseline also spent 5.1 ms in Bevy's effects playback system
immediately before the countdown marker even with effects volume at
zero. The game now skips starting effects at zero volume. It keeps
observing race events so raising the volume resumes current cues.

#### Reusing the race HUD

The game creates its fixed race HUD hierarchy during startup and keeps it
hidden through the main menu and the matching-grid handoff. The countdown
changes visibility on that hierarchy. Returning to the menu resets the
race's result and network notice state. Nameplates still belong to the
individual race because they reference its car entities.

The no-config release replay on the fullscreen 120 Hz Radeon 780M used
one fresh-cache and three reused-cache runs per build. The baseline used
the earlier glyph optimization. The retained-HUD build also includes
the zero-volume audio fix. Captures made while an earlier test process
was using the CPU were discarded and repeated.

All three reused-cache countdown reveals held 8.33 ms cadence, up from
one of three in the baseline. Two baseline reveals spent 18.7–20.1 ms on
the main world. No updated warm reveal reported a main-world stall
above the slow-frame reporting threshold. All four updated runs also
held cadence at restart, return to menu and second launch.

Two warm first launches still had 15.2–19.0 ms display gaps earlier in
the camera transition. The updated fresh-cache run had a 16.7 ms gap
just before the reveal, with 16.8 ms in the render schedule and 2.0 ms
on the main world. HDR toggles still had displayed gaps above one
refresh interval.

An additional warmed-cache CPU sample caught a 15.2 ms render
schedule with 4.1 ms in surface preparation and 6.8 ms in the
render-submit interval during the first camera descent. The main
world used 2.2 ms. Render-thread samples covered memory copies,
allocation and Vulkan calls. The HDR-off sample also captured new
pipeline queueing and render commands with surface preparation below
0.3 ms. Render work remains a source of missed refreshes here.

Time from process launch to first presentation varied from 294–479 ms
in the warm baseline and 425–493 ms with the retained HUD. The single
fresh-cache pair took 505 and 539 ms. With the action driver and system
profiler disabled, three more warm startup samples had medians of
248 ms in the baseline and 264 ms with the retained HUD. The baseline
ranged from 247 to 455 ms and the updated runs from 254 to 266 ms.

#### Relief index uploads and Settings rendering

The camera descent changed the relief painter order about twenty times
in the warm Freeplay probe. Each change had been marking the whole mesh
as modified. The vertices and mesh allocation are now stable. The render
world uploads the new index order to the mesh's index buffer, padding the
unused overview triangles with zero indices. It repeats the write when
the allocator moves the buffer. The geometry test checks that camera and
overview changes reorder the draw without producing a mesh asset event.
The two GPU readback fixtures cover the draw order against cars, walls
and intersecting relief.

Settings now covers the viewport with an opaque panel, letting the camera
draw its UI while culling the covered scene meshes. In two paired warm
release captures on the 120 Hz display, the slow HDR-off frame had 16
pending render pipelines before the change and two with the lighter
view. Maximal HDR-off display gaps were 11.9–13.4 ms before and 8.4–15.0 ms
with the lighter view. The render target still changes format and the
captures leave the zero-drop target open.

The display locked before the combined follow-up. An isolated 120 Hz
GPU display ran the complete release flow with fresh and reused shader
caches, including closing Settings with HDR still off. Those samples
exercised the new paths and recorded render-system timings.

After the display was unlocked, four focused release replays collected
physical presentation feedback. In the updated fresh-cache run, the
longest gap from closing Settings through the next Freeplay action
was 12.0 ms, compared with 16.0 ms in its baseline. Both updated runs had zero
estimated missed refreshes during first race launch, restart, return to
menu and second race launch. The longest first-launch gaps were 8.3 ms
with the reused cache and 11.4 ms with a fresh cache. The updated warm
run still recorded a 41.7 ms HDR-off gap with 38.7 ms in swapchain
acquisition. The paired sample leaves HDR frame pacing open.

#### Closing Settings after changing HDR

The 41.7 ms gap began at monotonic time 66,074.951 s. Four other
42–46 ms gaps in the neighboring captures began within 10 ms of the
same phase of the ten-second host clock, at different points in the
menu flow. The timing matches the previously profiled compositor hitch.

The earlier 16.0 to 12.0 ms comparison included part of the following
Freeplay action. In those captures the display was already holding
roughly 15.6 ms and 11.8 ms intervals respectively while Settings was
still open. Each cadence continued through the close.

A follow-up used the same release executable and kept index-only
uploads enabled on both sides. Each side ran once with a fresh shader
cache and once with a reused cache. The probe turned HDR off, left
Settings open for roughly 420 ms, then closed it and waited another
300 ms before opening Freeplay. With the opaque Settings view, both
replays held 8.34 ms cadence for the first 120 ms after closing and
through the rest of the wait. The control also held cadence in the
fresh-cache run. In its reused-cache run, intervals up to 17 ms were
already present before closing and continued during the return.
The render-submit system stayed below 1.8 ms across all four return
windows. A loading cover would be useful if work needs to finish before
the scene appears. These replays showed no close-specific render stall
that required one.

A second follow-up compared Back on the next available update with a
roughly 420 ms hold. Both used the same release executable and opaque
Settings view. Each timing had two fresh-cache and two reused-cache
runs on the physical 120 Hz display. Back arrived 8–14 ms after the
toggle in the immediate runs. The main-world camera already had HDR
off at that point in all eight captures.

| Timing | Longest display gaps in the first 120 ms after Back |
| --- | --- |
| Immediate | 8.34, 8.34, 13.47, 16.85 ms |
| Delayed | 8.34, 8.34, 12.39, 13.80 ms |

Both timings held 120 Hz in two of four runs. The slower sustained
cadences were already present while Settings was open. One immediate
fresh-cache run also had a distinct 16.85 ms gap, with a nearby render
schedule taking 30.1 ms, including 8.8 ms in surface preparation and
3.7 ms in render submission. A preliminary optimized development run
had an 88.7 ms gap during concurrent release compilation. That sample
was excluded from the release comparison. The paired release samples
leave the benefit of delaying Back uncertain. The temporary action
driver was removed.

The earlier system timings isolate render-target preparation as a source of
toggle stalls. The first frame in the new format may also specialize render
pipelines. The immediate-close release sample only split out surface preparation
and submission, so its remaining 17.6 ms of render work cannot be assigned to
either cause from that sample. Delaying Back leaves the target allocation in the
toggle frame.

#### Warm HDR and LDR targets in a minimal Bevy example

Run `cargo run --release -p nfm-game --example hdr_switch` and press **H** to
switch the spinning cube's internal HDR format. `-- --fullscreen --auto` runs
16 automatic toggles in FIFO at the display's full resolution. Add
`--live-target` to change the `Hdr` component on one camera for comparison.
`--interval-ms 1` requests a change on each available update in the automatic
run.

Two cameras frame the same scene and share the window. Bevy prepares one set
of main targets and pipelines for each format during initialization. After
warmup, a system runs immediately before the camera driver and selects which
camera draws. Both cameras stay in extraction and preparation, and the scene
draws once per frame. The switch changes the camera selection without creating
a different window surface. The render trace identifies the format and texture
IDs used by each selection.

In a release run on the physical 2880×1920, 120 Hz Wayland display with the
Radeon 780M, both color textures and the 2× MSAA texture kept the same IDs
for each format in all six paired-camera captures. The live-camera control
used a new texture set on every toggle at 200 ms intervals. Both warm paired
runs and the run that switched on consecutive updates had zero estimated
missed refreshes near 48 switches, with a longest gap of 8.36 ms. The window
for each switch extended from 20 ms before render selection to 55 ms after it.
Both warm live-camera runs also had zero estimated misses near switches, with
longest gaps of 9.99 and 10.81 ms. One cold live-camera run showed a 14.38 ms
gap at its first HDR-off switch. One cold run of each path ran below 120 Hz
between switches as well. The 43–46 ms outliers in three paired captures began
within 3 ms of the same phase of the ten-second host clock, matching the
previously observed compositor hitch pattern.

This example keeps the extra view preparation and both color target sets in
memory. At 2880×1920 and 2× MSAA the extra LDR color targets have about 84 MiB
of raw pixel storage. The example uses the pinned Bevy render schedule with
a small scene and a fixed window size for measurement.

#### One camera with a temporary HDR target allocation

Run the Linux prototype with `NFM_EXPERIMENT_HDR_HANDOFF=1 cargo run --release
-p nfm-game` and use the HDR control in Settings. The worker prepares the
replacement color textures after frame submission while the current camera
continues to present. A private color cache feeds Bevy's normal view-target
preparation system. The other render passes retain the shared cache. The old
color cache is retired when the camera switches. A request includes the target
HDR mode, viewport dimensions, and MSAA setting. Only the latest matching
allocation can advance the switch.

If Back arrives during a switch, the current menu or pause page stays covered
by an animated applying screen. The game culls the track until it draws the
first lightweight frame in the new format. It then prepares the destination
scene under the cover and reveals it after the applicable pipelines finish.
The request and transition state are exercised by the game tests, including
an HDR request that is canceled and superseded before Back.

The release comparison used the physical 2880×1920, 120 Hz Wayland display
with 2× MSAA and the Radeon 780M. The action driver requested HDR off/on/off
on successive updates and then activated Back. In the cold-cache comparison,
the longest presented gap from the first toggle until 100 ms after closing
was 21.0 ms with the ordinary toggle and 12.6 ms with the handoff. The handoff
capture was already presenting at roughly 12.6 ms intervals before the toggle.
The replacement targets were prepared 61 ms after the first input, installed
at 84 ms, and the destination was visible at 433 ms. In a warm capture the
handoff held its preceding roughly 12.3 ms cadence through the same flow and
closed at 349 ms. One warm control held 8.34 ms. Another warm handoff capture
did not install the last request because its button was rebuilt between the
driver's activation and dispatch. Settings now updates labels on existing
buttons when the list of controls is unchanged.

In optimized development builds of the revised flow, both the fresh-cache and
repeat captures held 8.34 ms menu cadence through HDR off and immediate Back.
There were zero estimated missed refreshes in both menu windows. The covers
stayed up for about 458 ms, mostly while the track pipelines compiled. The
same runs opened Settings through a paused-race fixture and switched HDR on.
Those transitions also had zero estimated missed refreshes, with maximum
display gaps of 10.15 and 10.51 ms and about 51 ms of visible cover. The
paused-race control also had zero estimated misses. The pause menu currently
has no Settings entry. The results show the handoff can preserve cadence,
with inconsistent release cadence and first-use cover duration still open.

#### Dedicated 2D Settings and loading camera

Set `NFM_EXPERIMENT_HDR_2D=1` alongside `NFM_EXPERIMENT_HDR_HANDOFF=1` to make
Settings and its loading cover draw through a separate SDR camera with MSAA
off. The window and its swapchain stay the same. The color targets for the
2D view are cached separately, so installing the new 3D target cannot evict
them. The 2D camera is active only while Settings or the cover is visible.
Its two textures are retained between visits and occupy about 42 MiB at
2880×1920.

The 3D camera retains its target while the 2D view presents. The renderer
queues destination pipelines while the 2D view draws, then draws the prepared
scene into its own target with window output skipped. The window is handed
back to the 3D camera on the following update after readiness is acknowledged.
The remaining shared resources include the graphics device and surface.

In optimized development captures of this version, the 2D cover held 8.34 ms
on the menu replay with a reused cache and in the menu portion of the paused-
race fixture. The paused-race transition in that fixture had a maximum
10.20 ms gap and zero estimated missed refreshes. Two separate fresh-cache
menu captures had 12.50 and 13.17 ms maxima during the toggle, compared with
12.39 and 13.08 ms before it. The slower cadence persisted while only the 2D
cover was drawing.

Final release captures used the physical 2880×1920, 120 Hz Wayland display and
2× MSAA for the scene. Both cover paths held roughly 8.34 ms before each of
three menu replays. Each path kept that cadence through two replays and had
one 16.7 ms presentation gap in the third. The 2D miss was in a fresh-cache
replay. Around that gap a render schedule took 27.5 ms, with 0.08 ms in surface
preparation and 0.78 ms in submission. The worker completed the allocations
around the end of that schedule, and the switch installed them afterward.
The capture does not isolate the cause of the intervening render-thread time.

The final paused-race fixture kept 8.34 ms cadence through the menu toggle.
In the paused race, the 2D cover stayed up for about 43 ms and the display
missed two refreshes after returning to the 3D view. The 2D route remains
experimental. It isolates the on-screen cover from the 3D draw, with similar
frame-pacing results across the small release comparison.

#### Vulkan allocator contention during the HDR handoff

A disposable native profiler traced Vulkan calls and symbolized futex waits
in the release build on the Radeon 780M. During an HDR-off request, the worker
entered `vkAllocateMemory` for a 256 MiB backing block while holding wgpu's
Vulkan device memory allocator mutex. The block is the allocator's pooled
allocation for the new textures. In the same interval, Bevy's image upload
system tried to allocate a staging buffer and waited in `create_buffer` on
that allocator. Bevy's render schedule waited for the system before it could
finish the 2D frame. Some captures also showed staging-buffer destruction
waiting on the allocator.

In three interleaved release controls, the Vulkan call took 11.7–15.8 ms
and the staging-buffer lock wait took 10.6–13.7 ms. Adding a 15 ms sleep
inside that specific call, while the worker held the mutex, raised the
staging-buffer wait to 24.9–31.5 ms. The associated render schedules took
28.7–34.6 ms with under 0.2 ms in surface preparation. The delay finished
before the replacement textures were installed and before track pipelines
were queued. The upload recorded a 512×512 image immediately after the lock
released in the three ordinary controls.

Two additional controls used one optimized development executable. Prewarming
the Settings status and cover glyphs moved the 512×512 upload out of the
toggle interval in all three trials. The 9.5–11.4 ms lock wait still occurred
in Bevy's `prepare_lights`, which requests a staging buffer while the 3D view
is kept in preparation behind the 2D cover. Selecting wgpu's `MemoryUsage`
hint changed the worker allocation pattern from one 256 MiB block to two
64 MiB blocks. The longest observed staging-buffer wait fell to 2.3–3.1 ms
over three trials. This shortens the critical section on the measured setup.
These trials do not establish the hint's effect on other rendering workloads
or its frame-pacing benefit across machines. A late 53.4 ms gap in one trial
contained 50.8 ms in surface preparation and matched the recurring ten-second
phase of the compositor hitch. The temporary profiler and variants were
removed from the game source.

#### Release comparison of wgpu memory hints

One release executable selected wgpu's default `Performance` hint or its
`MemoryUsage` hint at startup. Twelve Wayland captures paired the hints on
the Radeon 780M at 2880×1920, 120 Hz, and 2× MSAA. Each route had two pairs
with fresh Mesa shader caches and one with reused caches. The replays started
in HDR, opened Settings, toggled HDR off, pressed Back immediately, and
started the same seven-car freeplay race with seed 0. The 2D-cover route
used the experimental background handoff. The ordinary route used Bevy's
live camera format change.

| Settings route | Memory hint | Startup to first displayed frame, median | Longest display gaps around HDR off, one per run | Start Race to countdown, median |
| --- | --- | ---: | --- | ---: |
| Ordinary | `Performance` | 455 ms | 12.88, 16.78, 16.92 ms | 1,241 ms |
| Ordinary | `MemoryUsage` | 447 ms | 16.72, 8.34, 16.98 ms | 1,241 ms |
| 2D cover | `Performance` | 444 ms | 17.49, 12.38, 16.35 ms | 1,237 ms |
| 2D cover | `MemoryUsage` | 470 ms | 17.34, 17.62, 17.35 ms | 1,255 ms |

The HDR window includes the first 100 ms after Settings closed. Most runs
were already presenting at roughly 12–17 ms while Settings was open. The
slower cadence continued through the toggle under both hints. The 95th
percentile of the first driving interval was 8.34 ms in every run to
two decimal places. Two isolated display gaps of 44 and 53 ms during race
launch or driving aligned with the recurring compositor phase and contained
42 and 56 ms in surface preparation, respectively.

Four additional instrumented release captures confirmed the allocator effect.
The default hint made one 256 MiB request and the longest staging-buffer wait
was 6.4–6.7 ms. The smaller-block hint made two 64 MiB requests and held each
staging-buffer wait to 1.7–2.1 ms. This reduced the measured lock wait. The
on-screen comparison showed mixed results around the toggle and similar
startup and race timings across the small sample. The temporary comparison
code was removed from the game source.

#### Reusing the outgoing HDR target memory

Nine release traces recorded the replacement textures' Vulkan memory
requirements at several window sizes and MSAA settings. Creating an image
object took under 0.1 ms in these runs. The extra time came from obtaining a
new device-memory block when the existing pool could not fit another set of
targets. The 2D cover was already presenting during these allocations.

| Size and MSAA | Total new SDR color texture requirements | New device-memory block |
| --- | ---: | --- |
| 2560×1600, off | 32.7 MiB | None in one run |
| 2560×1600, 2× | 65.3 MiB | None in two runs |
| 2880×1920, off | 43.3 MiB | None in two runs |
| 2880×1920, 2× | 85.7 MiB | 256 MiB in both runs, 8.0–8.2 ms |
| 2880×1920, 4× | 128.1 MiB | 256 MiB in both runs, 9.3–9.6 ms |

The earlier handoff kept the HDR color targets until it installed their SDR
replacements. A disposable variant explicitly released the three outgoing 3D
textures while the independent 2D cover owned the window. Release took about
0.23 ms in three optimized development HDR-off runs. All three runs reused
device memory and avoided the 256 MiB request, including the 4× run. The
reverse switch still requested a new block in both development trials with
early release. At 2880×1920 and 2× MSAA, the replacement HDR targets required
171.4 MiB after releasing about 85.7 MiB of SDR targets.

Eight additional release captures compared both directions at the default
2× MSAA. Both HDR-off controls requested a new 256 MiB block. Both early
release runs destroyed all three outgoing images before the worker ran and
made zero `vkAllocateMemory` calls for the replacements. Both HDR-on early
release runs and their controls still requested a new 256 MiB block. The
traces confirm the memory reuse in the HDR-off direction. Observed menu
cadence varied before the toggle, and one 44.3 ms presentation gap began
before early release and matched the recurring compositor phase. The sample
does not show a consistent display-cadence gain. The prototype exercised
one toggle followed by immediate Back. Rapid reversal and resize during
retirement remain open before using the technique in the game. The temporary
runtime changes were removed after capture.

#### HDR-off retirement and recovery

The experimental 2D handoff now retires the outgoing HDR color targets after
the 2D camera has submitted a frame for the current viewport. The render
world suspends 3D target preparation until it has compatible replacements.
When the player reverses the toggle, restoring the prior format remains a
request even if that format still matches the camera component. A resize
invalidates the earlier request and any readiness acknowledgement for its
dimensions. The cover stays active until the latest request draws a complete
scene under it. This route uses the existing `NFM_EXPERIMENT_HDR_HANDOFF=1`
and `NFM_EXPERIMENT_HDR_2D=1` flags.

Ten release replays on the physical Wayland display completed. Three runs
turned HDR off and immediately pressed Back, three used the previous handoff
as a control, two reversed the request after retirement, and two resized the
window after retirement. Both reversals restored HDR and both resizes returned
in SDR at 2080×1300. The render trace showed the prepared cache being
installed for the final request. The instrumented HDR-off run made zero
`vkAllocateMemory` calls for the replacement targets. Its control requested
a 256 MiB block and spent 8.47 ms in that call.

The release HDR-off replays with retirement had 17.5–17.6 ms maximum displayed
gaps. The controls had 15.6–17.3 ms maxima. In all six runs, roughly that
cadence was present before the toggle. Resizing produced a 41.7 ms display
gap in both replays shortly after the resize request. Both runs then
completed the handoff with the new dimensions. These measurements verify
recovery and allocation reuse while leaving consistent 120 Hz pacing open.

#### Wayland window resizing and presentation mode

The two 41.7 ms gaps in the HDR recovery replays began within 2.5–4.4 ms
of requesting the resize. The first new-size buffers were committed before
either gap ended. The first frame presented from the new swapchain arrived
44–46 ms after the resize request.

Independent release replays alternated the window between 2560×1600 and
2080×1300 without touching HDR. At 120 Hz, ordinary menu resizes under FIFO
had 33–50 ms displayed gaps. With the 2D Settings camera, FIFO gaps were
33–42 ms. The new swapchain took less than 1 ms to create in all four traced
FIFO Settings resizes. A frame latency limit of one and disabling decorations
still left 33–42 ms gaps.

Mailbox was supported by the Radeon Wayland surface. A temporary profiler
requested presentation feedback for that mode. The ordinary menu's four
resize windows had maximum displayed gaps of 16.67, 16.67, 8.34, and 16.67 ms.
Across eight Settings resizes, the maximum was 25.0 ms and four held roughly
8.34 ms. The game exposes Mailbox through `NFM_EXPERIMENT_WINDOWED_MAILBOX=1`
for Linux windowed mode. The surface capability check can fall back to FIFO.

Two optimized development replays of the combined HDR-off and resize case
used the opt-in while the 2D camera owned the window. Both held 8.34 ms through
the resize and return, with zero estimated missed refreshes. The two FIFO
controls for the combined case had 33.3 and 41.7 ms maximum gaps. All four
installed the final SDR targets at 2080×1300. The traces demonstrate an
improvement on this Wayland setup, with gaps still observed in some ordinary
Mailbox resizes.

#### Fixed-size HDR changes and rapid reversals in release

Twenty release replays compared the ordinary Settings toggle and the
experimental 2D handoff at 2880×1920, 120 Hz, and 2× MSAA on the Radeon 780M
Wayland display. Each route started in both formats, toggled on one, two, or
three consecutive updates, and pressed Back on the next update. The single
and triple sequences ran with both fresh and reused shader caches. The first
test driver could enqueue duplicate presses before dispatch. The corrected
driver queued one press per update and verified each preference change.
Every corrected replay returned with the expected camera format and saved
preference. The window size stayed fixed.

The fresh-cache HDR-off handoff held 8.34 ms from before the first toggle
through the return, and its reused-cache replay had a 9.50 ms maximum in the
transition. Seven of the ten handoff runs kept their maximum displayed gap
within 1 ms of their own baseline maximum. The other runs had a 51.0 ms gap
during a reversal, with 46.0 ms in surface preparation at the recurring
compositor hitch phase, and gaps of 20.8 and 18.6 ms about 70 ms after
returning to the menu in the two reused-cache HDR-on sequences. Most runs
already had slower-than-120 Hz cadence before the toggle. In this matrix,
the ordinary path's maximum stayed within 1 ms of its baseline maximum in
all ten runs. A separate single-toggle control in the first pass had a
108.3 ms displayed gap during a 135.2 ms render schedule, of which 12.6 ms
was surface preparation. The corrected runs did not reproduce that stall.

The 2D handoff took 279–453 ms from Back to closing Settings when the
format changed, primarily while the destination pipelines finished. Both
two-toggle reversals returned in 67–129 ms. Two additional instrumented
replays confirmed that turning HDR off reused device memory, whereas turning
it on requested a 256 MiB allocation that took 16.2 ms on the worker. The
HDR-on allocation replay retained its pre-toggle display cadence. The
results leave consistent 120 Hz pacing and the cause of the post-return
HDR-on gaps open.

#### Preparing the destination UI pipeline before the HDR reveal

Five release HDR-on controls, including four with fresh Mesa caches, each
created one graphics pipeline on a worker 14–29 ms after Settings closed.
The vertex layout matched Bevy's built-in UI pipeline. The 2D camera uses
the SDR UI specialization while it owns the window, so the HDR variant
was first requested when UI nodes moved back to the scene camera. The
Vulkan graphics pipeline call took at most 0.12 ms in the controls.

The experimental handoff now queues the destination UI variant in Bevy's
shared specialization cache, using the extracted UI view's target format
and anti-aliasing setting. The existing readiness check keeps the cover
visible while the requested pipeline is pending. At 2880×1920, 120 Hz, and
2× MSAA, the five traced HDR-on replays moved that pipeline into the cover
interval. None of the seven traced replays created a graphics or compute
pipeline in the first 225 ms after Settings closed. The replays included
an HDR-off switch and rapid reversals. All eight replays, including one
with the Vulkan trace disabled, returned with the expected format.

Later HDR-on display gaps still reached 19–26 ms. One 26.2 ms gap had
15.4 ms in render submission in the nearby render schedule. Several
other gaps had 8.5–10.7 ms waits for a swapchain image. The traces establish
that the new timings occur without late pipeline creation. Pre-toggle
cadence varied between runs, and the comparison does not establish a
frame-pacing improvement.

#### Splitting the HDR render submission timing

The CPU diagnostic named `render_submit` includes the camera schedules,
command-buffer completion, Vulkan submission, and presentation. In the
original 15.4 ms sample, a symbolized render-thread stack recorded 1.8 ms
waiting inside Bevy's command-buffer completion. The existing Vulkan trace
recorded no slow queue submit or present call in that interval. The rest of
that original sample could not be assigned to a specific operation.

A disposable release profiler split those phases and measured Wayland
presentation at 2880×1920 and 120 Hz. The 22 usable 2× MSAA captures included
15 HDR-on switches, six Settings closes with HDR already on, and one HDR-off
switch. Two additional captures had no presentation feedback and were
excluded. The 15.4 ms spike did not repeat. During the first 250 ms after
Settings closed, the largest measured render submission phase was 6.6 ms,
and Vulkan queue submission and presentation calls stayed below 0.60 ms and
0.28 ms respectively. Seven HDR-on replays kept their longest post-return
display gap below 8.5 ms. All five comparisons with the prior release
binary, including one without the native profiler, held that cadence after
the return as well.

One HDR-on run had a 28.5 ms displayed gap while the 2D cover was visible.
The worker spent 52.6 ms obtaining a 256 MiB Vulkan memory block. Bevy's
mesh-buffer cleanup and texture staging upload each waited over 51 ms on
the device allocator before window preparation. The renderer still
submitted a frame quickly once those systems completed.

Six more fresh-cache replays varied MSAA at the same resolution. All three
with MSAA off reused pooled memory for roughly 86.6 MiB of HDR targets.
All three with 2× MSAA needed roughly 171.4 MiB of targets and requested a
new 256 MiB block, taking 8.3–12.5 ms inside Vulkan. This confirms the
allocation difference without establishing a consistent frame-pacing
improvement across the small sample. The settings and profiling changes
used for these replays were temporary.

#### Smaller Vulkan allocator blocks for the 2D HDR handoff

One release executable compared wgpu's default allocator policy with its
`MemoryUsage` hint at 2880×1920, 120 Hz, and 2× MSAA. Both variants used
the same experimental 2D handoff and HDR textures. Each variant ran seven
HDR-on replays, with fresh and reused shader caches, and one HDR-off
replay. Three runs per variant continued from Settings through a Freeplay
race. The main findings were:

| Measurement | Default allocator | Smaller Vulkan blocks |
| --- | ---: | ---: |
| Worker allocations for HDR on | One 256 MiB block | Two 64 MiB blocks and one 84.8 MiB allocation |
| Longest individual worker allocation across HDR-on replays | 8.6–11.5 ms per run | 3.0–6.2 ms per run |
| Longest overlapping render-side allocator wait | 7.0–9.8 ms per run | Up to 4.3 ms per run |
| Startup to first displayed frame, median | 351 ms | 343 ms |
| Start Race to countdown | 1,244–1,256 ms | 1,243–1,251 ms |

Neither HDR-off run needed a new memory block. Display intervals during
HDR-on preparation largely followed the cadence already present in
Settings. Both variants had an 8.34 ms median during the sampled driving
intervals. The sample establishes shorter allocator waits, with variable
display cadence and limited evidence across GPUs.

The Linux 2D handoff now selects the smaller-block hint when both
`NFM_EXPERIMENT_HDR_HANDOFF` and `NFM_EXPERIMENT_HDR_2D` are enabled. The hint
is selected at device creation and applies to the whole device for that
session. The normal renderer uses Bevy's default allocator policy.

#### Tracing fixed-size swapchain image waits to Wayland release points

Fixed-size fullscreen FIFO controls reproduced the long image acquisitions
with only the 2D Settings view drawing and with no HDR change. In one
capture, a 14.53 ms Vulkan acquisition contained 14.41 ms in
`drmSyncobjTimelineWait`. The native probe matched the DRM handles and
timeline points back to Wayland's `set_release_point` requests. All 547
recorded successful waits in two Settings controls and a separate minimal
Bevy cube example resolved to a compositor release point for an image
previously handed to Wayland. The kernel calls used `WAIT_AVAILABLE` to wait
for a fence to become available at that point. Separate runs of the
minimal example also recorded image acquisitions over 50 ms with no
Settings UI, HDR change, or resize.

At a fixed 2560×1600 window size, the FIFO controls still typically spent
around 4.7–4.9 ms acquiring a swapchain image. One 47.24 ms FIFO acquire
included 47.16 ms in the release-timeline wait. The two detailed Mailbox
traces at the same size had maxima of 0.15 and 0.17 ms in acquisition.
Mailbox did not eliminate all displayed gaps. The comparison identifies
the image-release wait and shows that the game's presentation mode
influences it. It does not identify why the compositor, driver, or
display took longer to make a particular release point available.
The profiling changes were temporary.

#### Fixed 120 Hz and adaptive refresh comparison

The same release executable ran ten fullscreen FIFO replays with a warm
shader cache, the 2D Settings view open, and no HDR change. The single
2880×1920 panel alternated between fixed 120 Hz and its adaptive 120 Hz
mode. There were four fixed and six adaptive captures. Each capture held
8.33–8.34 ms during the measured Settings interval, with the refresh
counter advancing by one between frames. Median acquire time was
approximately 5 ms in each mode. The original adaptive refresh mode was
restored and verified.

Wayland reported hardware-synchronized presentation without its zero-copy
flag in all ten captures. In the earlier fullscreen Settings captures,
Wayland reported zero-copy presentation. Of 1,753 adjacent presented
intervals in those archived runs, 442 lasted 16.1–17.5 ms and 930 lasted
8.2–8.5 ms. The earlier 16–17 ms traces also typically advanced the
display counter by one per frame, which fits slower adaptive refreshes.
The mode comparison measures the composited path. It leaves the earlier
slow cadence open because neither side reproduced zero-copy presentation.
Two additional cube replays in adaptive mode also used the composited
path and had an 8.33 ms median, with isolated gaps still present.

#### Zero-copy presentation at 100% scale

At native resolution and 100% scale, the fullscreen 2D Settings control
used zero-copy presentation with both fixed and adaptive refresh. The two
fixed 120 Hz runs held 8.33–8.34 ms between frames. Both adaptive FIFO
runs settled at 16.8–16.9 ms, with median swapchain acquires around 13.5 ms.
Two more captures with the panel's native SDR color mode at 200% scale
showed the same difference. Another control changed from composited to
zero-copy midway through Settings at 200% scale. Its intervals changed
from 8.33 ms to about 17 ms when that happened. These controls used the
same renderer and did not toggle HDR. The earlier comparison had sampled
the composited path.

A standalone Vulkan program using only a clear operation and Wayland
reproduced occasional 40–52 ms presentation gaps with zero-copy. It
otherwise held a median of about 8.34 ms with FIFO and Mailbox at both
refresh settings. The 16–17 ms sustained cadence therefore depends on
more than enabling adaptive refresh and zero-copy alone. Four follow-up
FIFO captures added either 2.5 or 4 ms of CPU delay between acquiring and
submitting each frame, under both fixed and adaptive refresh. All four
retained the 8.33–8.34 ms median.

Six game replays at 100% scale with adaptive refresh switched HDR and
continued into Freeplay. Two FIFO runs settled near 16.6–16.7 ms in
Settings and through the switch. The third held an 8.34 ms median with
one 41.7 ms gap around the switch. All three fullscreen Mailbox runs
held 8.34 ms through Settings, the HDR switch, and the first measured
second of driving. Start Race to countdown was 1.24–1.26 seconds with
either mode. The fullscreen Mailbox replays used a temporary Vulkan
override. They made about 4.5–4.9 presentation requests per displayed
frame in Settings and 1.3–1.5 during the sampled racing interval.

Linux fullscreen Mailbox is available through
`NFM_EXPERIMENT_FULLSCREEN_MAILBOX=1`. It remains opt-in given the extra
work in Settings and the isolated presentation gaps seen in some other
captures. Bevy selects FIFO if the surface does not support Mailbox.

Four follow-up fullscreen FIFO replays ran with the panel set to fixed
120 Hz at 100% scale. Settings held 8.34 ms in all four. The game completed
HDR on and off with fresh and reused caches, then reached the race
countdown 1.24 seconds after Start Race in each run. The measured driving
interval held 8.34 ms in three runs. The fourth had an isolated 50 ms gap
with a 54 ms swapchain acquire at the recurring compositor hitch phase.

The HDR transition interval still had occasional 16.67 ms gaps. Two
additional controls showed the same pattern without changing HDR. Both
held 8.34 ms in Settings, then missed one refresh roughly every 25 ms
for the first 100 ms after returning to the 3D menu. This reproduces the
short post-return issue independently of the HDR allocation. The panel
mode was verified before and after the four HDR replays.

#### Frame completion when returning to the 3D menu

Six release controls closed Settings without changing HDR at fixed 120 Hz
and 100% scale. They covered both Settings camera paths, HDR and SDR, and
HDR with MSAA off. All six fullscreen FIFO replays used zero-copy
presentation. Each missed three refreshes in the first 100 ms after
Settings closed and 23 in the first 600 ms. The same uneven cadence was
already visible in the 3D menu before opening Settings. The typical
post-return pattern was alternating 8.33 and 16.67 ms display intervals.

A disposable Vulkan probe observed completion on the game's GPU queue and
matched frame submissions to Wayland presentation feedback. FIFO allowed
an independent check against the image index and Wayland buffer ID.
In the HDR control with MSAA off, the missed-refresh frames in the first
100 ms were committed to Wayland before the skipped refresh, and graphics
queue completion was observed about 7 ms before that refresh. The
matching HDR 2× MSAA examples usually completed about 4 ms before it.
Lowering the measured time to GPU completion to about 6.5 ms by disabling
MSAA preserved the same pattern. The observed delay came after the game
submitted the frame. Availability of the fence to the compositor and its
presentation scheduling remain open.

Three fullscreen Mailbox comparisons at the same resolution and refresh
rate missed zero or one refresh in the first 100 ms and five to ten in
600 ms. Two FIFO controls in a near-native, composited 2880×1853 window
held 120 Hz through the first 100 ms without MSAA. One had an isolated
long gap later in the sample. These comparisons associate the repeatable
cadence with the fullscreen presentation path on this setup. The
composited window also had a slightly smaller render area.

#### Native resolution, HDR, and 4× MSAA at 120 Hz

Five release replays used the native 2880×1920 panel at fixed 120 Hz and
100% scale. The quality fixture checked the camera format, sample count,
and physical size in the menu and at race countdown. The flow went
through the 3D menu, Settings, and a seven-car Freeplay race, including
eight seconds after driving began. GPU timestamps bracketed the frame's
render graph command buffers, separately from Wayland presentation. One
4× replay disabled those timestamp queries as a control.

| Fullscreen setting | 3D menu displayed FPS | Driving displayed FPS | 3D menu GPU p95 | Driving GPU p95 |
| --- | ---: | ---: | ---: | ---: |
| HDR, 4× MSAA, FIFO | 71.0 | 81.8 | 11.90 ms | 11.53 ms |
| HDR, 4× MSAA, Mailbox | 96.8 | 113.6 | 11.01 ms | 9.20 ms |
| HDR, 4× MSAA, Mailbox, GPU queries off | 92.8 | 110.2 | — | — |
| HDR, 2× MSAA, FIFO comparison | 80.0 | 80.7 | 8.87 ms | 8.97 ms |

The 120 Hz budget is 8.33 ms. In the 4× Mailbox replay, 59 of 126 sampled
menu frames and 192 of 759 sampled driving frames exceeded that budget on
the GPU. The 2D Settings view used about 1.8 ms of GPU time. An additional
4× FIFO replay switched from SDR to HDR in Settings and again exceeded
the budget during launch, countdown, and driving once HDR was active.
Native-resolution HDR with 4× MSAA does not sustain a game-side 120 Hz
budget on the tested Radeon 780M. These samples identify a rendering
cost independent of the previously traced presentation waits. The
temporary quality driver and GPU timestamp hooks were removed.

#### Resolve the 3D scene after transparency

The separate Bevy main passes resolved the native-size MSAA color target
after opaque geometry and again after transparent draws. The game now
draws sorted transparency in the same multisampled pass, after the
existing ground, relief, opaque, and alpha-mask phases. Transmission
and atmosphere still run between the passes when active. Bevy still
handles order-independent transparency in its own pass.

Two release replays per variant used 2880×1920, HDR, 4× MSAA, fullscreen
Mailbox, and the same seven-car race. The two runs are listed in capture
order. The first three completed their game replays with Wayland
discarding all presentation feedback.

| Main pass configuration | 3D menu GPU p95 | Driving GPU p95 |
| --- | ---: | ---: |
| Separate passes | 12.06 / 8.09 ms | 8.94 / 8.58 ms |
| Combined pass | 9.43 / 9.24 ms | 6.88 / 6.67 ms |
| Combined pass and discarded MSAA color store | 9.16 / 9.39 ms | 6.76 / 9.61 ms |

Combining the passes removed about 2 ms of driving GPU time at p95.
In the two replays that had full presentation feedback, driving increased
from 114.8 to 118.4 displayed fps. The combined replay still had one
sample above 8.33 ms out of 980 driving frames and two above budget out
of 333 countdown frames. Menu results varied across runs and still
exceeded budget. The combined pass retains the MSAA color store.

Two further alternating pairs recorded Wayland feedback and GPU clocks.
The combined pass brought menu GPU p95 from 8.33–8.41 ms to 6.98–7.40 ms
and driving GPU p95 from 8.74–9.62 ms to 6.99–7.04 ms. The corresponding
driving rates were 108.0 displayed fps with separate passes and
117.3–117.6 with the combined pass. With the combined pass, 1 of 382
menu samples, 0 of 710 countdown samples, and 4 of 1,957 driving
samples went over 8.33 ms. Median driving core clocks were between
2.13 and 2.23 GHz across these runs. Median driving GPU utilization
fell from 98–99% to 91–93%.

The same replays reopened the HDR scene from Settings without changing
its format. The combined pass kept all 27 sampled frames in that return
window under budget. In the two menu-to-race descents, the GPU had zero
samples over budget with the combined pass and 175 with separate passes.

Two more replays switched from SDR to HDR and immediately closed
Settings. The 2D cover's maximum GPU time was 2.27 ms in FIFO and 1.15 ms
in Mailbox. After the cover, the Mailbox replay had zero GPU overruns
through the return to menu, the descent, and driving, with one overrun
during countdown. One launch frame also recorded a 17.81 ms render
submit span. Matching that sample to the Vulkan trace found 14.63 ms
inside `vkQueuePresentKHR` after the GPU queue submissions. The FIFO
replay reached 8.58 ms GPU p95 after closing and
9.96 ms while driving. These two runs completed without Wayland
presentation feedback, so they measured game-side timings only.

The ground phase was the largest named GPU span in the remaining
steady-state overruns. It also reached 5.07 ms during one menu-to-race
descent. That span includes the decorative ground, road artwork, and
backdrop geometry. Per-group GPU timings would distinguish the draws.

#### Headroom and ground work at native resolution

The display refresh interval remains 8.33 ms at 120 Hz. A working GPU
target of roughly 7 ms leaves about 1.3 ms for variation and delivery.
The game's measured budget is diagnostic. It does not control pacing.

Six release replays kept 2880×1920 and 4× MSAA, with HDR active by race
launch. Five timed the render graph and split the existing ground draws
in place by their layer order. The sixth disabled GPU queries and the
native tracer as a control.

| Interval | Fullscreen Mailbox GPU p95 | Fullscreen FIFO GPU p95 |
| --- | ---: | ---: |
| Opening 3D menu, already in HDR | 9.46–9.74 ms | 9.73 ms |
| After Settings closed in HDR | 6.88–7.63 ms | 9.92–9.95 ms |
| Menu-to-race descent | 7.21–8.00 ms | 10.18–10.22 ms |
| Driving | 6.84–7.24 ms | 9.70–10.11 ms |

In the two Mailbox opening HDR menus, the decorative ground field took
1.88–1.96 ms at median. Road paint and rough relief together took about
0.10 ms. The tonemapping and final output medians totalled 2.04–2.12 ms.
The decorative field remained significant during the descent. In
driving, the field took 0.33–0.68 ms and layer-zero draws, which include
backdrops and some road geometry, took 0.74–0.87 ms. None of the 2,772
sampled Mailbox driving frames exceeded the GPU's 8.33 ms budget.
Two of those runs recorded 117.9 and 118.9 displayed fps while driving.

The slower opening menus coincided with lower GPU memory clocks.
Both FIFO replays stayed at the reported 1600 MHz during the HDR return
and driving, while the Mailbox replays spent nearly all of those
intervals at 2800 MHz. This establishes an association under the tested
conditions. The replays used automatic clocks and did not isolate the
reason for the clock changes.

The 14.63 ms present call from the earlier launch did not recur. Across
five native traces, the longest present call between Start Race and
countdown was 0.57 ms. Two Mailbox replays observed 11.99 and 13.37 ms
render-graph submit spans at countdown while native queue submission and
present calls were short. The replay with GPU queries and the native
tracer disabled had no over-budget render-submit span between closing
Settings and the end of driving. The temporary replay and timing hooks
were removed.

#### Frame-by-frame reporting

The CPU report now joins main-world and render-world records by frame
ID. It reports preparation through queue submission, surface preparation,
and time after the render graph independently. GPU summaries use render
graph timestamps, count samples above both thresholds, and show the
largest pass spans from the same sample as the maximum. The decorative
ground field has its own pass timing.

Five release replays verified the reports at 2880×1920 and 4× MSAA.
The native trace matched 51–56 ms of surface preparation to waits in
`vkAcquireNextImageKHR`. One 54.53 ms surface stall also reproduced with
GPU queries and native tracing disabled, with 3.24 ms of render readiness
in that frame. The largest present call during race launch was 0.49 ms.

Opening Settings with HDR already active had a 21.26 ms readiness
spike in FIFO and a 26.42 ms spike in Mailbox. The native stacks
identified two 64 MiB Vulkan allocations while Bevy prepared the 2D
cover's view and depth textures. In a separate SDR-to-HDR switch, a
169.45 MiB worker allocation took 21.61 ms while the render thread spent
24.25 ms parked. The frame's readiness was 28.98 ms, with zero pending
pipelines. The CPU-only control also captured a separate 16.63 ms
readiness outlier late in driving. Its specific operation is still open.

The two already-HDR runs again showed different GPU throughput. The
FIFO reporting windows sustained 9.29–9.56 ms GPU p95 during driving.
Mailbox reported 7.40–7.75 ms in the windows ending during driving, with
zero samples above 8.33 ms in those windows. The decorative field took
2.02 ms in a slow opening menu sample, and the layer-zero ground and
backdrop group reached 2.86 ms in a slow countdown sample.

#### SDR-to-HDR handoff with reserved color textures

A disposable release control reserved the HDR scene textures after the
first SDR render submission and before opening Settings. It used the
same single-scene handoff and entered a race after the toggle. All nine
replays used 2880×1920 and 4× MSAA with fullscreen Mailbox. They compared
the existing worker allocation with the reservation, including fresh
shader caches and a control with GPU queries and native tracing disabled.

| Shader cache | Time from toggle to HDR targets installed | Time from Back to Settings closed |
| --- | ---: | ---: |
| Warm, allocation on demand | 18.40–25.80 ms | 261.58–298.41 ms |
| Warm, reserved textures | 5.92–8.05 ms | 234.66–251.22 ms |
| Fresh, allocation on demand | 16.86 ms | 465.26 ms |
| Fresh, reserved textures | 7.97 ms | 421.30 ms |

In each traced reservation replay, all three HDR textures already
existed at the toggle. The native trace saw no device-memory allocation
between the toggle and closing Settings. The GPU reporting windows
covering the toggle and first 250 ms back in the menu peaked at
7.21–7.89 ms with the reservation. Some runs lacked Bevy monitor
metadata and used the 16.67 ms threshold for individual CPU logs.
Both runs with presentation feedback enabled received only discarded
feedback. These runs establish the allocation and sampled GPU timings.
Per-frame CPU readiness at 8.33 ms and displayed cadence remain open.

Both routes still created 18 graphics pipelines during the handoff.
The longest native creation call in the fresh-cache reservation run
took 71.58 ms, while the sampled GPU frame durations stayed within
the 8.33 ms interval. Pipeline preparation still delayed the reveal.
The reservation itself took 10.86–21.17 ms near startup and held
approximately 253 MiB of HDR color textures while the SDR scene was
active. The temporary reservation and replay code were removed.

#### Reserving HDR textures before the first submission

Seven release replays used fullscreen Mailbox at 2880×1920, 120 Hz,
and 4× MSAA. The profiling threshold was fixed at 8.33 ms. The
reservation ran before the first native present call. Display cadence
was checked with Wayland presentation feedback.

Both warm single-switch reservation runs stayed within the sampled
CPU and GPU budgets from the toggle through the first 250 ms back in
the menu. Both delivered every refresh in that window. One baseline
had a 12.15 ms readiness frame during the switch and missed one refresh.
The other baseline kept its cadence. In the fresh-shader-cache
reservation run the 410 ms cover delivered every refresh. A frame after
the return reached 8.68 ms of CPU readiness.

The round-trip reservation reused the outgoing targets on each swap.
The SDR return took 14.87 ms, and the next HDR switch took 16.50 ms.
The trace showed zero device allocations during those two switches.
The on-demand comparison allocated again and took 21.95 and 33.65 ms
respectively. Both round-trip runs returned the selected format.
The reservation round trip missed refreshes just after its first reveal,
with no sampled CPU or GPU overrun in those gaps.

The reservation took 8.11–11.27 ms before the first present call.
The two warm pairs reached first presentation in 338–439 ms on demand
and 360–369 ms with reservation. This sample leaves the net startup
effect unresolved. Before opening Settings, the two warm pairs'
median resident graphics memory in GTT increased by about 235–244 MiB.
The first Settings open still had a 10.79–15.50 ms readiness spike
in the reservation runs while the cover's color targets were prepared.
The temporary reservation, replay, and fixed-threshold hooks were removed.

#### Warming the Settings cover before the first submission

Nine release replays compared first-time Settings opens at 2880×1920
with 4× MSAA and fixed 120 Hz. Two runs per variant started in HDR.
The variants used on-demand preparation, startup texture reservation,
or startup reservation plus Bevy's UI and output pipeline preparation.
Three further runs started in SDR and used the previously tested HDR
scene reservation to exercise the actual switch.

| Preparation for a first open from HDR | Render overruns in the first 250 ms | Main-world overruns |
| --- | --- | --- |
| On demand | 11.83 and 18.61 ms | 9.37 and 8.55 ms |
| Textures only | 8.47 and 12.39 ms in one run, 14.85 ms in the other | 9.89 ms in one run |
| Textures and pipelines | None in either run | 8.73 and 8.65 ms |

The warmed runs created no cover textures on opening. Preparing the
two pipeline variants early reduced the number of new native pipeline
calls at open from four to two in the HDR comparisons. The two
remaining main-world overruns each spent about 5.9 ms in PostUpdate.
The trace did not resolve individual systems within that interval.
Wayland gave no presentation feedback for the warmed HDR-menu trials.

The warm and fresh-cache SDR-to-HDR replays with both preparations
displayed every refresh in the first 250 ms of Settings and during
the HDR cover. Neither interval recorded a CPU or GPU budget overrun.
The warm replay also kept cadence through the first 250 ms after the
reveal. The fresh-cache replay missed refreshes there and recorded
10.12 ms in surface preparation, with no sampled CPU readiness or
GPU overrun. The SDR texture-only comparison still recorded a
9.21 ms preparation frame at open.

Texture and pipeline preparation took 4.67–6.44 ms before the first
present call in the warmed runs and 26.94 ms in the fresh-cache
control. In the HDR comparison, the median total resident graphics
memory rose by about 64 MiB while the unused cover textures were
held. The temporary warmup and replay code were removed.

#### Text preparation on the first Settings frame

Six release replays at native 2880×1920, 100% scaling, fixed 120 Hz
and 4× MSAA used the experimental Mailbox handoff and prewarmed cover
from the previous test. Two opened Settings from HDR without toggling.
Four opened from SDR and switched to HDR with the alternate scene targets
reserved at startup. Two of those four started with a fresh shader cache.

All six displayed every refresh in the first 250 ms after opening Settings.
The opening frame took 4.23–7.86 ms on the app thread, including 2.56–5.30 ms
in PostUpdate. The earlier 8.65–8.73 ms app overrun did not recur. Timers
bracketing Bevy's scheduled work showed the larger opening-frame increase
around text preparation.

| PostUpdate work | First Settings frame | Following frame |
| --- | ---: | ---: |
| Camera update | 0.37–0.88 ms | 0.32–0.81 ms |
| Text measurement | 0.41–0.87 ms | 0.17–0.29 ms |
| UI layout | 0.38–0.60 ms | 0.21–0.40 ms |
| Text layout and glyph preparation after UI layout | 0.60–1.61 ms | 0.09–0.17 ms |

These are elapsed scheduler spans. They can include scheduling waits
and overlap other systems, so they do not sum to PostUpdate. The menu
creates the Settings controls and their text when its view changes.
The next comparison is to prepare and retain those controls and their
text metrics before opening Settings, then check whether that reduces
the first-open cost.

The loading cover stayed up for 232–245 ms with a warm shader cache and
386–415 ms with a fresh cache. No app, render readiness, or GPU sample
exceeded 8.33 ms between the toggle and returning to the menu in any
switch. Fresh-cache pipeline creation calls took up to 74.65 ms while
the cover continued drawing. One fresh-cache run showed a 16.67 ms
presentation interval during the cover without a measured budget overrun.

In the first 250 ms back in the 3D menu after a switch, one warm run
showed a 16.66 ms presentation interval without a measured overrun.
One fresh-cache run displayed every refresh and reported one 8.39 ms
GPU sample. The other two switches showed neither. The previous
10.12 ms surface-preparation spike did not recur. Its native trace
shows 9.89 ms in swapchain image acquisition. In the HDR-start
comparisons, one run returned to the menu with four 8.46–8.57 ms GPU
samples while still presenting every refresh. The return to 3D still
has little GPU margin.

The replay and timing probes were removed after the measurements.

#### Prebuilding the Settings controls

Four matched release pairs ran at 2880×1920, 100% scale, 120 Hz and 4×
MSAA with the same experimental Mailbox handoff and cover preparation.
One release binary either built Settings controls on demand or created
them at startup in a hidden UI tree. The prebuilt tree participated in
Bevy's layout and text preparation. Its widgets joined input navigation
when Settings opened, and the tree retained the current labels on close.

| Replay | First open on demand | First open with prebuilt controls |
| --- | ---: | ---: |
| HDR menu, warm A | 11.68 ms | 6.63 ms |
| HDR menu, warm B | 8.72 ms | 7.46 ms |
| SDR menu, warm, followed by three HDR changes | 6.17 ms | 4.27 ms |
| SDR menu, fresh shader cache, followed by SDR-to-HDR | 5.86 ms | 5.31 ms |

First-open app time dropped by 0.56–5.05 ms. Both HDR-menu misses of
the 8.33 ms CPU budget cleared. The scheduled span around final text
preparation fell from 1.05–3.13 ms to 0.21–0.33 ms, and UI layout
fell from 0.56–1.04 ms to 0.27–0.38 ms. Text measurement varied
more and was slightly higher in one pair. On the two warm reopens,
the existing path took 5.37 and 4.01 ms and the retained controls
took 5.57 and 2.81 ms. The replay activated the reused controls and
verified the resulting HDR, SDR, and HDR camera configurations.

Launch to the first present request varied from 349–409 ms on demand
and 320–410 ms with prebuilt controls. The main schedule before the
first request took 29.60–32.81 ms and 30.53–32.57 ms, respectively.
This sample did not show a consistent startup cost. Only the first
on-demand run received display timestamps. That run presented one
16.67 ms interval on opening Settings. One prebuilt run spent
44.02 ms acquiring a swapchain image, and all four prebuilt opens
stayed within the measured app, render-readiness, and GPU budgets.

Both variants stayed within those budgets while the HDR cover was up
on the first switch. Returning to the 3D scene still reached about
9 ms of render readiness in both fresh-cache runs. The prebuilt
fresh-cache run also recorded GPU samples of 8.77 and 9.29 ms.
The temporary replay and prebuilt controls were removed. The result
supports preparing the Settings text and controls without changing
the 3D scene, with separate work needed to improve the return to it.

#### Persistent Settings controls and the 3D return

Settings keeps its controls in a hidden tree built at startup. Bevy can
prepare their layout and text before the panel opens. The controls join
button, tab, and controller navigation only while the panel is active.
The regression covers focus, input sent to hidden controls, and updating
the HDR label on the same entity across changes.

Eleven release replays used 2880×1920, 100% scale, fixed 120 Hz and
4× MSAA. One kept the default settings path and FIFO. The experimental
Mailbox replays warmed the cover and reserved the alternate HDR scene
targets at startup. One Mailbox run omitted GPU queries, native tracing,
and presentation feedback. One replay switched to HDR, SDR, then HDR
again, and the others continued into the race. The first Settings frame
took 2.94–4.90 ms on the app thread. Four replays with presentation
feedback showed every refresh in the first 250 ms of opening Settings.
Their first displayed frame arrived 389–433 ms after launch. These
startup measurements include the experimental render warmup and say
nothing about the isolated cost of the controls.

The experimental cover stayed within the measured game budgets while
HDR was being applied. The four replays with feedback spent about
245–247 ms on the cover with a warm shader cache and 366–399 ms
with a fresh cache. One fresh-cache run missed one displayed refresh
during the cover without a recorded CPU or GPU budget overrun.
The default replay reached 10.53 ms of render readiness during its
switch. Its surface wait was recorded separately.

The expanded trace measured the first 36 frames after the 3D camera
resumed output and matched 112 GPU readbacks to 144 CPU records by
frame ID. In all four expanded runs, render readiness stayed below
8.33 ms over those 36 frames, with per-run maxima of 6.46–7.20 ms.
Main-thread maxima were 5.25–5.58 ms and extraction took at most
1.07 ms. No pipeline was pending in the tagged frames. One warm
run had an 8.64 ms first 3D GPU frame. Its largest named pass was
the decorative ground field at 2.31 ms, followed by tonemapping at
0.87 ms and final output at 0.78 ms. Another tagged sample in that
run was 8.35 ms, and the other three runs' tagged GPU maxima were
6.91–7.55 ms. One fresh-cache run spent 11.42 ms acquiring a
swapchain image shortly after the return. Its tagged CPU readiness
was 3.32 ms.

The shorter traces saw intermittent readiness overruns as early as
two frames after the return. On one such frame the render graph's
submission span was 6.63 ms and the corresponding native Vulkan
queue calls totaled about 0.51 ms. This leaves work or waiting around
the queue calls to resolve. The expanded run without GPU queries or
native tracing had no game CPU overrun measured from the toggle to
the next menu action. It still reached 9.11 ms in race-start
readiness and 12.31 ms during the countdown. Across the detailed
runs, the race descent, countdown, and driving also had measured
CPU or GPU overruns, so the full flow is still above the 120 Hz
budget in some frames.

The startup render reservations, replay and detailed trace were
temporary. The persistent Settings controls are part of the game.

#### Race handoff timing and the decorative ground skirts

Seven release replays used the experimental HDR cover and Mailbox at
2880×1920, fixed 120 Hz, 100% scale and 4× MSAA. The diagnostic recorded
the phase after the main schedule and joined it to the corresponding
render frame ID. This distinguished a frame drawn while loading from
the main-thread countdown marker, which can appear before the render
thread finishes that loading frame.

Two replays disabled GPU queries, Wayland logging, and native tracing.
With warm shaders, render readiness peaked at 7.21 ms during the
descent and 7.78 ms during countdown. With a fresh shader cache, it
reached 8.46 ms once during descent, and peaked at 7.12 ms during
countdown. Loading frames in those two runs took at most 5.74 ms on
the render thread. Both had an 8.78 ms main-thread outlier near launch
or loading. The warm run also recorded a 13.45 ms driving frame with
9.42 ms in the render graph submission span. These replays did not
isolate recurring startup work that could be moved into the loader.

One fully traced handoff took 24.42 ms of render readiness. The largest
interval was after render resource preparation and before submission.
The native stack identified a 17.20 ms futex wait in Bevy's multithreaded
render-graph scheduler. Vulkan queue calls for that frame took about
0.74 ms in total, and the frame had zero pending pipelines. The next
main frame took 25.01 ms. This is an observed scheduler wait. The
trace cannot identify the task that delayed the wakeup.

| Decorative ground draw | Median ground GPU | Median complete GPU frame |
| --- | ---: | ---: |
| Shared textured draw, two runs | 0.98–0.99 ms | 6.56–6.57 ms |
| Textured field and solid-color skirts, two runs | 0.98–0.99 ms | 6.54–6.57 ms |
| Skirts omitted for diagnosis, one run | 0.43 ms | 5.99 ms |

These samples came from the HDR menu after closing Settings. The split
used the original skirt geometry and corner texel color with the same
lighting and depth state. The extra draw and removal of texture sampling
did not reliably change GPU cost. Omitting the skirts saved about
0.55 ms in the ground span and changed what the player sees. All five
menu captures reported 2800 MHz GPU memory and a median 2224 MHz GPU
core clock around this comparison. The original ground path was
restored after the probes.

#### Top-level render graph executor

Nine release replays repeated the same native 120 Hz launch flow.
The experiment selected Bevy's single-threaded executor only for
the top-level RenderGraph schedule. It left resource preparation,
the camera schedules and command-buffer finalization as separate
operations. The base and single-threaded runs used the original
ground draw. One fresh-cache run lost focus and ran its app loop
at about 60 Hz. It was repeated for the comparison below.

| CPU-only replay | Descent and handoff, maximum readiness | Countdown, maximum readiness |
| --- | ---: | ---: |
| Default executor, warm | 8.55 ms | 21.30 ms |
| Single-threaded graph, warm | 7.81 ms | 7.53 ms |
| Default executor, fresh | 9.42 ms | 7.22 ms |
| Single-threaded graph, fresh repeat | 27.09 ms | 8.97 ms |

The warm default countdown outlier included 15.66 ms in the graph
submission span. The warm single-threaded run stayed within the
render budget from Start Race to the end of the driving interval,
with one 8.63 ms main-thread frame near countdown. The fresh
single-threaded handoff included 22.62 ms in render resource
preparation, before the graph ran. The next frame took 25.44 ms
on the app thread, including 21.26 ms in Update. Two other
single-threaded traces also reached roughly 25 ms on that app frame.
The traced default run had the same handoff pattern with a 23.19 ms
app frame. This places a recurring spike across the boundary
between the handoff frame and the first loading update. The
specific system or wait in these schedules still needs isolation.

Two additional CPU-only runs explicitly finalized pending command
buffers just before the normal submit system and timed that
operation separately. During countdown, the median was 0.47 ms on
each executor and the observed maxima were about 1.1 ms. The large
submission outlier did not recur in these two runs. The two runs
with native and GPU tracing had no display timestamps. They
completed the launch and driving replay and captured separate
render readiness, GPU and surface budgets.

The executor change did not consistently improve the full launch
flow. The temporary executor switch, replay, and profiling hooks
were removed.

#### System timings around the first loading update

Six release replays at native 2880×1920, fixed 120 Hz, 100% scale
and 4× MSAA timed the race setup, car installation, loading UI,
and subdivisions of render preparation. Three omitted GPU queries
and Vulkan tracing. All used the experimental HDR handoff and drove
after countdown. The handoff and next two loading frames took at
most 7.87 ms in render readiness. The first loading Update took
0.53–1.02 ms, and the largest render preparation on the handoff
and two loading frames was 2.25 ms. The earlier 23–25 ms Update
and 19–23 ms render preparation did not recur in these six runs.
The three runs with presentation feedback still showed missed
refreshes. The larger launch gaps accompanied surface waits.

Two replays with the previous release binary controlled for the
different timing instrumentation. The CPU-only warm run hit
15.51 ms of readiness in its first loading frame. The interval
covering asset preparation, mesh preparation, view creation and
specialization took 13.20 ms, with zero pending pipelines. The
following app frame took 14.06 ms, including 12.41 ms in PostUpdate
and 0.52 ms in Update. The traced fresh-cache control's handoff and
loading frames stayed under budget. The new outlier has a different
shape from the earlier Update and render preparation pair, so a
single synchronous startup operation is still unconfirmed.

#### Retaining the menu car assets through race handoff

Six release replays compared keeping the menu's preloaded car handles
through the race with dropping them at handoff. The three matched pairs
included warm and fresh-cache CPU-only replays and a pair with native
and GPU tracing. The standard graphics settings were held at native
2880×1920, 120 Hz and 4× MSAA. All used the experimental HDR cover and
then ran from Start Race through driving.

The baseline native trace recorded 12.21 ms of readiness in the first
loading frame, including 9.37 ms in render preparation. Symbolizing
the corresponding native stack identified a 7.97 ms parked wait in
Bevy's outer render scheduler. The bracket around asset, mesh and view
preparation in that frame was 0.57 ms. There were zero pending pipelines.
In the native trace that retained the menu handles, a different handoff
frame took 17.96 ms of readiness and spent 12.20 ms parked inside
`PendingCommandBuffers::finish`. Its Vulkan queue calls totaled about
0.60 ms. A warm CPU-only retention trial also reached 13.21 ms during
descent. Keeping the catalogue did not consistently improve the flow,
so the original lifetime was restored.

The first visible countdown frame had 1.94–2.96 ms around Bevy's final
text preparation across the six samples. One of the six first
countdown frames took 8.36 ms on the app thread. The same text spans
were generally around 0.05–0.12 ms in the preceding loading frames.
The text cost was present with either car asset lifetime.

#### Prebuilt countdown cue comparison

Two release pairs compared the existing countdown with four hidden
text nodes for the fixed 3, 2, 1 and GO! cues. The prototype selected
the active node through visibility and retained a dynamic text node
for network status. Six focused tests passed, including the race
loading gate, the countdown's sound cues and timing, and the
prototype's visibility and dynamic status regression.

| First visible countdown | App schedule, existing | App schedule, prebuilt | Final text span, existing | Final text span, prebuilt |
| --- | ---: | ---: | ---: | ---: |
| Warm, CPU-only | 5.80 ms | 5.72 ms | 1.89 ms | 1.95 ms |
| Fresh shader cache, native and GPU trace | 6.81 ms | 5.66 ms | 2.21 ms | 1.77 ms |

The first startup app schedule stayed between 33.25 and 33.72 ms
across all four runs. The fresh-cache pair's first displayed frame
was at 411 ms with the existing path and 462 ms with the prototype.
One pair cannot isolate the cause of that startup difference.
Text preparation still cost about 2 ms in the first countdown frame
with prebuilt cues. One warm prototype run also reached 15.82 ms
of render readiness during the countdown, an independent render
overrun. The prototype was removed because the tested change did
not reliably improve the first cue or the full flow. A future UI
comparison can isolate the other race HUD text appearing alongside
the cue.

#### Finishing the race main pass before command-buffer submission

Seven native release replays ran from launch through the HDR toggle,
Start Race, countdown and driving at 2880×1920, fixed 120 Hz and 4× MSAA.
The prototype finished the fused race main-pass encoder immediately
after recording it and handed Bevy the completed buffer for submission
in the same order. The control kept Bevy's late parallel finalization.
Three matched pairs included warm and fresh-cache CPU-only captures and
a pair with native Vulkan tracing. A seventh replay checked the
prototype with GPU timestamps and presentation feedback.

| Countdown median | Readiness, control | Readiness, prototype | Late finalization, control | Late finalization, prototype | Early main-pass finish |
| --- | ---: | ---: | ---: | ---: | ---: |
| Warm, CPU-only | 4.084 ms | 5.323 ms | 0.321 ms | 0.271 ms | 0.380 ms |
| Fresh cache, CPU-only | 5.273 ms | 5.471 ms | 0.492 ms | 0.294 ms | 0.405 ms |
| Native trace, CPU-only | 5.772 ms | 5.792 ms | 0.762 ms | 0.687 ms | 0.442 ms |

Readiness is CPU render work plus submission time, excluding surface
acquisition and presentation waits. The prototype shortened the late
batch while adding to work before it. It did not improve median countdown
readiness in any pair. The prototype was removed.

In one warm CPU-only control frame during driving, finalization took
2.35 ms elapsed while the caller accumulated 0.37 ms of CPU time.
A warm prototype driving frame took 6.73 ms to finalize, with 5.15 ms
of CPU time on the caller. Work on other threads can account for some
of the difference between elapsed time and caller CPU time.

A traced prototype frame just after GO! took 14.57 ms to reach
submission. The three Vulkan queue calls totaled 0.26 ms, and the 50
Vulkan encoder closes before the first submit used 0.16 ms combined
CPU time. Those calls cover only the driver entry points. The render
thread parked for 4.77 ms in the outer Render scheduler, 2.03 ms in
the view scheduler and 5.65 ms in the root render graph scheduler.
These are observations at nested scheduling levels and coexist with
worker activity and the higher-level readiness and finalization
timers. Finishing one fewer encoder in the late batch still left long
waits before reaching the driver.

#### Outer render and 3D camera scheduler comparison

Eight CPU-only release replays compared four executor configurations
through the HDR toggle, Start Race, countdown and eight seconds of
driving at native 2880×1920, fixed 120 Hz and 4× MSAA. Each configuration
ran once with a warm shader cache and once with a fresh cache. The
experiments switched Bevy's `Render` schedule, the root `RenderGraph`
plus `Core3d` schedules, or all three to single-threaded executors.
The app schedule, asset workers and native command-buffer finalization
kept their existing configuration.

| Executors switched | Readiness overruns, warm / fresh | App overruns, warm / fresh |
| --- | ---: | ---: |
| Default | 0 / 1 | 0 / 2 |
| Root graph and 3D camera | 2 / 7 | 1 / 4 |
| Outer Render | 3 / 48 | 1 / 1 |
| All three | 0 / 4 | 5 / 4 |

The counts cover Start Race through the end of the driving interval,
exclude teardown, and use the 8.33 ms refresh budget. Surface waits
are excluded from readiness. One fresh-cache outer Render run recorded
47 of its 48 readiness overruns during driving. With all three render
schedules switched, the first loading app frame took 26.19 ms warm
and 27.96 ms fresh, including 21.99 and 23.68 ms in Update. No tested
configuration improved the complete flow in both cache conditions.
The default executors were retained.

An extra fresh-cache native trace pair reproduced the first loading
app spike at 19.76 ms with all three schedules switched, including
16.67 ms in Update. The matching default run took 5.92 ms for the
first loading app frame. The traced app frame showed no intercepted
app-thread futex wait of at least 1.5 ms. The trace covers that wait
mechanism, so the source of the Update time remains unresolved.

#### Heap growth when the first race is installed

Eight release replays timed the first loading Update at native
2880×1920, fixed 120 Hz, HDR and 4× MSAA. They compared the default
executors with the earlier single-threaded render schedules, a
single-threaded app Update, and both changes. The app thread read its
own CPU clock on either side of Update. A separate sampler read the
app thread's current syscall about once per millisecond around handoff.

| Executor configuration | Update elapsed, warm / fresh | App-thread CPU, warm / fresh |
| --- | ---: | ---: |
| Default | 0.58 / 1.14 ms | 0.27 / 0.51 ms |
| Single-threaded Render, RenderGraph and Core3d | 22.54 / 22.09 ms | 0.91 / 0.91 ms |
| Single-threaded Update | 15.73 / 1.00 ms | 0.82 / 0.99 ms |
| Both changes | 22.31 / 19.81 ms | 1.09 / 1.07 ms |

In all five slow frames, 15–21 consecutive samples caught the app
thread in the same Linux `brk` call. Each timed race setup or
presentation function took less than 0.10 ms. The whole process
accumulated 31.10 ms of CPU across its threads during the 22.54 ms
Update, including work on the I/O and render threads.

Two extra replays captured the app stack during the wait with
`eu-stack`. Both led from glibc's heap growth through Bevy's initial
sparse storage allocation to the deferred insertion of the `Race`
resource. Increasing glibc's heap growth reserve to 4 MiB still
produced a 19.33 ms warm loading Update in the configuration that
most reliably reproduced the issue. The fresh-cache reserve runs
recorded 0.96 ms with the changed renderer and 1.30 ms with the
default renderer. There is no allocator tuning change.

#### Reserving the Race resource storage during startup

A release prototype used Bevy's typed bundle registration to allocate
the `Race` sparse storage when the app plugin was built, before the
first frame. The race value continued to be published during loading.
The control used the same binary with the registration skipped.
Warm and fresh-cache pairs used the render executor configuration
that most readily reproduced the hitch. A fresh-cache pair also
used the default executors with native presentation feedback.

| First loading Update | Control | Storage reserved |
| --- | ---: | ---: |
| Warm, changed render executors | 19.85 ms | 9.38 ms |
| Fresh cache, changed render executors | 20.11 ms | 20.20 ms |
| Fresh cache, default executors | 1.20 ms | 0.79 ms |

The startup registration itself took about 0.005 ms in the two
CPU-only comparisons. The fresh-cache prototype still showed 19
successive samples in `brk`. An extra fresh-cache stack capture
with the reservation active found the app thread in heap growth
while applying the deferred replacement of `Time<Fixed>`. In
that capture Bevy was expanding the cache for a resource insertion
archetype. The ordinary startup timer already has a fixed-clock
resource. Updating that resource in place can avoid the insertion
path and needs its own comparison. The startup reservation was
removed because it did not reliably reduce frame overruns.

#### Fixed clock reset and 120 Hz headroom

The in-place clock prototype assigned a newly constructed `Time<Fixed>`
to the existing resource at the same point in deferred execution. It
preserved the configured timestep and reset the elapsed time and
overstep. The fallback inserted the resource when the world lacked it.

Eight release replays at native 2880×1920 toggled HDR on with 4× MSAA
and continued through eight seconds of driving. The stress pairs used
the diagnostic single-threaded render configuration and reserved
the `Race` sparse storage to reproduce the clock-related hitch. The
default pairs used the normal renderer and presentation settings.
Both paths came from the same binary.

| First loading frame | Update, reinsert / in place | App frame, reinsert / in place |
| --- | ---: | ---: |
| Warm, stress | 16.27 / 1.42 ms | 19.08 / 27.19 ms |
| Fresh cache, stress | 24.14 / 22.01 ms | 27.63 / 26.06 ms |
| Warm, default | 0.45 / 0.46 ms | 2.29 / 2.32 ms |
| Fresh cache, default | 0.38 / 0.50 ms | 2.09 / 2.48 ms |

In the warm in-place replay, the app thread was sampled in `brk`
for about 20 ms before Update. In the fresh in-place replay, the
same call was sampled 20 times during Update. That run lost focus
later during driving, after the measured loading update. The
prototype did not consistently improve the full loading frame and
was removed.

At fixed 120 Hz, 8.33 ms is the refresh period and 7.00 ms is the
working target, leaving about 1.33 ms of headroom. The replay report counted
both thresholds for app execution, render readiness and GPU
timestamps. A warm default control had 77 GPU samples above 7.00 ms
from the ready menu through Settings, including nine above 8.33 ms.
Across the four default runs, 354–370 GPU samples exceeded 8.33 ms
during countdown and driving. That GPU span is tracked separately
from CPU surface acquisition. Wayland did not provide presentation
timestamps for these runs, so the comparison establishes CPU and
GPU timings.

Two additional fresh-cache stress replays repeated the in-place path.
One stack capture landed after the syscall had returned. The faster
capture traced `brk` to sparse storage allocation while Bevy applied
the deferred insertion of `EffectAssets`. The first loading Update in
that replay took 21.84 ms, including 0.75 ms of app-thread CPU.

#### Effects storage, allocator contention and 120 Hz headroom

The release comparison reserved Bevy's sparse storage for
`EffectAssets` during plugin setup. A startup assertion verified
the storage was present and the race resource remained absent.
Both stress arms used the single-threaded render schedules, kept the
`Race` storage reserve and reset the fixed clock in place. The normal
FIFO pairs used the default executors and isolated the effects reserve.

| First loading app frame | Deferred effects allocation | Reserved at startup |
| --- | ---: | ---: |
| Warm, stress | 23.25 ms | 23.25 ms |
| Fresh cache, stress | 24.26 ms | 26.96 ms |
| Warm, normal FIFO | 3.97 ms | 3.88 ms |
| Fresh cache, normal FIFO | 3.68 ms | 3.92 ms |

The effects reserve did not reliably reduce the loading hitch and
was removed. In a follow-up stress trace, I/O threads were in
`munmap` for regions of about 36 and 12 MiB while the app thread was
sampled in `brk`. Linux takes the process memory-map write lock in
both calls. The overlap is consistent with contention on that lock
and the samples do not identify its holder. [Linux heap growth](https://github.com/torvalds/linux/blob/master/mm/mmap.c)
and [Linux unmap implementation](https://github.com/torvalds/linux/blob/master/mm/vma.c).

Two otherwise matching stress replays preloaded the system's
jemalloc only for the game process. With the effects reserve active,
the first loading app frame went from 23.25 to 4.29 ms warm and
from 26.96 to 5.53 ms fresh. The traces confirmed the library was
mapped. A normal warm FIFO run also completed with jemalloc and
still had render-readiness and GPU overruns during driving.

The GPU headroom comparison used the same native 2880×1920, fixed
120 Hz, HDR and 4× MSAA settings. The last two runs in the initial
comparison changed only the presentation mode. Vulkan logged
the requested FIFO or Mailbox mode on the tested surface.

| Countdown and driving GPU samples | Over 7.0 ms | Over 7.5 ms | Over 8.0 ms | Over 8.33 ms |
| --- | ---: | ---: | ---: | ---: |
| FIFO controls, warm / fresh | 371 / 365 | 371 / 365 | 371 / 365 | 371 / 365 |
| Mailbox, warm / fresh | 6 / 38 | 1 / 4 | 0 / 0 | 0 / 0 |

The 7.5 and 8.0 ms thresholds leave about 0.83 and 0.33 ms of
margin. In the Mailbox driving intervals, three warm and five fresh
render-readiness samples exceeded 8.33 ms. No presentation timestamps
were available. The GPU result coincided with higher sampled clocks,
including a 2224 MHz median core clock in both Mailbox driving
intervals and an 800 MHz median in the FIFO intervals. The clock
readings are observations under automatic power management.

The warm native allocator run completed. The desktop locked during
the two cold native allocator runs, which timed out before recording
startup or race timings. Their logs cannot establish whether the
allocator changes those native paths.

#### Cold allocator verification after unlocking the display

Offscreen replays reached the menu but timed out before Start Race.
After unlocking the physical display, a cold native stress pair
compared allocators with the earlier resource changes disabled.
Both used the stress renderer schedules.

| Cold stress run | First loading app frame | Update | Peak process RSS |
| --- | ---: | ---: | ---: |
| System allocator | 15.10 ms | 12.68 ms | 459 MiB |
| Jemalloc | 4.27 ms | 0.80 ms | 527 MiB |

Both cold native startup retries also completed without the Vulkan
interposer. A matched Mailbox control used the same configuration
and the system allocator. The first loading frames were already
about 5.18 ms for the control and 5.17 ms for jemalloc. From
countdown through driving, the control recorded four render-readiness
and one GPU sample over 8.33 ms. Jemalloc recorded 88 and 13
respectively. Peak process RSS was 491 and 531 MiB. One matched
pair establishes that the targeted loading result does not extend
to the full replay. The allocator remains a diagnostic experiment.

#### Neighboring Mailbox readiness frames

The cold system-allocator Mailbox control recorded four readiness
overruns between countdown and replay completion. The table uses the
nearest logged frames in the same phase that met the 8.33 ms budget.
The detailed probe logs every fourth frame as well as slow frames,
so the neighbors are sampled frames.

| Frame | Phase | Readiness, previous / late / next | Asset, mesh, view creation and specialization, previous / late / next | Graph submission span, previous / late / next |
| --- | --- | ---: | ---: | ---: |
| 1344 | Countdown | 5.19 / 8.51 / 5.60 ms | 0.58 / 4.24 / 0.63 ms | 1.80 / 1.90 / 1.89 ms |
| 1638 | Countdown | 4.32 / 9.52 / 4.17 ms | 0.50 / 2.43 / 0.47 ms | 1.46 / 3.55 / 1.52 ms |
| 1672 | Countdown | 4.59 / 9.46 / 3.38 ms | 0.37 / 0.14 / 0.56 ms | 1.65 / 6.52 / 1.04 ms |
| 1758 | GO | 5.28 / 8.93 / 5.20 ms | 0.63 / 4.86 / 0.74 ms | 1.92 / 1.67 / 1.59 ms |

All four frames had zero pending pipelines. The readiness meter
excludes the surface interval. The broad preparation measurement
includes scheduler time between its markers.

Four follow-up cold release replays used the system allocator and
the same normal fullscreen Mailbox path. The two runs without the
Vulkan interposer had two and zero overruns during countdown and
driving. The two late frames in the first run took 9.44 and 9.76 ms,
with 3.60 and 2.73 ms in the broad preparation interval.
The first traced run had no race readiness misses. With the
additional finalization probe active, three driving frames took
8.80–10.09 ms. Their explicit finalization took 0.93–1.09 ms,
the graph submission span took 4.19–4.90 ms, and Vulkan queue
calls took 0.71–0.92 ms. A separate loading frame in that run
took 9.43 ms, including 2.98 ms in finalization. The Vulkan
queue calls there took 0.54 ms.

#### Asset preparation during Mailbox countdown and driving

Six fullscreen Mailbox release replays used the system allocator
at native 2880×1920, fixed 120 Hz, HDR and 4× MSAA. Two controls
used the earlier phase markers. Four timed `PrepareAssets`,
`PrepareMeshes`, view creation and specialization separately and
counted newly extracted images and meshes. The additional ordering
markers can affect when work runs, so this comparison localizes
the slow intervals.

The controls recorded two and zero readiness overruns. The four
split-timing runs recorded zero, one, four and two overruns,
respectively. Each of those seven late frames extracted one mesh
and zero images, with zero pending pipelines. On periodic samples,
the per-run median asset preparation span was 0.13–0.15 ms without
an extracted mesh and 0.53–0.70 ms with one.

| Sample | Readiness | Asset preparation | Nearest on-time asset preparation, before / after |
| --- | ---: | ---: | ---: |
| Warm countdown | 8.52 ms | 4.01 ms | 0.11 / 0.20 ms |
| Fresh driving | 9.64 ms | 4.45 ms | 0.17 / 0.11 ms |
| Native trace countdown | 8.72 ms | 3.21 ms | 0.11 / 0.15 ms |
| Native trace GO | 9.43 ms | 4.04 ms | 0.13 / 0.44 ms |

Vulkan queue calls took 0.55 and 0.48 ms on the two late native
frames. The separate render-thread sampler recorded six futex
samples in the 9.5 ms before the 9.64 ms driving frame's timing
log. The sampling window cannot attribute all of that wait to
asset preparation or identify the worker it was waiting for.

Two additional native captures logged 4,608-byte Vulkan buffer
copies. They had no readiness overruns and matched such a copy to
102 of the 115 sampled countdown and driving frames with an
extracted mesh. The median gap between these copies was 65.10–66.04 ms.
The repair beacon replaces its lightning mesh at 15 Hz. Its 192
vertices carry 12-byte positions and 12-byte normals, matching the
copy size. This makes the repair arc the leading candidate. The
trace did not attach a Bevy mesh asset ID to the copy, and the
successful frames show that an upload alone does not guarantee a
deadline miss.

### Repair-beacon mesh uploads

A release probe logged the beacon's Bevy mesh asset ID at spawn and
compared it with the ID extracted for render preparation. The control
replaced the lightning mesh at 15 Hz. The redesign keeps the rotating
ring and pulses the width of a reusable lightning mesh. The pulse uses
a child transform, so it can animate without replacing mesh assets.

These focused Mailbox replays used the same system allocator and the
native 2880 × 1920 display at 120 Hz and 100% scaling. Both cleared the
driver shader cache and exercised the menu, HDR settings, and race
entry. Countdown and driving samples had HDR and 4× MSAA active.

| Fresh cache | Sampled race frames | Repair mesh extractions | Asset preparation p95 | Readiness >7.5 ms | Readiness >8.33 ms | Worst readiness |
|---|---:|---:|---:|---:|---:|---:|
| Replaced mesh | 453 | 59 | 0.93 ms | 32 | 4 | 8.69 ms |
| Pulsing mesh | 437 | 0 | 0.20 ms | 0 | 0 | 7.36 ms |

The warm-cache comparison uses the focused control replay and
the earlier focused pulse replay under the same display settings
and script. The first warm control lost focus and was excluded
from the timing comparison.

| Warm cache | Sampled race frames | Repair mesh extractions | Asset preparation p95 | Readiness >7.5 ms | Readiness >8.33 ms | Worst readiness |
|---|---:|---:|---:|---:|---:|---:|
| Replaced mesh | 436 | 48 | 0.84 ms | 6 | 1 | 11.46 ms |
| Pulsing mesh | 441 | 0 | 0.20 ms | 7 | 0 | 8.08 ms |

The warm control's only sampled race overrun occurred during GO.
It had zero extracted meshes and pending pipelines. Render-graph
submission accounted for 9.06 ms of readiness. During the HDR
toggle, the same control reached 15.91 ms of readiness with two
pending pipelines and 0.57 ms of surface wait.

In the additional traced pair, 117 of 119 mesh samples in the control
carried the beacon's asset ID. The control's 4,608-byte copies had a
median gap of 67.08 ms. The pulse run had three extracted meshes and
none was the beacon. The traced pair still had six readiness overruns
in each variant, so the change removes the recurring mesh work while
other render costs can still miss the deadline.

The two plain pulse runs each had a separate overrun on a loading
frame just before the renderer switched to the countdown. Readiness
was 14.31 ms with a warm cache and 11.17 ms with a fresh cache,
including 10.75 ms and 7.62 ms in the render-graph submit span.
Neither sample had pending pipelines or extracted meshes. The
sampled render readiness during countdown and driving stayed within
8.33 ms in both runs.

During the HDR toggle with an immediate close request, render
readiness also reached 13.58 ms warm and 15.26 ms fresh while the
panel was still open. Each frame had two pending pipelines and
over 12 ms of pre-submit work after excluding the surface wait.

### Prewarmed 2D Settings with on-demand HDR targets

Eight focused release replays used fullscreen Mailbox at native
2880 × 1920, 100% scaling, fixed 120 Hz, and 4× MSAA. Each replay
started in SDR, switched HDR on, off, and on again, and requested Back
immediately after each toggle. The 2D variants prepared the cover
textures and pipelines before the first submission. The reserved
controls also prepared the alternate full-resolution scene targets
before the first submission.

| Path | Replays | First HDR, Back to closed | Switch intervals with readiness >8.33 ms | Peak readiness in those intervals |
| --- | ---: | ---: | ---: | ---: |
| Normal Settings | 2 | 15–20 ms | 4 of 6 | 27.47 ms |
| Prewarmed 2D, scene targets on demand | 4 | 229–424 ms | 8 of 12 | 11.20 ms |
| Prewarmed 2D, scene targets reserved | 2 | 376–386 ms | 0 of 6 | — |

The overrun counts include render readiness from toggle to close and
during the first 250 ms after close. Surface waits are measured
separately. The first HDR switch with on-demand targets took
9.77–10.37 ms to ready one frame across the four replays. The repeat
HDR switch also crossed the budget in all four. No SDR switch with
the 2D cover crossed it. The normal path's longest frame was during
the fresh-cache SDR switch, while its first HDR switch reached
12.97–14.82 ms.

On the traced fresh-cache on-demand path, the first HDR overrun was
10.10 ms with zero pending pipelines and 0.18 ms of surface wait.
The worker allocated two 64 MiB Vulkan blocks and a 169.45 MiB block
for the multisampled color target. The largest allocation took
5.68 ms. Concurrent Bevy systems, including view uniforms, fog,
light probes, and decals, waited about 5.2–5.6 ms at wgpu's buffer
allocator. The 2D cover owns window output during the switch, while
render preparation still processes the extracted 3D view.

Wayland feedback in the warm and fresh on-demand traces showed one
16.67 ms interval during the first HDR switch in each. The first
cold switch with reserved targets delivered every refresh until
Settings closed. It had a 16.67 ms interval after close, with 8.39 ms
in surface preparation and 4.37 ms of render readiness nearby. In
the traced cold comparison, DRM reported median resident graphics
memory before opening Settings of 553 MiB on demand and 850 MiB
with reservation. The figures include other allocations in the
process.

Three existing HDR transition tests passed, including reversal
before a switch completes. The replays exercised complete round
trips and recorded the expected destination format each time.

### Suspending the 3D view during HDR allocation

A disposable release build compared the prewarmed 2D Settings cover
with and without the 3D camera active during on-demand allocation.
The suspended path started the allocation only after the renderer
confirmed that the cover had window output and the 3D view was absent
from the extracted camera query. It reactivated the camera when the
worker delivered the destination textures. A second suspended variant
reserved only the 4× multisampled HDR color texture at startup for
the first HDR switch. All 13 replays completed at native 2880 × 1920,
100% scaling, 120 Hz, and 4× MSAA in fullscreen Mailbox.

| Variant | Replays | First HDR switch over 8.33 ms before close | Repeat HDR switch over 8.33 ms before close | Peak readiness before / after close |
| --- | ---: | ---: | ---: | ---: |
| On demand, 3D view extracted | 3 | 2 of 3 | 2 of 3 | 17.02 ms / within budget |
| On demand, 3D view suspended | 3 | 2 of 3 | 3 of 3 | 13.26 ms / 14.57 ms |
| Suspended, largest texture reserved for first use | 4 | 0 of 4 | 1 of 3 | 10.57 ms / 16.06 ms |
| Full startup reservation, 3D view extracted | 1 | 0 of 1 | 0 of 1 | Within budget in both intervals |

The two rapid-reversal replays are separate from the table. After
the control was toggled on, off, and on again on consecutive app
updates, both runs closed in HDR. The trace showed allocations
launched for all three requests and only the final HDR targets were
installed. In the traced warm run, the graphics budgets and Wayland
presentation cadence held through the switch and the first 250 ms
back in 3D.

Camera suspension left allocator contention on the render thread.
In the traced repeat HDR-on switch, a 169.45 MiB Vulkan allocation
took 4.59 ms. Buffer uploads and render cleanup waited on the
allocator during that span, including fog and previous-view uniforms.
The cover's work also still needed allocator access for view and
global uniforms in the first switch. Reactivating the camera
allocated an additional 84.75 MiB for the 4× depth texture. The
matched traced control kept its depth target when changing HDR.

Reserving one texture added about 175 MiB of resident graphics
memory before Settings in the traced cold pair. The corresponding
plain full reservation added about 298 MiB over its cold control.
The single reservation was consumed on first use. The first
switch's allocation interval stayed within budget in all four
partial-reservation runs, but one cold return reached 16.06 ms of
render readiness, with 12.05 ms in graph submission and no pending
pipelines. The two traced partial-reservation runs had one GPU
sample each over budget on the first return. A fresh-cache
partial-reservation replay also completed race entry, countdown,
and driving with HDR and 4× MSAA. It still had over-budget samples
after Start Race.

### Presenting a pre-rendered Settings cover during HDR allocation

A disposable release probe uploaded a 128 × 72 still and prepared
its bind group and blit pipeline at startup. While the HDR worker
held an allocation task, the renderer bypassed Bevy's normal
view preparation, uploads, render graph, and cleanup. It acquired
the window image through Bevy, drew one fullscreen triangle with
the cached image, submitted it, and presented on the same
swapchain. The normal 2D cover resumed while the scene pipelines
became ready.

Nine native release replays used fullscreen Mailbox at 2880 × 1920,
100% scaling, 120 Hz, and 4× MSAA. Seven used the still path and two
used the prewarmed 2D cover with the 3D camera suspended. The still
path presented 29 frames during allocation. Two exceeded 8.33 ms
excluding acquisition. Its worst encode, submit, and present time
was 9.36 ms, compared with 10.81–13.35 ms of readiness on the first
HDR switch in the two controls.

In the traced cold overrun, swapchain acquisition took 0.09 ms
and the entire encode and submit span took 8.38 ms. The native
`vkQueueSubmit` call accounted for 8.18 ms and overlapped a 9.75 ms
`vkAllocateMemory` call on the worker for the 169.45 MiB HDR color
allocation. The prototype never issued a buffer upload for its
draw. The trace locates the wait inside the native submit call
without identifying the underlying driver synchronization.

Wayland feedback in all five traced still replays kept an
approximately 8.33 ms cadence from toggle until Settings closed.
After closing, some replays had a 16.67 ms display interval, a
GPU sample over budget, or both. One cold rapid-reversal replay
returned in the correct HDR mode and reached 14.17 ms of render
readiness after closing, mostly in graph submission. The native
race replay reached countdown and driving with HDR and 4× MSAA.

A traced comparison also reserved only the largest HDR texture for
the first switch. Still frames in that replay took at most
3.46 ms excluding acquisition across all three switches. A matched
fully on-demand repeat reached 4.13 ms. Each replay still had an
over-budget GPU sample after Settings closed. This pair shows
that the typical cost of presenting the still can fit under the
budget, while the slower on-demand runs show that the same-device
draw alone cannot bound submission time.

### Shared GPU memory blocks for live HDR switching

Ten traced release replays used the prewarmed 2D Settings cover,
fullscreen Mailbox, native 2880 × 1920 at 100% scaling, fixed
120 Hz, and 4× MSAA. The 3D view stayed extracted during the
switch. Native tracing recorded Vulkan allocation, image binding,
and free events, including the memory handle and binding offset.

The usual cover requests wgpu's `MemoryUsage` policy. In the
pinned Vulkan backend this grows device-local general blocks up
to 64 MiB. The 169.45 MiB multisampled HDR image consequently
uses a separate allocation. The prototype requested fixed 192
or 256 MiB shared blocks. Each size also had a primed variant.
The priming created and destroyed a correctly sized texture
before the first submission and used a 64 × 64 texture to keep
the block alive.

| Policy, cold round trip | New native memory for the large image, first / repeat HDR | Peak readiness while switching | Resident graphics memory before Settings |
| --- | ---: | ---: | ---: |
| Existing cover, on demand | 169.45 / 169.45 MiB | 8.85 ms | 558.1 MiB |
| 192 MiB blocks | 192 / 192 MiB | 13.63 ms | 755.0 MiB |
| Primed 192 MiB blocks | 192 / 192 MiB | 9.38 ms | 947.0 MiB |
| 256 MiB blocks | 256 / 256 MiB | 16.43 ms | 946.9 MiB |
| Primed 256 MiB blocks | 256 / 256 MiB | 31.73 ms | 946.9 MiB |
| Actual scene textures reserved | None / none | Within budget | 850.4 MiB |

Every larger-block round trip bound the HDR image to a block
allocated after the toggle. On the primed 256 MiB run the startup
image and its small pin shared the same block. The 4× depth image
then bound at offset 169.688 MiB, and a 760 × 1336 image later bound
at offset zero. The startup block stayed alive and its free space
was shared with other resources. The repeat HDR switch requested
another 256 MiB block and spent 26.33 ms in that allocation.
In a warm rapid-reversal replay the primed 192 MiB policy made
two new blocks and reached 9.50 ms of readiness before closing.
It still restored the selected HDR mode.

Three controls that reserved the actual scene textures completed
seven switches without new Vulkan device-memory allocations or
readiness overruns before Settings closed. Cold graphics pipeline
creation took up to 71.70 ms on a worker under the cover. In the
first 250 ms back in 3D, the warm reservation replay reached
9.85 ms of readiness with 7.36 ms in the graph submission span
and zero pending pipelines. Native queue calls in that return
window stayed under 0.8 ms. The cold reservations had 8.54–8.88 ms
GPU peaks and 16.67 ms display intervals in the same return
window. A control that started in HDR and closed Settings
without a format change delivered 30 consecutive refreshes in
its return window and stayed within the measured CPU and GPU
budgets. One reserved replay continued through countdown and
driving with the expected resolution, HDR, and multisampling.

### Decorative ground skirts on return from HDR Settings

Twelve release replays compared the original menu ground with the
four distant base-color skirts omitted. The textured field around
the track and the other scene draws remained in the probe. All
replays used the prewarmed 2D Settings cover and reserved scene
textures, fullscreen Mailbox, native 2880 × 1920, 100% scaling,
120 Hz, and 4× MSAA. Each switched from SDR to HDR, back to SDR,
and then to HDR again. Eight runs collected Vulkan traces and
GPU timestamps, with two fresh-cache and two warm-cache replays
per variant. Four runs disabled both probes for a CPU comparison.
The tables use the first 250 ms after closing Settings in HDR.

| Return | Menu | GPU median / p95 | Ground pass median | GPU samples over 8.33 ms |
| --- | --- | ---: | ---: | ---: |
| First | Original | 6.56 / 8.27 ms | 1.13 ms | 2 of 100 |
| First | No skirts | 6.02 / 7.08 ms | 0.48 ms | 0 of 103 |
| Repeat | Original | 6.70 / 7.87 ms | 0.48 ms | 2 of 95 |
| Repeat | No skirts | 6.16 / 6.59 ms | 0.02 ms | 0 of 113 |

The camera driver span in the traced runs had a p95 below 0.89 ms
in both variants. Render readiness exceeded 8.33 ms on three of
238 original samples and one of 262 samples without skirts. The
largest sample was 15.97 ms, with 11.75 ms in the graph submission
span and 0.50 ms in the camera driver. A 3.52 ms render-thread
park in `PendingCommandBuffers::finish` overlaps the submission
span. In that frame the largest Vulkan queue call was 0.17 ms,
and `vkEndCommandBuffer` calls took about 0.004 ms or less.
All four late render samples had zero pending pipelines. The
trace saw no new Vulkan allocations or graphics pipeline
creations in the return windows.

The four runs without GPU queries or native tracing had zero
readiness overruns across 285 render samples, with a maximum of
6.17 ms. The traced Wayland return windows still recorded
intervals over 9 ms on both variants. The longest surface
preparation waits were 55.34 ms with skirts and 51.90 ms without
them. The skirt omission improved the measured GPU headroom.
The CPU outliers occur in a different part of the frame, and
the omission also changes the distant ground appearance.

### Isolating measurement overhead on the HDR Settings return

Eight focused release replays used the original menu ground, the
prewarmed 2D cover, and reserved scene textures at native 2880 × 1920,
fixed 120 Hz, HDR, and 4× MSAA. Each row below combines one warm-cache
and one fresh-cache replay, including the first 250 ms after both
HDR returns. All kept the same CPU timing markers and suppressed
verbose Wayland protocol logging.

| Additional measurements | Sampled render frames | Readiness p95 / maximum | Readiness over 8.33 ms |
| --- | ---: | ---: | ---: |
| None | 138 | 5.67 / 6.20 ms | 0 |
| GPU timestamps only | 135 | 5.92 / 8.38 ms | 1 |
| Native Vulkan trace only | 127 | 6.10 / 6.70 ms | 0 |
| GPU timestamps and native Vulkan trace | 120 | 7.44 / 12.86 ms | 1 |

The 12.86 ms frame had 9.43 ms in graph submission, 0.50 ms in the
camera driver, and zero pending pipelines. The paired measurements
show less headroom with both probes running. The small sample does
not establish that the probes caused every earlier spike.

Four more runs recorded compositor presentation timestamps through
a lightweight Wayland feedback hook, with GPU queries and Vulkan
call tracing disabled. Two retained the original skirts and two
omitted them. All six HDR return windows stayed within the CPU
readiness budget across 213 sampled frames. Per-variant maxima
were 6.95 ms with skirts and 5.55 ms without. There was one
16.67 ms presentation interval among 179 observed return intervals.
That interval occurred with the original backdrop, and the return
window had no CPU readiness overrun.

Four of the 14 replays continued into a race. The two fresh-cache
runs without presentation feedback reached 23.89 and 24.69 ms on
the app thread in Preparing, with 20.38 and 21.03 ms in Update.
The lightly instrumented original-ground run with presentation
feedback instead had a 19.83 ms render-readiness frame just before
countdown, with 15.79 ms in graph submission, 0.20 ms in surface
preparation, and zero pending pipelines. The other feedback run
stayed within both CPU budgets during launch, then recorded an
overrun during countdown and one during driving. These replays
keep race entry and racing open as separate performance work.

### Heap growth on the current race handoff

Thirteen release replays repeated the same full menu, live HDR
switch, race launch, and driving route at 2880 × 1920 and 120 Hz,
with reserved scene textures and 4× MSAA. The Bevy render
executors used their default settings. The syscall captures read
the game process during handoff, with GPU queries and Wayland
protocol logging disabled.

| App-thread replay | Preparing frame elapsed | Update elapsed | Samples in the same `brk` call |
| --- | ---: | ---: | ---: |
| Fresh shader cache | 23.80 ms | 20.16 ms | 19 |
| Warm shader cache | 24.75 ms | 21.19 ms | 20 |

The app thread accumulated about 2–3 ms of CPU in the sampled
portion of each frame. Both also had an over-budget Loading
frame with its largest measured cost in PostUpdate. One more
fresh-cache trace reproduced the brk stall, but the debugger
attachment captured the app thread after that syscall returned.

Two subsequent replays saved only return-address candidates from
the app stack when syscall sampling found it in `brk`, without a
debugger stop. The cold frame had a 19.80 ms Update. Its stack
held addresses in vector growth, Bevy's archetype sparse set,
and the deferred insertion of `Race`. The warm frame had a
20.79 ms Update. Its stack instead held addresses in component
sparse storage and the deferred insertion of `EffectAssets`.
These candidate stacks agree with earlier debugger captures
in the stress replays. The latest traces identify heap growth
while commands are applied on the app thread. They do not
identify a conflicting kernel operation or lock holder.

Three additional glibc allocation-call probes reached the race
without reproducing the long Preparing Update. One fresh-cache
pair compared the system allocator with jemalloc. Neither
reproduced the long Preparing Update in that pair. Their
largest early app frames were 15.14 and 8.99 ms in Loading,
with 13.36 and 7.12 ms respectively in PostUpdate. The pair
does not establish that changing allocators fixes the stall.

Three replays enabled native Vulkan tracing with GPU queries
disabled. The earlier 19.83 ms render-readiness spike before
countdown did not recur. The largest handoff render overrun in these
three was 8.83 ms, including 5.49 ms inside graph submission.
Its longest native queue call was 0.39 ms. The cause of the
earlier, longer submission span remains open.

### Warming race storage and reusing effect assets

Twelve release replays compared the original race handoff with a
combined startup reuse prototype in one executable. Each path ran
six times with warm and fresh shader caches at 2880 × 1920, 100%
scaling, fixed 120 Hz, HDR, and 4× MSAA. Both used the same reserved
HDR transition. Each completed the Settings switch, countdown,
and eight seconds of driving.

The prototype exercised Bevy's actual deferred `Race` insertion
and removed the temporary value before the first frame. A focused
check against the pinned Bevy build confirmed that removal left the
backing entity intact and reinsertion used the same archetype. The
game's later `Race` insert therefore reused the warmed path while
resource absence still gated the menu. The startup operation took
0.30–0.39 ms in the measured runs. The prototype also kept the
shared particle meshes and materials, including reserved fragment
material handles, for the session. It updated the dust and car
colors in place when activating a race.

| App-thread result | Original | Reuse prototype |
| --- | ---: | ---: |
| Replays with Preparing over 8.33 ms | 0 of 6 | 0 of 6 |
| Replays with Loading over 8.33 ms | 2 of 6 | 2 of 6 |
| Highest measured Loading frame | 8.66 ms | 14.99 ms |

The earlier 20–21 ms Preparing Update did not recur in either arm.
Stack sampling in the matched runs saw no recurrence of that
`brk` wait. This limits the comparison's ability to establish
whether resource reuse removes the original heap-growth stall.

Both late Loading Updates in the prototype took less than 1 ms.
The larger frame took 12.88 ms in PostUpdate and the app thread
was sampled in futex calls. The preceding render frame took
12.00 ms to ready, including 8.31 ms in graph submission.
A separate warm prototype replay reached 22.22 ms of render
readiness during the handoff, with 18.27 ms in graph submission,
0.18 ms in surface preparation, and zero pending pipelines.
The combined reuse did not clear the full race-entry budget.

### Synchronization waits during race entry

Ten release replays used the same live HDR switch, reserved
textures, race entry, countdown, and driving route at native
2880 × 1920, fixed 120 Hz, and 4× MSAA. The cases used warm and
fresh shader caches and exercised both the original and reused
handoff assets. A small Linux probe timed futex calls on the app
and render threads. A separate process sampler captured candidate
return addresses when either game thread stayed blocked.
GPU queries and verbose Wayland protocol logging were disabled.

A fresh-cache replay with the original assets reproduced the
large render stall during the menu-to-race handoff. The frame
needed 21.74 ms of render readiness, with 17.98 ms in the graph
submission span, 0.92 ms in the camera driver, and 0.18 ms in
surface preparation. No pipeline was pending. The render thread
parked for 15.78 ms inside `PendingCommandBuffers::finish`.
The concurrent app-thread stack spent 17.02 ms waiting for the
render sub-app in Bevy's pipelined extraction. The waits overlapped.
Extraction runs after the main app schedules, so its wait is
separate from the measured PostUpdate duration.

The Loading PostUpdate spike also occurred separately. Three
8.41–8.73 ms Loading app frames parked for 2.75–3.04 ms in Bevy's
multithreaded ECS scheduler. For part of each wait, the render
thread was already parked in its receive loop waiting for the
next frame. A cold reuse run with lightweight presentation feedback
had a 15.33 ms Loading app frame with 13.40 ms in PostUpdate.
Repeated app stack samples showed the ECS scheduler running
PostUpdate. The preceding render frame was also late, but
the captured app wait was within its own schedule. Another cold
reuse run directly timed 6.58 ms in the app scheduler on an
11.95 ms Loading frame.

The pinned Bevy build schedules both app ECS work and the native
command-buffer finishing batch on `ComputeTaskPool`. The traces
identify the waiting callers. They leave open which worker or
system delayed each completion. The larger Preparing heap-growth
stall also recurred once, with 20.78 ms in Update, in a separate
cold original-assets replay.

### Race HUD cost on the first countdown frame

Eight native release replays compared the normal race HUD with a
diagnostic switch that omitted its nodes and gated updates, including
the countdown cue, counters and nameplates. The loading overlay,
race simulation, track, cars and renderer stayed active. Both arms
used the same executable, alternated run order, and exercised two fresh
and two warm shader-cache runs each. Each run used the live HDR switch
and completed eight seconds of driving at 2880 × 1920, fixed 120 Hz
and 4× MSAA. Presentation feedback was enabled and GPU queries were off.

| First countdown frame | Race HUD | App schedules | PostUpdate | Final UI text span |
| --- | --- | ---: | ---: | ---: |
| Fresh cache 1 | On | 8.78 ms | 6.54 ms | 3.97 ms |
| Fresh cache 1 | Off | 3.07 ms | 1.47 ms | 0.05 ms |
| Warm cache 1 | On | 5.72 ms | 4.21 ms | 1.98 ms |
| Warm cache 1 | Off | 2.15 ms | 0.90 ms | 0.03 ms |
| Fresh cache 2 | On | 6.53 ms | 5.02 ms | 2.83 ms |
| Fresh cache 2 | Off | 1.94 ms | 0.88 ms | 0.03 ms |
| Warm cache 2 | On | 8.57 ms | 6.16 ms | 3.28 ms |
| Warm cache 2 | Off | 3.98 ms | 1.91 ms | 0.09 ms |

The frame containing the countdown marker was labeled Loading by the
timing sampler, which records state at frame start. The app schedules
exceeded 8.33 ms on that frame in two control runs. The HUD-off runs
stayed under that threshold on the same frame. The adjacent Loading
frame in the controls spent 0.06–0.17 ms around final UI text. On the
first countdown frame, the separate control spans for text measurement
and UI layout each stayed below 0.60 ms. These spans are wall-clock
brackets in the parallel schedule. They can include scheduler waits
and cannot identify a particular label or count time spent rasterizing.

The camera descent still had independent overruns. A warm HUD-off
run reached 14.56 ms of CPU render readiness during the descent,
with 0.36 ms in surface preparation and no pending pipelines. A
HUD-off app frame reached 12.62 ms earlier in that same descent,
before the countdown. The HUD explains a repeatable cost at reveal.
The earlier render and app waits still need separate attribution.

The HUD switch was diagnostic. A narrower comparison can keep the
cue, race counters and nameplates in separate test arms. Earlier work
that prebuilt the cue alone left about 2 ms of final text work. The
first POSITION, LAP and WASTED strings are other candidates because
the persistent nodes start with empty text and receive their live
values at reveal.

#### Preparing hidden HUD labels before reveal

A release prototype let Bevy prepare the countdown cue, race
counters and nameplates while the race HUD was still hidden. The
countdown and driving route, native resolution, HDR and 4× MSAA
were the same as in the HUD removal comparison. Both the warm and
fresh-cache cases retained the complete visible HUD.

| First countdown frame | App schedules, normal | App schedules, early labels | Final text, normal | Final text, early labels |
| --- | ---: | ---: | ---: | ---: |
| Fresh shader cache | 8.03 ms | 8.58 ms | 2.73 ms | 3.68 ms |
| Warm shader cache | 10.24 ms | 8.19 ms | 2.33 ms | 4.29 ms |

The early-label prototype left a multi-millisecond final text
span when the countdown appeared. Three additional fresh-cache
replays individually suppressed nameplates, race counters and
the cue. The final text span was 2.86 ms, 3.05 ms and 2.53 ms
respectively, confirming that none of those labels alone
accounts for most of the original cost. The prototype also
increased work in the frames preceding the countdown in both
runs. The overlay and normal label scheduling were restored
after the experiment.

#### Updating the restart footer only when results are visible

The UI trace found that the first countdown frame populated the
standings footer with the restart binding and caption even though
the results panel was hidden. Bevy's text system prepared the
changed label. The countdown and race counter glyphs were already
cached. A trial warming an 18 px atlas with a different hinting
setting left the countdown text cost in place.

The footer now formats its restart prompt only when standings
are visible. An instrumented release binary compared that guard
with the existing behavior at native 2880 × 1920, fixed 120 Hz,
HDR and 4× MSAA. All replays kept the full race HUD and completed
the live HDR switch, countdown and eight seconds of driving.

| First countdown frame | Original | Footer updated with results |
| --- | ---: | ---: |
| App schedule range | 8.93–10.51 ms | 4.97–8.17 ms |
| Final text span range | 1.67–4.32 ms | 0.26–0.92 ms |
| App schedule over 8.33 ms | 5 of 5 | 0 of 4 |

The ranges include warm and fresh shader-cache runs and exclude
the additional atlas prototype. The slowest changed run left
0.16 ms of app schedule
headroom on the tested frame. Earlier camera-descent render
overruns remained in both groups. The timed route ended before
race results, so it did not measure first display of the footer.

### Camera descent render readiness and surface waits

Six release replays ran the live HDR toggle, Start Race, countdown
and driving at native 2880 × 1920, fixed 120 Hz and 4× MSAA.
The restart footer fix was active. Three runs requested FIFO and
three requested Mailbox. All recorded Wayland presentation
timestamps, and four sampled render-thread futex waits. GPU
timestamp queries were disabled.

| Descent result | FIFO | Mailbox |
| --- | ---: | ---: |
| CPU readiness p95 across runs | 6.42–7.14 ms | 4.93–5.97 ms |
| CPU readiness over 8.33 ms, total | 1 of 302 | 1 of 529 |
| Surface preparation over 8.33 ms, total | 89 of 302 | 1 of 529 |
| Display intervals longer than 9 ms, by run | 51 / 51 / 51 | 0 / 0 / 1 |

The two late CPU frames took 10.03 and 10.15 ms. Both had zero
pending pipelines, a camera driver span below 0.43 ms and a
graph submission span below 1 ms. The Mailbox frame included a
6.30 ms futex wait in Bevy's outer render schedule. The FIFO
frame had two waits there totaling 4.47 ms. The stacks locate
the waiting thread without identifying the work it was waiting for.
The compositor displayed the Mailbox replay without a gap longer
than 9 ms during that descent. The two measurements describe
different parts of frame delivery.

A second build bracketed the render phases and counted extracted
assets. A diagnostic switch held terrain relief indices fixed
while the camera descended. Three runs used normal ordering and
three paused it. This comparison kept the terrain and camera
active, with the fixed-order variant able to draw relief overlaps
differently. The pause removed eight writes from each paired
descent. Normal writes moved 1,800 bytes apiece, and their CPU
spans stayed below 0.06 ms. Per-run readiness p95 was 5.25–5.93 ms
with normal ordering and 5.42–5.93 ms with it paused. All six
runs were within the CPU readiness budget during descent.

The lineup installed 38–42 meshes in one frame in each of the
six phase-timing runs. Those frames took 5.25–6.30 ms of CPU
readiness and 0.96–1.08 ms in the asset preparation bracket.
A separate 7.72 ms CPU frame had no incoming meshes or images
and spent 4.86 ms between the draw queue and sort markers.
A frozen-relief sample took 8.11 ms, including 4.07 ms in graph
submission. The timings leave more than one candidate phase and
give no reason to keep the frozen-order diagnostic.

Four cold replays repeated both presentation modes with and without
the added phase markers. All four stayed under the CPU budget. The two
FIFO repeats had no display intervals over 9 ms, so the surface-wait
pattern from the first cohort did not recur every time. One Mailbox
repeat recorded an 83.33 ms display gap. Its slow surface frame took
67.39 ms in surface preparation and 3.43 ms in CPU readiness, with
zero pending pipelines. The captures do not attribute that surface
delay to a particular compositor or driver operation.

#### Static grid shot versus animated descent

Twelve native release replays paired the animated descent with a cut
directly to the grid camera. Both used the same executable, lineup
and arrival animation, fog transition, 1.2-second launch gate, live
HDR toggle and countdown. All completed eight seconds of driving at
2880 × 1920, fixed 120 Hz, HDR and 4× MSAA. The static pose matched
the handoff framing in all six runs. The first four pairs recorded
futex waits and Wayland feedback. The last two recorded Wayland
feedback without the futex tracer. GPU queries and the additional
render schedule markers were disabled.

| Descent CPU readiness | Animated p95 / max | Static p95 / max |
| --- | ---: | ---: |
| FIFO, fresh cache | 5.95 / 8.32 ms | 5.06 / 5.58 ms |
| Mailbox, fresh cache | 5.94 / 7.37 ms | 5.62 / 6.94 ms |
| FIFO, warm cache | 5.36 / 6.54 ms | 5.42 / 6.74 ms |
| Mailbox, warm cache | 6.16 / 7.02 ms | 5.88 / 7.12 ms |
| FIFO, fresh cache with feedback only | 5.45 / 19.91 ms | 5.74 / 6.55 ms |
| Mailbox, fresh cache with feedback only | 6.04 / 6.72 ms | 5.87 / 6.85 ms |

The table covers menu-render frames from Start Race to countdown.
The static shot had a lower peak in three of six pairs. All 966
static menu-render frames stayed under 8.33 ms, compared with 942
of 943 animated frames. The 19.91 ms animated frame occurred near
handoff and had 16.05 ms in graph submission, 1.76 ms in surface
preparation and zero pending pipelines. There was no futex trace
for that frame. Both replays in the pair maintained display gaps
below 9 ms during the descent.

The handoff still produced separate app-thread stalls. Before
countdown, five animated and four static app frames went over
budget across the paired runs. Preparing reached 24.43–24.66 ms in two static runs, with
about 20.9 ms in Update. An animated run reached 27.05 ms in
Preparing, with 23.38 ms in Update. A separate animated replay
reached 18.81 ms of render readiness in Preparing, including a
13.51 ms outer render scheduler wait. The concurrent app thread
spent 12.69 ms waiting in its ECS scheduler and recorded 14.60 ms
of PostUpdate. These overlapping waits do not identify the
worker responsible.

The static shot improved the worst observed menu-render frame
and showed no consistent advantage in the matched peaks. It
also left the race-entry app stalls intact, so the production
camera animation was retained. Surface stalls occurred under
both camera paths and were tracked separately.

#### What stalls in the Preparing Update

Eight replays of the static-grid comparison binary sampled the app
thread around the handoff, using the same native resolution, fixed
120 Hz, HDR, 4× MSAA and live Settings switch. Two Preparing
frames took 23.65 and 24.30 ms and spent 20.03 and 20.50 ms in
Update. Both sampled the app in Linux's `brk` heap-growth call.
Return-address candidates included archetype or sparse-set
allocation and the deferred initialization of `Announcements`.
In each capture, the sampler's stack read left a roughly 20 ms
gap. Across that gap the I/O pool accumulated about 19 ms of CPU
time. This measures overlap and does not establish which thread
held the memory-map lock.

The phase label is sampled at frame start. The same cohort also
had a Preparing-labeled frame with 17.65 ms in PostUpdate,
where the app was mostly parked in futex waits, and another
with only 4.07 ms combined in Update and PostUpdate. Those calls
and schedule totals cannot be assigned to the long Update
stall based on the state label alone.

The follow-up build timed the full app schedule. A fresh-cache
and a warm control took 26.40 and 25.63 ms, with 22.46 and
21.89 ms in Update. The other phases each stayed below 2.3 ms.
Both captured at least six successive samples in the same
`brk` call. Taking the first stack sample itself took about
15.7 ms. The two stacks contained different allocator paths.
One included the ECS schedule executor and the other included
table growth and a queued camera component removal.

Direct timers around the deferred insertions of `Race`,
`EffectAssets` and `Announcements` logged under 0.07 ms each
across nine traced replays. The four-run comparison that
kept `Announcements` allocated at startup produced no long
Preparing Updates in either arm. The experiment does not
establish a benefit from keeping that resource, and the probe
was removed.

Two further replays timed large frees and kept syscall
sampling independent of stack reads. The three decoded menu
music buffers, 34.24, 12.43 and 36.18 MiB, were released on
Bevy's I/O pool as the app left the menu. Their free calls
overlapped each other and app-thread heap growth in both runs.

| Capture | Longest music free | Repeated app samples in one `brk` | App frame |
| --- | ---: | ---: | --- |
| Fresh shader cache | 19.58 ms | 18 | Preparing, 23.33 ms total and 19.17 ms in Update |
| Warm shader cache | 25.23 ms | 8 | Loading, 13.26 ms total and 10.95 ms in PostUpdate |

In the fresh replay, the `brk` samples continued until the
largest music free completed. On the warm replay the
overlap fell in the first countdown frame. The code already
releases the music off the app thread to unblock asset
processing. It still releases the three buffers at the
same point as foreground ECS work. The observed overlap makes
that batch the leading cause to test. These traces did not
measure kernel lock ownership. Keeping the three decoded
tracks through race entry would retain about 83 MiB in this
workload and still needs an isolated comparison.

#### Keeping the decoded menu themes through race entry

The soundtrack keeps strong handles for the distinct configured menu
themes after leaving the menu. This keeps the three decoded buffers
available for an immediate return to browsing. Race music continues
to use the separately prepared stage track. The cache is bounded by
the three configured menu themes.

An instrumented release binary compared the old release-at-handoff
behavior with the retained cache at native 2880 × 1920, fixed 120 Hz,
HDR and 4× MSAA. Both arms used the live Settings switch, countdown
and eight seconds of driving with fullscreen Mailbox requested. The
replays used separate warm and fresh shader caches. The additional
audio-free and syscall probes ran in the first two pairs. The remaining
pairs used presentation feedback alone. The game was configured for
silent audio, which still exercises the normal decoded-track cache.

| Capture | Previous Preparing app / Update | Retained Preparing app / Update |
| --- | ---: | ---: |
| Fresh, allocation and syscall trace | 5.55 / 1.09 ms | 4.75 / 0.98 ms |
| Warm, allocation and syscall trace | 22.58 / 19.87 ms | 4.65 / 0.93 ms |
| Fresh, presentation feedback only | 5.31 / 1.01 ms | 4.99 / 0.87 ms |
| Warm, presentation feedback only | 24.46 / 20.96 ms | 5.02 / 1.05 ms |

In each traced control, three large frees on the I/O pool reclaimed
82.84 MiB during the handoff. In the warm control the app was sampled
19 consecutive times in the same heap-growth syscall while those frees
were in flight. The retained runs recorded zero large I/O-pool frees
and zero heap-growth samples in the corresponding trace window.
All four retained runs met the 8.33 ms app-schedule budget in Preparing.
Three app frames in other phases still exceeded the budget between
Start Race and 250 ms after the countdown marker.

To estimate the incremental resident-memory cost, take the median RSS
during driving minus the median before Start Race for each replay, then
compare those changes within the pair. This put the retained memory at
about 82–85 MiB across the four pairs. The audio lifecycle regression
checks the same cached handle IDs through launch, countdown and return
to the menu, with the preloaded stage track continuing into the race.

#### Preparing the menu starting grid on a worker

The three remaining app overruns in the retained-soundtrack replays
fell 100–111 ms after Start Race. The new probe matched the app
frame number with the seven-car lineup installation. On the normal
path, the menu builds each car's snapshot and meshes in Update,
then queues the entity hierarchy for installation.

Eight release replays compared that path with a worker that built
the initial snapshots and body and wheel geometry after the offline
lineup became available. The app still installed the complete lineup
in one Update using the same camera descent and arrival animation.
Both arms retained the soundtrack cache and ran the HDR switch,
countdown and eight seconds of driving at native 2880 × 1920, fixed
120 Hz, HDR and 4× MSAA, with fullscreen Mailbox requested. Each
arm had two warm and two fresh shader-cache runs.

| Measured result | App-built grid | Worker-built grid |
| --- | ---: | ---: |
| App time in lineup construction and enqueueing | 1.14–2.55 ms | 0.14–0.22 ms |
| Start Race to lineup enqueue | 64–102 ms | 100–110 ms |
| Start Race to countdown | 1.235–1.242 s | 1.237–1.241 s |
| App frames over 8.33 ms through 250 ms after countdown | 3 | 0 |
| CPU render frames over 8.33 ms in the same window | 2 | 0 |

All three app overruns matched the lineup frame. They took 8.78–9.04 ms
in total, including 3.76–3.84 ms in Update and 3.63–3.93 ms in
PostUpdate. The worker ran for 2.87–3.19 ms. The app timing
around lineup construction ends when it queues the entities, so the
frame totals also include the cost of applying those commands.
One worker replay still had a 25 ms display interval during descent
while all CPU render frames met their budget.

This was a disposable offline launch prototype and used a separate
job after the grid definition arrived. The existing offline preload
worker is the natural place to build that geometry for the normal
game. A single ready result there could avoid an extra task wakeup
and keep cancellation and scene publication on the existing launch
path. The prototype was removed from the source after measurement.

#### Integrating starting-grid preparation into offline preload

The existing offline preload task now publishes the race definition,
start snapshots and prepared body and wheel meshes in one result. The
menu installs the complete grid in a single update. The channel belongs
to the same launch attempt as the race task, so dropping the preload
also drops its pending grid. A matching grid transfers to the race as
before. If it cannot transfer, race startup prepares the replacement
on the worker. The online preview uses its existing lineup path.

Nine focused menu and race tests passed. Two complete native release
replays each cancelled a launch, started a race, returned through the
pause menu, and started a second race. One used a fresh shader cache
with Mailbox requested and one used a warm shader cache with FIFO.
Both verified HDR and 4× MSAA at 2880 × 1920 and fixed 120 Hz. They
checked that cancellation left no active race or preload, and that
each of the four countdowns inherited the complete seven-car grid.
A third replay timed out before the automated driver confirmed its
cancellation and was excluded from the timing results.

App time inside lineup installation and enqueueing was 0.13–0.24 ms
across the four launches, with 1.232–1.243 seconds from Start Race
to countdown. The cold first launch recorded a 9.06 ms CPU render
frame during descent, after grid installation, and an 8.76 ms app
frame during countdown with 6.49 ms in PostUpdate. No other app or
CPU render frame exceeded 8.33 ms in the measured launch windows.
Three separately measured surface spans exceeded the budget.

#### Countdown PostUpdate and pending pipelines during descent

Eight native release replays used the integrated offline grid
preload, retained soundtrack, live HDR switch and countdown at
2880 × 1920, fixed 120 Hz, HDR and 4× MSAA. Seven used a fresh
shader cache and one was warm. All used presentation feedback.
Follow-up runs also sampled the app and render threads or timed
futex waits. The final two recorded which HUD text was prepared.

The earlier 8.76 ms countdown frame did not recur. In all eight
runs the most expensive app frame in the first 250 ms after the
countdown marker was the frame after the first cue update. The
frame-start timing records it as the first Racing frame. It took
7.12–7.87 ms, including 3.83–5.71 ms in PostUpdate and 1.82–3.13 ms
in the final text bracket. One of the captures had only 0.24 ms
of app CPU time between samples in that approximate PostUpdate
window. All six futex traces recorded a wait in Bevy's
multithreaded ECS executor overlapping the window by 1.77–3.07 ms.
The wait stacks identify the scheduler and leave the exact worker
and its cost open.

Both HUD traces showed the navigation caption being prepared with
the rest of the HUD on the cue frame, then being prepared again by
itself with the same text on the next frame. It includes the local
input icon. The navigation caption writer and the input font
fallback system both run before UI preparation. They have no
ordering edge between them, so installing the fallback after the
first caption update is a candidate explanation. The traces did
not record the font change itself.

During descent, all 60 frames with a pending pipeline met the
8.33 ms CPU render budget. The one late descent frame took 8.44 ms
in the warm replay and had zero pending pipelines. The earlier
9.06 ms descent frame with a pending pipeline did not recur.
Surface preparation and presentation timing were excluded from
these CPU render counts.

#### Preparing the navigation caption font before countdown

Six native release replays compared the existing caption behavior
with installing the active input-icon font while the caption is
empty. Each replay started a race, returned to the menu through
the pause menu, and started another. All used 2880 × 1920, fixed
120 Hz, HDR, 4× MSAA, and presentation feedback. Cold and warm
refer to the shader cache across process launches.

In the traced replay, early font assignment reduced preparation of
the unchanged Race guidance caption from two passes to one. The
first cue frame took 8.06–9.85 ms across three replays with early
assignment, exceeding 8.33 ms in both fresh-cache runs. It took
5.66–5.96 ms with the existing behavior. The frame after the cue
took 3.64–4.22 ms with early assignment and 4.43–7.84 ms with the
existing behavior. Final text preparation on the cue frame rose
from 0.42–0.60 ms to 2.82–4.19 ms. On the following frame it fell
from 2.08–3.16 ms to 0.05–0.08 ms. The six relaunches stayed
within budget on both cue frames, taking 3.82–5.18 ms.

The control trace showed no glyph atlas additions on the second
caption pass. A second release build compared early font assignment
alone with adding the caption letters and current navigation
binding to the existing background countdown glyph task. The
task uses the same UI scale and hinting as the live label. The
traced worker run prepared a default-font atlas with 20 glyphs
and the keyboard-font atlas with one glyph about 1.2 seconds
before the first cue. The label still laid out once at the cue.

| First countdown across three replays per variant | Early font only | Early font and background glyphs |
| --- | ---: | ---: |
| Cue frame app time | 7.97–9.04 ms | 5.72–6.13 ms |
| Cue frame final text preparation | 2.83–3.33 ms | 0.42–0.46 ms |
| Following frame app time | 3.90–4.49 ms | 4.00–4.34 ms |

For each variant two replays used fresh shader caches and one
used a warm cache. With the worker, all six launch windows
from Start Race through 250 ms after the cue stayed within the
8.33 ms app and CPU render budgets. The worker runs still recorded
display gaps, including a 60.74 ms surface span on one relaunch.
The worker version is a diagnostic prototype. The replay exercised
the keyboard binding and the default Race guidance mode.

#### Using prepared caption glyphs during normal race entry

The race HUD glyph worker now includes the navigation caption at
its live font size and the binding for the active local input device.
The caption receives its icon font while it is still empty and
keeps the normal text fallback for generic controllers. The app
thread imports an atlas only when it adds glyph coverage. The warmup
key includes the live font blobs and UI scale. Leaving the start page
discards pending work, and a changed font replaces an in-flight request.
Bevy can still prepare glyphs on demand if the worker has not finished.

Four native release replays of the scoped change used the regular
HDR toggle, 2880 × 1920, fixed 120 Hz and 4× MSAA. Each cancelled
during menu preparation, launched, paused, returned to the menu,
and relaunched with all seven cars. Two replays also switched from
keyboard to a simulated Xbox controller during the first descent,
then verified the keyboard caption on relaunch. The first two
replays used a fresh shader cache with Mailbox requested. The
remaining replays used a warm cache with FIFO. The benchmark build
used the tracked HUD lifecycle.

The app installed the first atlases 25–38 ms after Start Race,
around 1.2 seconds before the cue. Installation took 0.020–0.033 ms
across all six worker completions. The first HUD reveal still took
11.00–13.94 ms of app time, with 8.18–10.32 ms in PostUpdate and
0.59–0.93 ms in the final text pass. The traced reveals prepared the
navigation caption once. All four relaunches met both the app and
CPU render budgets from Start Race through 250 ms after the cue.

The regular HDR toggle produced one over-budget CPU render frame in
each replay, at 9.62–14.00 ms with two pipelines pending and
0.93–5.21 ms of separately measured surface time. The next two
repeatable paths are the rest of PostUpdate when the first HUD
appears, and the render work on the HDR toggle frame.

The staged game suite recorded 341 passes, 18 ignored tests and
two failures also present in the baseline run: campaign car locks
and a configured race's planning timing control.

#### Isolating first HUD creation and the regular HDR toggle

One disposable release executable compared creating the same HUD
hierarchy at the first reveal with creating it hidden during startup
and reusing it. Race-specific nameplates still belonged to each race.
The controls shared the same renderer, glyph warmup, HUD hierarchy and
race flow. Native replays used 2880 × 1920, 100% scaling, fixed 120 Hz,
4× MSAA and fullscreen Mailbox. They toggled SDR to HDR, closed
Settings immediately, cancelled one launch, then launched and
relaunched. Presentation feedback and CPU readiness were measured
independently of surface waits.

| First reveal, one fresh and one warm replay per variant | Create at reveal | Retain from startup |
| --- | ---: | ---: |
| Peak app time near countdown | 12.70–13.04 ms | 5.38–6.05 ms |
| PostUpdate on that frame | 8.73–9.20 ms | 2.97–3.50 ms |
| Final text pass on that frame | 0.78–0.79 ms | 0.37–0.42 ms |

The reveal window spans 40 ms before to 250 ms after the countdown
marker because the marker and HUD preparation can occur in either order.
All four matched relaunch reveals met the budget. The two first-launch
replays with both retained HUD and the 2D handoff also kept their reveal
frames within budget, at 5.22 and 6.29 ms. This isolates the lifecycle
cost of creating the fixed HUD at reveal. The prototype leaves the
countdown and glyph worker in place.

In four regular HDR replays, each toggle produced one render frame over
8.33 ms, at 8.36–11.44 ms excluding surface wait. Timing the body of
Bevy's `prepare_view_targets` put 5.48–7.72 ms inside that system.
In an additional allocator-traced replay, the 10.77 ms render frame
included a 6.66 ms view-target body. Its stack showed a 6.43 ms
`vkAllocateMemory` for a 256 MiB memory block inside wgpu texture
creation, called by Bevy's texture cache. Two pipelines were pending
on the regular toggle frames.

The existing opt-in 2D handoff used on-demand targets. It completed two
full launch replays and two HDR-on, off, and on-again round trips. All
eight switch intervals met the app and CPU render budgets from toggle
through 250 ms after close. The first HDR switch held Settings open for
236–388 ms. The HDR return switches took 29–33 ms. The only presentation
gap above 9 ms in those eight intervals was 25.0 ms after closing in SDR
on the warm round trip, with a separately measured 56.05 ms surface span.
These samples use the existing handoff as a whole. Earlier measurements
also recorded CPU misses on its on-demand path.

#### Retained HUD lifecycle and HDR reversal stress

The fixed HUD is now created hidden at application startup. It is
revealed with the race and reused when the player returns to the menu
and launches again. Race-specific nameplates are created on the first
visible update of each race. The focused tests verified the retained
entity and visibility across the renderer wait, return, and relaunch.
The game suite had 341 passes, 18 ignored tests, and the same two
baseline menu failures.

Eight initial stress replays exercised the opt-in 2D handoff at
2880 × 1920, 100% scaling, fixed 120 Hz and 4× MSAA. Four turned HDR
on, off, and back on on consecutive updates before requesting Back.
Four reopened Settings between each switch and requested Back after
each change. The sample used fresh caches or ran with Mesa caching
disabled, with both Mailbox and FIFO. Every replay ended in the requested mode.

All 16 measured switch intervals met both app and CPU render budgets
through 250 ms after close. Wayland reported eight presentation gaps
above 9 ms, all after Settings closed. The longest separately recorded
surface span was 14.05 ms. The rapid reversals took 334–360 ms from the
first toggle to Settings closing.

Two native release replays of the integrated HUD verified that the same
entity survived cancellation, return to menu, and relaunch. One used
the regular HDR path with a fresh shader cache, and one used the 2D
handoff with caching disabled and a switch to a simulated Xbox controller
during the first launch. The highest app frame around the first
countdown was 6.09 and 5.58 ms respectively. The corresponding relaunch
windows peaked at 4.75 and 4.80 ms. A separate cache-disabled first-launch
menu frame earlier in descent reached 8.39 ms.

The regular HDR toggle reached 15.66 ms of CPU render readiness.
With the opt-in handoff the cache-disabled full replay reached 10.04 ms
while the preparation worker delivered the replacement target set.
The render frame measured 0.11 ms in surface preparation, 0.34 ms in
graph submission and had zero pending pipelines. Target installation
followed on a subsequent frame.

Four additional runs issued 15 or 16 toggle requests in 71–126 ms
before Back. Both final HDR and SDR were verified against the camera
and setting. The app stages all met budget. All four runs had CPU
render misses while Settings was open, 17 frames in total at
8.74–11.41 ms. Each had zero pending pipelines, at most 1.60 ms of
surface wait, and 0.26–0.38 ms of graph submission. The two bursts
ending in the original SDR mode installed no replacement targets.
None of the four bursts had an app or CPU render miss in the first
250 ms after close. The handoff remains experimental. The next
comparison can isolate preparation work across superseded requests.
Initial longer scripts reached a race-only harness assertion in
Settings and were excluded.

#### Coalescing HDR choices before target preparation

A disposable release build compared the current opt-in 2D handoff
with two ways to submit its HDR request. One waits for 150 ms without
an HDR input, with Back submitting immediately. The other submits only
on Back. The displayed preference and preference save still receive each
input. Both variants keep the existing protection for an in-flight
handoff and check that the final preference and camera agree. The
prototype logs allocation starts separately from installed targets.

The replays used native 2880 × 1920, 100% scale, fixed 120 Hz and
4× MSAA. The ordered driver issued each toggle after Settings input
and checked that the next update consumed it exactly once. An initial
unordered driver could deliver two activations to the same UI dispatch,
which correctly deduplicates presses for the same button. Those runs
were excluded.

| Burst and requested final mode | Current allocations / late CPU render frames | 150 ms quiet period | Apply on Back |
| --- | ---: | ---: | ---: |
| 20 toggles, SDR restored, fresh cache | 10 / 10 | 0 / 0 | 0 / 0 |
| 21 toggles, HDR applied, caching disabled | 11 / 11 | 1 / 1 | 1 / 1 |

The 20-toggle prototypes closed 1.82–2.03 ms after Back, compared with
17.57 ms in the control. The 21-toggle prototypes closed 324–356 ms
after Back, compared with 374 ms in the control. Each deferred HDR
switch still had a late render frame, at 11.85 and 12.54 ms. A cold
single toggle reached 12.19 ms in the control and 11.95 ms with the
quiet-period policy. Deferring a request removes repeated work while
editing, and the first necessary HDR allocation can still overlap an
over-budget render frame.

A 200 ms pause halfway through a FIFO burst separated the policies.
When the player returned to SDR, the quiet-period policy installed
HDR during the pause and installed SDR after Back. Settings closed
68.43 ms after Back, and the edit interval included a 12.55 ms CPU
render frame. Applying on Back started zero allocations, met both
CPU budgets and closed after 8.09 ms. When the final choice was HDR,
both policies prepared it once, and close took 310–325 ms.

With a 350 ms pause before Back in the cache-disabled Mailbox HDR case,
the quiet-period policy installed its targets about 178 ms before Back.
The destination scene still took about 358 ms after Back to render.
Close took 359 ms with early preparation and 354 ms with apply on
Back. Across these samples, applying on Back avoids preparing choices
the player reverses after a pause. The destination scene handoff and
contention during the one necessary allocation remain separate work.

The reused-cache runs in these two stress comparisons had Mesa shader
caching disabled because their cache path exceeded the symlink limit.

#### Applying HDR on Back and tracing the first real switch

The opt-in 2D handoff now applies the final HDR choice on Back.
Settings updates the displayed preference immediately. Reversing to
the active mode before Back can close without a render request.
The focused HDR tests passed for 20 and 21 edits, stale request
recovery, resize and the separate live handoff. The broader test run
reported the two known menu failures and two additional menu tests
that passed on a serial retry.

Thirteen native release replays completed at 2880 × 1920, 100% scale,
120 Hz and 4× MSAA with a fresh or locally seeded Mesa shader cache.
The two 20-edit reversals to the active SDR mode started zero
allocations and met both CPU budgets. Back closed in 2.39 and 8.85 ms.
The first reversal still displayed a 58.34 ms presentation gap.
The eleven SDR-to-HDR transitions each started one allocation on
Back. The corrected sample had two CPU render overruns at 12.16 and
12.76 ms, with no app overruns. Back to closed took 216–259 ms with
the seeded cache and 300–416 ms with a fresh cache.

Five Vulkan traces captured the allocation worker and render
preparation on the same switch. The worker allocated two 64 MiB blocks
and one 169.45 MiB block. While it allocated the largest block,
Bevy's view and previous-view uniforms, fog, clustered decals and
cluster bindings waited 1.83–3.86 ms in wgpu buffer creation. The
stack enters the same device allocator through staging or GPU buffer
creation. The render schedule was also parked while those systems
waited. The 8.76–10.92 ms from starting the allocation to collecting
the result spans more than one frame. The five traced replays met
the CPU render budget, while the timing-only replays still caught
the intermittent misses.

An initial reused-cache path exceeded the filesystem's symlink limit,
and the initial native trace was missing its profiler library. Those
runs were replaced with a locally seeded cache and a direct profiler
path. The cache-disabled 35.47 ms frame was observed near worker
completion. Its precise cause remains open. A further traced run
timed out before menu readiness and was excluded.

#### Animating the direct HDR cover with pre-uploaded frames

A disposable release probe reused the direct still presentation path
with a 24-layer spinner texture. It prepared all layer views and bind
groups after the first window present call. The direct path selected a
layer from real time at 48 Hz and submitted a single fullscreen draw.
It skipped the regular view preparation, buffer uploads and render
graph while the HDR worker had a target allocation in flight. After the
worker completed, the existing 2D handoff resumed and waited for the
destination scene. An otherwise identical one-layer still and the current
opt-in handoff provided controls.

Sixteen native release replays completed at 2880 × 1920, full scaling,
120 Hz and 4× MSAA. They included fresh and seeded shader caches,
both Mailbox and FIFO, a run through race launch and relaunch, and
two HDR-on, off, and on-again round trips. The 20-toggle reversal to
the original SDR mode started zero allocations and closed in 1.93 ms.

| Allocation-window result | Sample | Peak range or maximum | Over 8.33 ms |
| --- | ---: | ---: | ---: |
| Stock 2D cover, CPU render readiness | 4 replays | 11.75–12.94 ms per replay | 4 replays |
| Direct still, encode through present call | 4 frames | 5.63 ms maximum | 0 frames |
| Direct spinner, encode through present call | 20 frames | 8.82 ms maximum | 1 frame |

The direct rows exclude swapchain acquisition. All seven first-switch
spinner replays peaked at 5.37–6.76 ms per replay in the direct path.
The first switches in the two additional round trips peaked at
5.56 and 5.86 ms. The direct frames selected distinct layers across
the three switches in each round trip. Each brief allocation window
used a single spinner layer. Every stock control recorded a CPU render
miss near allocation. The spinner runs met the regular app and CPU
render budgets while returning to 3D and in the first 250 ms after
Settings closed. Surface waits and presentation gaps still appeared
in separate samples.

The cold repeat HDR-on switch had the 8.82 ms direct frame, made up
of 0.12 ms encoding, 2.25 ms submitting the draw and 6.45 ms in
the present call. The 6.32 ms native `vkQueueSubmit` inside
wgpu's presentation path overlapped a 6.39 ms `vkAllocateMemory`
call on the HDR worker for the 169.45 MiB block. The cold single-switch
trace also recorded a 5.32 ms `vkBeginCommandBuffer` overlapping
allocation. The prebuilt cover avoids scene buffer writes, and shared
driver work can still delay the draw or its presentation.

Spinner preparation coincided with 9.67–10.08 ms of render readiness
on the first tracked startup frame in three clean replays. The two
matched regular-cover samples measured 4.10 and 4.86 ms on that
frame. The prototype improves the allocation window and still
needs work on startup and the native submission tail.

#### Shader cover and a one-time multisampled HDR target reservation

A disposable release comparison replaced the spinner texture array
with a fullscreen shader. The shader derives its phase from the draw's
instance index. The prototype queues its pipeline after the initial
present call. During allocation it follows the same direct cover path,
with a single draw and no texture or animation buffer upload.

The reservation variant creates only the 4× multisampled HDR color
target before the first present in an SDR launch. The first matching
HDR request consumes it, with viewport size, sample count and render
device checked. It still creates the two single-sample HDR targets on
demand. The second HDR-on switch after returning to SDR uses the
ordinary allocation path.

Sixteen native release replays completed at 2880 × 1920, 100% scale,
fixed 120 Hz and 4× MSAA. The sample includes a shader-cache seeding
run, two pre-uploaded spinner controls, fresh and seeded Mailbox
round trips, a traced cold pair, a cold FIFO pair, and one full
launch and relaunch.

Queueing the shader pipeline took about 0.004–0.010 ms. In the clean
Mailbox controls, the first tracked render frame took 4.04–5.42 ms
with the shader and 9.19–10.22 ms with the pre-uploaded spinner.
The earlier texture preparation itself took 4.90–5.54 ms in the
matched cold and seeded samples. The shader used different phases
on consecutive direct draws in multiple allocation windows.

| Four clean Mailbox round trips per policy | Shader, on demand | Shader, one target reserved |
| --- | ---: | ---: |
| First present, fresh cache | 341–363 ms | 322–348 ms |
| First present, seeded cache | 278–284 ms | 278–287 ms |
| Resident graphics memory before Settings | 550.2–551.1 MiB | 700.7–720.1 MiB |
| First HDR switch, peak direct work per run | 2.47–5.84 ms | 2.60–2.81 ms |
| Repeat HDR switch, peak direct work per run | 3.87–5.45 ms | 4.11–4.86 ms |

Direct work measures encode, submit and present call time separately
from surface acquisition. Reservation itself took 3.21–3.80 ms
before first present in the matched runs. The first-present samples
varied across launches. By the return to SDR, resident memory had
converged to 624–625 MiB in both groups.

The native trace confirmed that the reserved first switch allocated
the two 64 MiB blocks and reused the preallocated 169.45 MiB
multisample block. Both repeat switches allocated the 169.45 MiB
block, at 3.27–3.42 ms. The cold FIFO pair confirmed the reserve
was consumed once and added 169.4 MiB before Settings. Both policies
met the measured app and CPU render budgets around the three switches.
No direct frame in this comparison reproduced the earlier 8.82 ms
outlier. Separate Wayland gaps and surface waits still appeared,
including in the first 250 ms after close. These runs show a smaller
first-switch allocation workload in exchange for startup work and
memory, with the repeat switch following the original allocation path.

#### Procedural cover with on-demand allocation

The opt-in Linux HDR handoff queues the direct spinner pipeline after the
first present. While a replacement is allocating, the spinner draws in a
small square viewport with no upload or intermediate render target.
Extraction, asset preparation and cleanup keep running. The ordinary 2D
cover handles window changes and resumes while the destination camera
warms. The game does not reserve HDR targets at launch.

Ten native release replays completed at 2880 × 1920, fixed 120 Hz, 100%
scale and 4× MSAA. Two covered cold and warm menu-to-race launch and
relaunch flows. A 20-toggle burst ending in the starting mode closed
without an allocation. The seven round trips exercised HDR on, off, and
on again. Across 24 spinner draws, encode, submit and present took at most
8.10 ms, with 0.09 ms of acquisition on that draw. Those spans exclude
render-schedule work before the draw. Three native traces showed
5.43–6.24 ms Vulkan submissions overlapping 6.00–6.95 ms allocations of
the 169.45 MiB multisampled HDR block.

One warm round trip logged 9.55 ms on the app thread during a repeat
switch, including 7.98 ms in PostUpdate. All presentation intervals
during that switch stayed at 120 Hz. The cache-seeding run, which
overlapped the game test suite, logged 13.69 ms of render readiness
after a repeat close, with 11.84 ms in graph submission. Neither
slow frame recurred in the two final timing replays. One separate
58.33 ms display gap coincided with a 54.66 ms surface acquisition
wait. The direct spinner reduces drawing work during allocation,
and the timings leave little margin for rare queue waits.

#### Repeated HDR switches at 120 Hz

Thirty isolated release replays switched from SDR to HDR, back to SDR,
and on to HDR again. Fifteen interleaved controls toggled away from and
back to SDR in Settings before closing. The fullscreen Mailbox runs used
2880 × 1920, fixed 120 Hz, 100% scale and 4× MSAA. Half of the round
trips traced Vulkan calls. The other half collected CPU timings and
Wayland feedback. Every close was measured through 250 ms after Settings
closed.

| Close | Runs | Median / p95 / peak spinner draw | App overruns | Normal render overruns | Surface waits over 8.33 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Same-mode SDR control | 15 | — | 0 | 0 | 0 |
| First HDR | 30 | 5.99 / 6.36 / 6.74 ms | 0 | 0 | 1 |
| Back to SDR | 30 | 0.25 / 0.30 / 0.42 ms | 0 | 0 | 1 |
| Repeat HDR | 30 | 5.90 / 6.73 / 8.18 ms | 1 | 1 | 4 |

The direct timings measure encode, submit, and present. The worst repeat
draw took 8.27 ms including acquisition. The capture began timing the
direct frame at acquisition. The one slow app frame took
9.14 ms, including 8.10 ms in PostUpdate, during allocation and a 6.24 ms
native queue submission on another thread. The 8.47 ms normal render
frame occurred 172 ms after another close, with 0.29 ms of surface wait
and 3.17 ms of graph submission. Three display intervals of 58.33–75.00
ms coincided with 55.10–58.12 ms surface waits after close.

All 15 traced direct draws of at least 4 ms overlapped a native queue
submission and the worker's 169.45 MiB allocation. On the first HDR
switch, the large allocation started 3.33–4.57 ms after the request,
after two 64 MiB allocations, and took 6.03–6.89 ms. Repeat switches
usually reused one 64 MiB block and reached the large allocation
earlier. The traces identify the overlap and the native call containing
the wait. The driver's synchronization primitive remains unknown.

#### Allocating the multisampled HDR target first

A disposable release build compared the existing allocation order
with preparing the same multisampled HDR target ahead of the two
single-sample targets. Twelve matched round trips per order included
fresh and seeded caches, with eight pairs traced at the Vulkan level.
The probe also measured the full render schedule through direct
presentation, with swapchain acquisition timed separately.

| Switch | Existing order, peak readiness | Multisampled target first, peak readiness |
| --- | ---: | ---: |
| First HDR | 12.87 ms, 1 of 12 over budget | 11.07 ms, 1 of 12 over budget |
| Back to SDR | 3.39 ms, 0 of 12 over budget | 3.39 ms, 0 of 12 over budget |
| Repeat HDR | 10.10 ms, 2 of 12 over budget | 7.39 ms, 0 of 12 over budget |

The large-first traces started the 169.45 MiB allocation within
0.13–0.27 ms of the worker request. The first HDR draw peaked at 2.24
ms through presentation, down from 4.35 ms with the existing order.
The full first-switch frame still overran. In the slowest control, the
draw took 0.45 ms of the 12.87 ms frame. Symbolized mutex waits before
the draw went through Bevy's GPU image preparation and PBR light
preparation, both creating staging buffers on the same device during
the worker's allocations. The large-first replay still had those
waits, including about 5 ms in image staging. In the earlier 30-cycle
sample, the 9.14 ms app frame spent about 6.84 ms parked in Bevy's
multithreaded schedule while allocation and submission overlapped.

One of eight additional same-mode HDR closes reached 8.88 ms of
normal render readiness after close. The large-first path also had
one 8.41 ms normal-render frame after a repeat close. Those frames
sit outside the direct spinner interval. The allocation order stays
in the disposable probe. The narrower follow-up is to use Bevy's
upload budget to queue asset uploads during the direct spinner and
defer 3D light preparation for those covered frames.

#### Deferring uploads and 3D light preparation during the spinner

A release probe selected the spinner before asset preparation. The
upload variant gave Bevy a zero upload budget on spinner frames so
sized assets went through the existing retry queue. The light variant
skipped PBR light preparation only while the spinner presented. The
four modes shared the same build, instrumentation, and on-demand
HDR target allocation order.

Eight matched groups completed fullscreen Mailbox at 2880 × 1920,
fixed 120 Hz, 100% scale and 4× MSAA. Four groups used fresh caches
and four used seeded caches. Four groups also traced Vulkan calls.

| Spinner work deferred | First HDR readiness, median / peak | Repeat HDR readiness, median / peak | HDR switches with a spinner frame >8.33 ms |
| --- | ---: | ---: | ---: |
| Neither | 7.78 / 8.42 ms | 7.15 / 8.19 ms | 1 of 16 |
| Uploads | 7.22 / 8.22 ms | 8.83 / 10.04 ms | 7 of 16 |
| 3D light preparation | 7.79 / 8.89 ms | 6.22 / 7.29 ms | 1 of 16 |
| Both | 4.96 / 7.58 ms | 4.83 / 6.01 ms | 0 of 16 |

These are full render-schedule measurements through presentation,
excluding swapchain acquisition. All 32 SDR spinner intervals also
met this budget. Deferring both improved the paired median by 2.77 ms
on first HDR switches and 2.30 ms on repeat HDR switches. The upload-only
10.04 ms frame included 1.94 ms waiting in PBR light staging while the
worker allocated 64 MiB, followed by a 5.67 ms submit span while the
worker allocated the 169.45 MiB block.

An upload was queued during the first switch of every combined run.
All first five normal render frames after every spinner stayed within
budget, across all four modes. The combined mode's peak in those five
frames was 3.84 ms. After Settings closed, one combined repeat switch
had a 16.61 ms readiness frame 32.81 ms after close. Its graph submit
span was 13.38 ms. That repeat switch had zero deferred images, and the
native trace showed no overlapping target allocation. The earlier
same-mode HDR control also had a late menu frame after close. The
remaining after-close stall needs a separate explanation.

The combined probe also completed fresh- and warm-cache race launch
and relaunch. A rapid 20-toggle reversal to the original mode started
zero target allocations. The comparison stayed in the replay build.

#### Integrating the spinner deferrals and comparing menu returns

The opt-in HDR path now selects the spinner before Bevy prepares assets
and views. While it draws directly to the window, the asset upload
budget queues sized assets for retry and PBR light preparation waits
for the next regular frame. Bevy still processes asset removals during
spinner frames. The ordinary rendering path resumes the configured
upload budget on extraction.

Sixteen native release sessions started in SDR, switched HDR on, off,
and on again, then opened and closed Settings without changing HDR.
The paired close used the same window and graphics device. Four more
sessions started directly in HDR and served as same-mode controls.
All used 2880 × 1920, 100% scale, fixed 120 Hz, fullscreen Mailbox and
4× MSAA. Eight paired sessions and two separate controls traced Vulkan.

| Settings close | Sessions | Peak spinner readiness | Peak render readiness in first 250 ms | Late render frames / late app frames in first 250 ms |
| --- | ---: | ---: | ---: | ---: |
| First HDR switch | 16 | 5.74 ms | 12.40 ms | 1 / 1 |
| Return to SDR | 16 | 3.03 ms | 5.66 ms | 0 / 0 |
| Repeat HDR switch | 16 | 5.51 ms | 7.64 ms | 0 / 0 |
| Same HDR, paired | 16 | — | 7.84 ms | 0 / 1 |
| Same HDR, started in HDR | 4 | — | 6.56 ms | 0 / 0 |

Readiness excludes swapchain acquisition. The 12.40 ms frame occurred
26.75 ms after the first cold HDR close in a timing-only replay. It
spent 8.54 ms in the graph submit span with zero pending pipelines.
The paired same-mode close had a 9.38 ms app frame with 8.86 ms in
PostUpdate, even though it issued no HDR request. Another first switch
had a 13.49 ms app frame with 12.80 ms in PostUpdate. The return-to-menu
app outliers can occur independently of the allocation. The exact
cause of the render outlier within graph submission remains open.

The two longest presentation gaps accompanied surface acquisition waits
of 64.14 ms after a first switch and 61.64 ms after a repeat switch.
Render readiness for those frames was 5.02 ms and 3.31 ms respectively.

The integrated path also completed fresh- and warm-cache race launch
and relaunch. A 20-toggle reversal to the original setting started
zero target allocations. A same-mode close with the HDR experiment
disabled completed through the ordinary renderer. A separate Vulkan
trace confirmed Bevy held one image for two spinner frames, then
recorded a texture copy on the first normal frame.

#### Timing command-buffer finishing on return from Settings

Twelve matched release pairs at 2880 × 1920, fixed 120 Hz, 100% scale,
and 4× MSAA ran first HDR, SDR, repeat HDR, and three same-mode HDR
closes in each session. The stock arm retained Bevy's submission path.
The diagnostic arm timed the same pending-buffer finish and queue submit
API calls in an added ECS system just before stock submission, which
then found an empty batch. This changes scheduling. Both arms recorded
app PostUpdate and the first 250 ms of menu frames after each close.
Six pairs also recorded native Vulkan calls and thread waits.

| Return | Stock render readiness p95 / peak | Diagnostic render readiness p95 / peak | Diagnostic finish p95 / peak | Diagnostic queue submit p95 / peak |
| --- | ---: | ---: | ---: | ---: |
| First HDR | 5.90 / 10.31 ms | 6.16 / 7.70 ms | 1.32 / 3.34 ms | 1.48 / 2.16 ms |
| Repeat HDR | 5.85 / 12.54 ms | 5.96 / 7.75 ms | 1.04 / 3.43 ms | 1.46 / 2.12 ms |
| Same HDR | 5.88 / 7.58 ms | 5.84 / 7.64 ms | 0.89 / 3.32 ms | 1.45 / 2.04 ms |

Readiness excludes surface acquisition. The two stock overruns
occurred 28.67 ms after a first HDR close and 46.79 ms after a repeat
close, with 7.40 and 8.71 ms in the broad graph submission span.
Both came from timing-only sessions. The diagnostic arm had zero
render overruns across 2,720 samples, compared with two across 2,713
stock samples. HDR PostUpdate p95 was about 0.9–1.0 ms higher in the
diagnostic arm. Its one 8.68 ms app frame spent 6.08 ms in PostUpdate.
The main thread spent 2.23 ms parked inside Bevy's multithreaded ECS
executor during that span. Text measurement, layout and UI text
together took about 0.92 ms.

Six additional stock replays used only Wayland feedback and a trace
of longer app- and render-thread waits. One warm first HDR return
reached 12.59 ms of readiness, with 8.75 ms in graph submission.
The render thread parked for 1.78 ms inside
`PendingCommandBuffers::finish`. The app thread separately parked
for 5.44 ms in pipelined extraction, overlapping about 4 ms of the
graph submission span. These waits run on different threads. The
finish stack identifies part of the frame delay, and the remainder
of the submission spike is still unaccounted for. The detailed
submission path stayed in the disposable build.

In the twelve Vulkan-traced sessions, individual native queue submit
calls within the return graph spans peaked at 0.83 ms, and individual
command-buffer end calls peaked at 0.082 ms. The three late stock
render samples came from the timing-only or wait-only arms, so those
native call bounds apply to the Vulkan-traced sample. The diagnostic
arm sometimes parked the render thread in the graph executor while
the added submission system ran on a worker. This reinforces the
need for a stock-path comparison before changing submission.

#### Inline command-buffer finishing at the stock submission point

A disposable build patched the pinned Bevy render crate at
`PendingCommandBuffers::finish`. Both modes used the stock submission
system in its existing schedule. During the menu-return window the
inline mode finished each encoder on the render thread in original
submission order. The control used Bevy's parallel finish path. The
timer bracketed the finish call in both modes.

Twelve matched pairs used native 2880 × 1920, 100% scale, fixed 120 Hz,
fullscreen Mailbox and 4× MSAA. Each session switched HDR on, off, and
on again, and then closed Settings three times while staying in HDR.
Each pair matched shader-cache and tracing conditions. Six pairs
traced Vulkan calls, and six used a lighter thread-wait trace.
Timings cover the first 250 ms after close.

| Return | Parallel finish p95 | Inline finish p95 | Parallel readiness p95 / peak | Inline readiness p95 / peak |
| --- | ---: | ---: | ---: | ---: |
| First HDR | 1.43 ms | 2.24 ms | 6.75 / 9.02 ms | 7.52 / 16.11 ms |
| Return to SDR | 0.83 ms | 1.49 ms | 4.89 / 6.42 ms | 5.30 / 6.38 ms |
| Repeat HDR | 1.00 ms | 1.99 ms | 6.60 / 8.61 ms | 7.33 / 8.40 ms |
| Same HDR | 0.95 ms | 1.93 ms | 6.47 / 8.67 ms | 7.25 / 9.13 ms |

Readiness excludes surface acquisition. Inline finishing raised the
median finish time in all 12 pairs for each transition. The parallel
arm had 6 over-budget render frames in 2,656 samples, while the inline
arm had 16 in 2,544 samples. Inline lowered the paired median app
PostUpdate p95 by 0.32–0.37 ms across the four transitions. The sampled
main app schedules all met the budget in both arms.

The Vulkan traces verified the change in execution. All 61,798 sampled
native command-buffer end calls in the inline return spans ran on the
render thread. The parallel spans also recorded calls on the compute
pool and the app thread. The worst inline frame spent 11.73 ms in
finishing. Another 14.76 ms frame spent 10.46 ms in finishing a batch of
13 pending buffers. In that traced frame the longest individual native
command-buffer end and queue submit calls took 0.004 ms and 0.29 ms,
respectively. The app thread spent 12.35 ms waiting for pipelined
extraction during that frame, outside the PostUpdate timing. Running
the batch inline reduced typical app PostUpdate time and increased
render latency. The parallel finish path remains in
the game.

#### Native HDR menu and race baseline

Release replays used the committed game, native 2880 × 1920, 100%
scale, fixed 120 Hz, fullscreen Mailbox, HDR active at launch and
4× MSAA. The driver followed the same Freeplay menu route with six
AI cars and ordinary race seeds. Audio was muted. Eight lightweight
CPU and presentation runs covered launch, countdown, two seconds of
driving, pause, menu return, relaunch and another three seconds of
driving. Four GPU timestamp runs used that route. Two additional
GPU runs held the accelerator for eight seconds in one race.
Each group included fresh and seeded shader caches.

| Stage | App overruns in eight lightweight runs | Render readiness overruns in eight lightweight runs | GPU overruns in six timestamp runs |
| --- | ---: | ---: | ---: |
| First two seconds of the ready menu | 59, peak 12.28 ms | 254, peak 20.23 ms | 279 / 997 |
| Race launch and relaunch | 1, 10.04 ms | 1, 17.78 ms | 0 / 1,058 |
| Countdown | 1, 10.00 ms | 7, peak 17.56 ms | 10 / 3,111 |
| Driving | 1, 14.44 ms | 4, peak 14.33 ms | 9 / 3,901 |
| Opening pause | 6, peak 10.81 ms | 0 | — |
| Menu after return | 1, 8.83 ms | 11, peak 15.73 ms | 0 / 211 |

The first visible frame took 300–386 ms in seven lightweight runs
and 773 ms in one cold run. The ready-menu marker followed at
1.15–1.42 seconds. The readiness estimates exclude swapchain
acquisition. Acquisition during driving reached 60.94 ms in the
lightweight runs. These waits and presentation gaps were counted
separately from app, render, and GPU work. GPU timestamps arrived
asynchronously, so the GPU counts omit samples near phase boundaries.

The ready menu was the most repeatable hotspot. Among GPU samples
bracketed by stable memory-clock readings, 187 of 212 samples at
1600 MHz exceeded 8.33 ms, compared with zero of 564 at 2800 MHz.
The same comparison in the lightweight CPU runs found 149 of 517
late render-readiness samples at 1600 MHz and zero of 588 at
2800 MHz. The clock readings were observational, with other startup
activity sharing the same window.

Pause opening had late app frames in six of eight lightweight runs.
The 10.81 ms frame included 8.36 ms of PostUpdate and 5.15 ms in the
final UI text span. The 14.44 ms driving app outlier included 9.33 ms
in that same text span. These are wall times and can include scheduler
waits. Two further native replays captured 3.62–3.78 ms parked in
Bevy's render scheduler in their slowest early menu frames. A
12.64 ms return frame spent 7.54 ms in that scheduler. Those stacks
locate waits without identifying which render system delayed them.

#### Diagnosing the early menu and race return

Four additional cold and warm release replays used the same route.
Two kept GPU timestamps off and bracketed Bevy's render stages while
recording thread waits. The other two also recorded the largest GPU
passes for frames that exceeded the interval. The game paths and
graphics settings matched the baseline.

The first ready-menu window recorded 140 late render-readiness samples
across the four runs. Per-run median time in Bevy's Prepare stage for
those samples was 4.54–5.24 ms. This stage prepares GPU resources and
bind groups and includes any waits between its systems. Asset
preparation medians were 0.18–0.31 ms. The largest isolated early-menu
outlier reached 22.73 ms, with 7.87 ms across mesh preparation, view
creation and specialization, and another 9.53 ms in graph submission.
That frame had zero extracted images, meshes, or pending pipelines.

In both GPU traces the ground-field pass was the largest timed pass in
all 102 over-budget early-menu GPU samples. Its median was about
1.95 ms and its maximum was 2.09 ms. Upscaling and tonemapping also
contributed about 1.13 ms and 0.96 ms respectively in the cold trace.
The other passes still contribute to the frame budget, so removing
ground work is a candidate experiment.

After returning from a race, two frames arrived with 157 extracted
meshes and one image. Their asset-preparation spans took 5.52 and
7.50 ms, with total readiness of 9.01 and 10.69 ms. A different
return frame reached 14.58 ms, mostly in the 11.65 ms graph
submission span, with zero extracted assets. Reusing prepared menu
meshes targets the repeatable asset work. The submission outlier
remains separate. The profiling changes stayed in the trace build.

#### Ground material and render preparation on first preview

Twenty native release replays of `cc22d77` compared the existing lit
ground field with its `StandardMaterial::unlit` flag enabled. The field,
skirts, texture, fog configuration, painter order and scene install
path were identical. The runs used 2880×1920 at fixed 120 Hz and 100%
scale, with HDR, 4× MSAA and fullscreen Mailbox. Six matched pairs
collected GPU timestamps and four pairs ran without GPU queries. Each
group included fresh and seeded shader caches. The two-second window
starts at the app's preview-ready marker and ends at Settings opening.
The replays exited after closing Settings in the same display mode.

| Bracketing memory clock | Material | Ground GPU median | Whole GPU median / p95 | GPU samples over 8.33 ms |
| --- | --- | ---: | ---: | ---: |
| 1600 MHz | Lit | 1.94 ms | 9.00 / 9.34 ms | 274 / 274 |
| 1600 MHz | Unlit | 2.22 ms | 9.27 / 9.68 ms | 201 / 201 |
| 2800 MHz | Lit | 1.30 ms | 6.40 / 6.76 ms | 0 / 325 |
| 2800 MHz | Unlit | 1.47 ms | 6.52 / 6.89 ms | 0 / 427 |

GPU results trim the first 250 ms and last 100 ms of the window
and include samples with a measured ground draw above 0.1 ms.
Clock groups require matching sysfs readings bracketing the sample by
at least 140 ms on either side. The clocks varied naturally, including
how long each run stayed at 1600 MHz. In five pairs with at least ten
such lower-clock samples per variant, unlit increased the median field
cost by 0.26–0.30 ms and whole-frame cost by 0.22–0.33 ms. The other
unlit run had six eligible samples. The unlit material stayed in the
probe.

All six fresh-cache GPU runs first recorded a substantive ground draw
135–355 ms after the app's ready marker, including 135–306 ms with
the existing material. All six seeded-cache runs recorded it before
that marker. In the longest case, the ground pass timed near zero
until the remaining pipelines cleared, when it reached 2.26 ms. The
marker follows the app's `PreviewStatus::Ready`, which this revision
sets at scene install. The timing shows a gap between that status and
the ground reaching the GPU on cold starts. The replays did not
capture screenshots or exercise the in-progress renderer readiness
changes in the working tree.

In the eight runs without GPU timestamps, CPU render readiness
exceeded 8.33 ms on 139 of 881 lit samples and 155 of 878 unlit
samples. The respective p95s were 9.00 and 9.01 ms. Of the 294 late
samples, 288 spent the largest share of Bevy's `Prepare` stage in
the initial `PrepareResources` span, with a median share of 66%.
That span took a median of 3.67 ms lit and 3.44 ms unlit. Batch/write
medians were 0.48–0.51 ms, collect/flush 0.43–0.44 ms, and bind
groups 0.57–0.72 ms. All of those late frames had zero newly extracted
meshes and images, and 286 had zero waiting pipelines. The spans
include scheduler waits between their boundaries. A per-system
resource trace can distinguish recurring work from those waits.

#### Cold preview reveal and menu MSAA headroom

A release snapshot of the working-tree preview acknowledgement and
rendering changes ran at 2880×1920, 100% scale, fixed 120 Hz, HDR and
fullscreen Mailbox. Three fresh-cache 4× MSAA runs captured the first
frame after the cover cleared. All three showed the ground, roads and
scenery together, and the GPU had already drawn the ground before
uncovering in each run. The first captured covered frame was black in
all three. The timestamp of the first presented buffer therefore does
not establish when the loading UI first became visible. Capture added
large readback and encoding outliers, so those runs were excluded from
the pacing comparison.

Eighteen timing replays varied only the MSAA preference. Each sample
count used two cold and one warm GPU run, plus two cold and one warm
CPU run without GPU timestamps. Three extra launches seeded the warm
shader cache. These replays ended on the main menu. The table covers
the first two seconds after the preview was uncovered, excluding the
first and last 50 ms for asynchronous GPU timings.

| Preview sampling | CPU render readiness p95 | CPU render samples over 8.33 ms | Whole GPU p95 | GPU samples over 8.33 ms |
| --- | ---: | ---: | ---: | ---: |
| 4× MSAA | 5.03 ms | 0 / 730 | 6.79 ms | 1 / 689 |
| 2× MSAA | 4.83 ms | 0 / 937 | 5.22 ms | 0 / 778 |
| MSAA off | 3.98 ms | 0 / 1,235 | 4.47 ms | 0 / 987 |

The 4× GPU outlier took 9.31 ms. The 4× measurements were bracketed
by stable 2800 MHz memory-clock readings after reveal. These runs did
not reproduce the previous 1600 MHz post-reveal period. The MSAA
comparison shows available GPU headroom on this display, but it does
not establish the cost at the lower clock or justify changing the
current default. Wayland presentation intervals were measured separately.

In the three 4× CPU timing runs, the first buffer was presented
284–294 ms after launch. The complete preview appeared at
1.26–1.27 seconds with a fresh cache and 0.78 seconds with a warm
cache. Five render-readiness overruns occurred between first present
and uncovering, peaking at 14.15 ms. Two included 159 extracted meshes
and two images, with 6.46 and 7.74 ms in asset preparation. A different
12.06 ms frame had no extracted assets and spent 5.62 ms in graph
submission with 20 pipelines pending. The post-reveal resource
preparation overruns from the earlier baseline did not recur. The
measured startup work still matters while the cover is on screen.
The replay and captures stayed in the isolated release build.

#### Loading panel submission and preview mesh upload

At startup, the configured scene camera submits the loading panel before
the preview publishes its prepared track. The worker merges static opaque
artwork into 256 m cells for the preview and collapses vertices with
identical attributes. Triangle order and material and layer boundaries
are retained. The ordinary direct race preparation keeps 64 m cells.
Offline launches that reuse the preview keep its prepared geometry.
Relief reordering updates its indices in the existing allocation.

The native A/B used HDR and 4× MSAA at 2880×1920, fixed 120 Hz, and
100% scale. The control used 64 m preview cells with no loading-frame
gate or vertex deduplication. Each variant ran four fresh-cache CPU timing
replays, one fresh-cache GPU timing replay, two fresh-cache screenshot
replays, and a warm race launch. The timing replays excluded screenshot
readback. Both retained the existing renderer acknowledgement before
uncovering the preview.

| Four CPU runs per variant | Control | Loading panel and compact preview |
| --- | ---: | ---: |
| Extracted meshes on logged initial upload frames | 159 | 65 |
| Asset preparation on those frames | 4.72–6.89 ms | 3.52–6.55 ms |
| Render readiness on those frames | 8.11–11.21 ms | 7.55–10.40 ms |
| Render readiness p95 before reveal, after first present | 5.21 ms | 4.86 ms |
| Render readiness overruns before reveal | 3 | 7 |
| Render readiness overruns in the two seconds after reveal | 0 | 2 |

The p95 improvement came with worse isolated readiness outliers. The
largest covered frame reached 20.56 ms, including 7.16 ms in view
preparation and 8.47 ms in the subsequent Prepare stage. It spent 0.15
ms in asset preparation. We still upload the compact meshes on the
render path, and two of the logged upload frames exceeded 8.33 ms.

The earliest screenshot was black in both variants. A later captured
loading panel preceded the complete reveal. Time to the first visible
loading panel remains unverified. In the timing
runs the first presented buffer was 300–304 ms after launch with the
control and 304–319 ms with the change. An intermediate 2D-camera
experiment caused 43–114 ms readiness spikes when activating the 3D
camera and was discarded. The retained path uses the configured scene
camera throughout. A loading status label was added after these replays.

Both warm race launches completed. GPU p95 across eight seconds of
driving was 6.97 ms in the control and 7.04 ms with compact meshes
reused from the preview. Six candidate GPU samples exceeded 8.33 ms,
compared with one in the control. This pair covers a single track.

#### Startup before presentation, HDR edits, and race return

Forty-two native release replays covered the first menu, Settings, and
the offline race lifecycle at 2880×1920, fixed 120 Hz, 100% scale, and
4× MSAA. Settings and race measurements used Mailbox. The startup
comparison included Mailbox and the default FIFO for each treatment.
The fixtures validated HDR and sample count at entry to the relevant
scenes. App work, CPU render readiness, asynchronous GPU timestamps,
swapchain acquisition and Wayland presentation were recorded separately.

**Startup.** A probe rendered into the first acquired window texture and
withheld presentation until the renderer acknowledged the complete
preview. It used the configured HDR/4× camera throughout. The original
path presented its first buffer in 315–380 ms. Withholding alone moved
the 65-mesh upload before presentation and first presented at
1.87–2.07 seconds. Waiting for the hidden GPU work between frames,
with a final drain before presentation, reduced that to 1.12–1.16 seconds.
The CPU-only paced replays had zero visible render overruns across 399
samples. The two GPU timestamp replays still recorded two CPU render
overruns in 404 visible samples and four GPU overruns in 324 samples,
peaking at 10.96 ms on the GPU. Presentation gaps also remained,
particularly with FIFO. The startup probes stayed in the replay build.

**Settings.** Applying only the final default HDR choice on Back is in
`424b326`. A matched cold test with 20 edits returned to the original
mode and changed the camera zero times. The 21-edit test changed the
camera once. The old immediate path changed it 20 and 21 times and had
two render-readiness overruns while editing in each run, peaking at
18.82 ms. The deferred path met the readiness budget during editing in
both runs. The real switch still produced a 12.01 ms render frame after
close. Two warm visible closes in the deferred path reached 11.14 and
19.25 ms. The opt-in 2D cover met the app, render and GPU budgets after
the four closes in one warm run, with separate overruns during editing
in the cold burst runs. The cover remains opt-in.

**Race return and pause.** Four initial lifecycle replays all uploaded
63 meshes on return. Asset preparation took 7.76–13.99 ms and
readiness was 10.44–18.45 ms on those frames. Two later matching
controls reproduced both the upload and the pause-open hitch.
In cold and warm fixture replays, retaining the 48 static opaque meshes
left 15 fresh meshes on return. The remaining upload took 6.99–8.32 ms
and frame readiness was 10.96–12.82 ms. Preparing the pause text during
race setup removed the pause-open app overrun in both runs and
introduced a 9.51–10.06 ms app frame in countdown. Neither race probe
met the visible-frame requirement. The next distinct changes to test
are retaining the rest of the static stage and reusing prepared pause
UI across visibility changes.

#### Reusing the entire stage on offline race return

A matching offline grid carries the whole stage through the race. The
menu removes the race cars, resets finish indicators, restores the
preview camera and sky, and instantiates the menu car. Reuse requires
the original loaded stage revision. Selecting a different stage or
reloading the same asset takes the normal build path.

Four matched release pairs covered launch, pause, return and relaunch
on Stage 1 at 2880×1920, 100% scale, HDR, 4× MSAA and fixed 120 Hz
with fullscreen Mailbox. Each side had two fresh-cache and two
seeded-cache runs. Two pairs ran without GPU queries. The discard
control differed only in whether the stage survived the return.

| From Return through 250 ms after preview ready | Discard stage | Reuse stage |
| --- | ---: | ---: |
| Return request to preview ready | 156–230 ms | 30–33 ms |
| CPU render readiness over 8.33 ms | 3 / 241 | 0 / 149 |
| Peak CPU render readiness | 14.38 ms | 6.32 ms |
| GPU duration over 8.33 ms after preview ready | 0 / 50 | 0 / 50 |
| Peak GPU duration in that sample | 7.34 ms | 6.39 ms |

Three discard runs logged the 63-mesh upload. The fourth logged a
10.89 ms readiness frame with zero extracted assets and 8.70 ms in
graph submission. The reuse runs reclaimed the original stage and had
no render-readiness samples at the 7 ms threshold for mesh-upload
logging. One warm reuse run still had an 8.53 ms app frame, including
2.14 ms in the state transition and 3.68 ms in PostUpdate. Wayland
intervals above 12 ms occurred seven times on the control and once on
reuse, over windows of different lengths.

#### Preparing the pause overlay at startup

The pause backdrop and its label entities already survive between
pauses. The labels start empty, and opening Pause writes the full
Controls guide even though its node has `Display::None`. Bevy's
text measurement system still handles changed text on that node.
The pause navigation buttons use a separate path that recreates
them when the page opens.

The release replay launched Stage 1 and opened and resumed Pause
three times at 2880×1920, 100% scale, HDR, 4× MSAA and fixed 120 Hz
with fullscreen Mailbox. Each variant in the CPU-only comparison
ran once with a fresh shader cache and once with a warm one. The
overlay probe seeded the offline title, status, and resume hint on
the initial app frame and skipped the guide text while its page
was hidden. The button probe kept the offline button tree laid out
and activated it only when Pause opened.

| CPU-only comparison | First pause app frames over 8.33 ms | Over-budget app time |
| --- | ---: | ---: |
| Control | 2 / 2 openings | 9.62–10.28 ms |
| Retain buttons | 2 / 2 openings | 8.90–10.10 ms |
| Prepare overlay | 0 / 2 openings | — |
| Prepare overlay and retain buttons | 0 / 2 openings | — |

The four slow frames had 3.76–5.09 ms in final UI text
preparation. The four prepared-overlay runs also stayed within
the app and CPU render budgets from Start Race through countdown
and across the later pause and resume windows. The extra text work
was visible in the first app frame, before the first presentation.
Render-readiness overruns after first presentation still occurred
during startup, with or without the pause preparation.

Two more fresh/warm pairs with GPU queries reproduced the result.
The controls took 9.32–9.33 ms on first pause. The prepared-overlay
runs had zero app or CPU render overruns through countdown or in
any of the six pause and six resume windows. Their 220 GPU samples
across those pause and resume windows peaked at 7.44 ms. The warm
trial still had a 16.67 ms Wayland interval on one resume.
A fresh-cache trial also had a 12.51 ms CPU render readiness frame
during startup, including 9.65 ms of graph submission with
18 pending pipelines. That frame preceded the race launch.

The probe covers the ordinary offline pause and resume path using
keyboard input. It defers the Controls guide until requested, so
the first Controls visit, controller prompts, and online pause
still need validation before adopting the probe as game behavior.

#### Retained pause pages and native transition recheck

The game now lays out both pause pages before the first visible
frame. The Controls guide and button hints have fixed versions for
keyboard, Xbox, PlayStation, Nintendo and generic controller prompts.
Opening the pages or changing the active prompt style reveals the
prepared labels. The multiplayer integration test opens Controls as a
spectator and verifies the race continues advancing through Pause,
Controls, Back and Resume.

A release replay on the same 2880×1920, 120 Hz, HDR, and 4× MSAA
display exercised keyboard Pause, Controls, Back and Resume, then
opened the same pages using a newly connected simulated Xbox pad.
The replay verified all input-guide layouts at the first menu and the
correct visible guide on both visits. The cold FIFO and warm Mailbox
controls had 10.71 and 11.22 ms app frames on the first controller
input, of which 6.16 and 6.72 ms were in final text preparation.
The other changed labels included the 15 px Resume and Settings
captions and the 18 px compass caption. One trace showed the compass
font switching one frame ahead of its glyph string. Preparing those
sizes before the first frame eliminated the app overrun in both
matching trials. The compass text now updates before font selection.
Four release replays of the integrated fix covered keyboard-first and
Xbox-first visits, checked the selected font and visible guide, and
recorded zero app overruns in Pause, Controls, Back or Resume. One
separate warm Back window reached 9.05 ms in render readiness and
12.64 ms on the GPU after a 66.89 ms surface wait. Its largest named
GPU pass was the ground field (2.88 ms) and the nearby sample saw a
955 MHz GPU core clock. Those timings fall outside UI text preparation.

Ten startup replays compared the default loading panel, holding
presentation with an idle wait while preparing the preview, and
holding presentation for three additional settled frames. All used
the same app build, with FIFO and Mailbox represented. The default
presented a buffer in 316–319 ms. In the six delayed runs, the bigger
mesh upload moved 493–873 ms before first presentation. The first
buffer took 1.15–1.22 seconds with a fresh cache and 808 ms with a warm
one. The matched runs still had visible readiness overruns, including
10.06 ms in a lightweight run with zero waiting pipelines and 6.06 ms
in graph submission. The warm run with GPU timing also recorded
multiple readiness overruns with zero waiting pipelines. Extra settling
did not remove that class of late frame. Delaying first presentation
remains an experiment.

The Settings comparison paired a cold FIFO and a warm Mailbox round
trip, plus a fresh-cache burst of 21 consecutive HDR edits. The ordinary
path's five late readings in the first 250 ms after each changed close
were 9.76–11.77 ms, with 7.51–13.59 ms in the view-preparation span.
That span includes surface time where applicable. The animated cover
avoided those allocations on the active camera path. Closing on the
first switch took 284–386 ms under the cover. The warmed Mailbox run
still recorded 8.47 and 9.92 ms readiness frames after close with zero
waiting pipelines, and the covered trials included GPU overruns up to
8.92 ms. Both burst runs applied the final mode once and met the app
and render budgets while editing. The covered burst kept CPU readiness
within budget after close. The cover remains opt-in.

The Stage 1 cold FIFO and warm Mailbox race lifecycle replays had no
app or render-readiness overruns from Start Race through the second
drive. Return to the ready menu took 31–34 ms. All 1,297 GPU samples
across the four driving windows were below 8.33 ms, with a maximum
of 7.19 ms. The second launch still produced GPU overruns. The peak
was 10.07 ms in the warm descent, including 3.29 ms in the decorative
ground field. The largest cold second-countdown frame took 9.54 ms,
with 2.20 ms in the layer-zero ground phase. Clock samples nearest both
spikes reported 2800 MHz memory, the same as nearby ordinary frames.

#### Ground sampling and the grid camera sweep

Ten Stage 1 launch and relaunch replays used native 2880×1920,
100% scale, HDR, 4× MSAA, and fixed 120 Hz. Eight compared the
existing ground texture with an sRGB-correct mip chain. The mip
prototype retained nearest sampling within each level and blended
between levels. Two more kept the original texture and held the
car-selection camera for the original launch interval, then cut
to the grid. The cut kept the ordinary lineup and readiness gates.

| GPU interval | Existing camera and texture | Ground mip chain | Grid camera cut |
| --- | ---: | ---: | ---: |
| First descent p95 | 7.15 ms | 7.12 ms | 6.69 ms |
| First descent over 8.33 ms | 5 / 612 | 4 / 624 | 0 / 322 |
| Second descent p95 | 7.07 ms | 7.05 ms | 6.70 ms |
| Second descent over 8.33 ms | 0 / 654 | 0 / 654 | 0 / 321 |

The per-pair ground-pass medians on the first descent differed by
at most 0.01 ms. A cold Mailbox control had a 10.21 ms first-descent
peak with 3.37 ms in the ground field. In the repeated pair the mip
variant reached 10.95 ms in the first descent and the control stayed
within budget. Both sides of that pair recorded second-countdown
peaks over 11 ms. Nearby core clock samples were 1053 MHz and
800 MHz respectively with memory at 2800 MHz. The sampling change
provided little steady-state headroom and its peak improvement
reversed in the repeated pair.

The cut lowered descent p95 by roughly 0.4–0.5 ms in the two runs.
Both descent windows in each cut run stayed within GPU budget. Overruns still
appeared after the cut, including 9.04 ms at countdown and 10.81 ms
during driving. Both of those peaks had a nearby core clock sample of
800 MHz and a memory clock sample of 1600 MHz. Clock readings describe
nearby samples rather than the instantaneous clock during each pass.
Both ground changes remained in the diagnostic build.

The warm cut run also reproduced a separate app overrun 1.44 seconds
after the first driving marker. It reached 16.81 ms app time with
12.15 ms in final UI text preparation. A prior fresh-cache pause
control reached 16.52 ms at 1.46 seconds with 11.98 ms in that same
phase. This is a separate event from the GPU spikes and from opening
Pause.

#### First race-result text

Six Stage 1 replays traced changed HUD labels in the opening seconds
of driving. One reproduced the UI text spike while the renderer
revealed the local elimination result. On that frame the title
became `WASTED` at 64 px and the result detail first included the
elimination message, Continue prompt and DNF time at 26 px. App time
was 15.82 ms, including 11.46 ms in final text preparation. A
checkpoint notice was absent from that frame.

The next six native release replays forced the same elimination
presentation on tick 120 in both races. Each variant ran in a new
process with a fresh FIFO shader cache and a warm Mailbox shader
cache. All used 2880×1920, 100% scale, HDR, 4× MSAA and fixed 120 Hz,
with GPU queries disabled.

| Before first visible frame | Fresh FIFO, first result | Warm Mailbox, first result |
| --- | ---: | ---: |
| Regular result preparation | 16.55 ms app | 16.95 ms app |
| Warm title glyphs | Within 8.33 ms | 12.39 ms app |
| Warm title and detail glyphs | Within 8.33 ms | Within 8.33 ms |

The controls spent 12.00 and 12.43 ms in final text preparation.
All six second reveals met the app budget. In the two combined
runs, app work on the initial frame before presentation took
62–66 ms, versus about 52 ms in the paired controls. The game now
prepares the common heading, elimination, timing and Continue
glyphs before presenting the first frame.

Three release replays of the integrated implementation repeated
the same forced reveal in both races. All six 100 ms reveal windows
met both app and CPU render readiness budgets. The warm Mailbox GPU
replay recorded 26 samples in those windows, peaking at 6.71 ms.
The full game suite passed 351 tests with 18 ignored.

#### Stock command-buffer timing after HDR Settings closes

Thirty release replays used 2880×1920, 100% scale, 4× MSAA and
fixed 120 Hz with fullscreen Mailbox. Twenty-two opened Settings
and switched SDR to HDR, back to SDR and back to HDR, then did one
same-HDR close in the same process. Eight other replays started in
HDR and closed Settings without changing the mode. Samples below
cover the first 250 ms after each application close marker.
Render readiness excludes swapchain image acquisition.

Six covered round trips ran without the new command-buffer timers,
GPU queries, or native waits tracing. All 979 render samples in
the close windows met the 8.33 ms budget. The largest display gap,
66.67 ms, accompanied a 64.42 ms surface wait in a window whose
app and render readiness stayed within budget.

The corrected disposable profiler recorded the beginning of
Bevy's stock parallel command-buffer finish, the beginning of
the queue submission call, and its return. It kept Bevy's
submission system and scheduling. A preliminary build timed the
explicit flush helper, which the primary graph does not call.
Those runs were omitted from the results.

| First 250 ms after close | Render samples over 8.33 ms | Peak readiness |
| --- | ---: | ---: |
| Covered, first HDR switch | 2 / 705 | 11.18 ms |
| Covered, switch to SDR | 0 / 1,114 | 5.72 ms |
| Covered, repeat HDR switch | 0 / 688 | 7.80 ms |
| Covered, same HDR after round trip | 2 / 699 | 15.16 ms |
| Direct, real switch in either direction | 4 / 258 | 18.77 ms |
| Direct, same HDR after round trip | 0 / 69 | 5.70 ms |

The two covered same-HDR misses occurred 29–35 ms after close
with zero pending pipelines. Readiness reached 11.39 and 15.16 ms.
Finishing command buffers accounted for 8.12 and 10.07 ms, and
the queue submission call took 1.38 and 2.57 ms. The maximum
asset preparation span on those frames was 0.04 ms. One miss
occurred with GPU queries disabled. Covered first-HDR misses
had 3.10–4.90 ms of finishing and 1.42–2.85 ms in queue
submission. The app thread also parked in pipelined extraction,
overlapping those spans. It was waiting for the render sub-app.

The direct switches had a different profile. Their four misses
spent 6.77–14.97 ms in view preparation, including less than
0.93 ms of surface work. Graph submission was 0.86–2.84 ms.
App work met its budget in all close windows. GPU
timestamps recorded five overruns across 690 samples in the
covered round trips.

The eight isolated same-HDR closes changed only whether Settings
used the cover or kept the 3D camera drawing. Both variants met
readiness throughout all four close windows each, across 133
covered and 132 continuously drawn frames. The camera comparison
did not reproduce the larger same-mode tails seen after a round
trip. Startup also showed a long finish span, including 6.45 ms
of finishing on a 9.18 ms readiness frame in one fresh-cache run.
Other startup overruns had shorter submissions and spent most of
their time before that phase.

The native traces did not reproduce either large same-HDR finishing
spike. In those captured close windows, individual Vulkan calls
inside the measured finish and queue spans peaked at 0.124 ms for
`vkEndCommandBuffer` and 0.863 ms for `vkQueueSubmit`. Captured
render-thread futex waits at the probe's 1.5 ms threshold did not
overlap those two spans. The large finish spans are isolated, while
the split between encoder work and waiting for finish workers on
those particular frames remains open.

#### Measuring each encoder during parallel finishing

Twelve matched release pairs repeated startup, three HDR transitions, and
a same-HDR Settings close at 2880 × 1920, 100% scale, fixed 120 Hz,
fullscreen Mailbox, and 4× MSAA. Each pair used the same disposable
profiler, matched the shader-cache and GPU query settings, and balanced
which arm ran first. The control used Bevy's stock parallel scope. The
second arm kept workers parallel and turned off the render thread's
participation in the shared compute executor during the scope. Each
encoder recorded its enqueue, start, finish and thread CPU time.
Readiness excludes surface acquisition.

| First 250 ms after close | Stock readiness misses / samples | Workers-only readiness misses / samples | Stock finish p95 / peak | Workers-only finish p95 / peak |
| --- | ---: | ---: | ---: | ---: |
| First HDR | 1 / 399 | 3 / 410 | 1.02 / 4.18 ms | 0.99 / 8.40 ms |
| SDR | 0 / 638 | 0 / 662 | 0.47 / 1.26 ms | 0.49 / 1.22 ms |
| Repeat HDR | 1 / 428 | 0 / 426 | 0.78 / 10.04 ms | 0.67 / 2.92 ms |
| Same HDR | 1 / 446 | 0 / 446 | 0.66 / 5.61 ms | 0.62 / 3.04 ms |

On the stock repeat-HDR frame with 13.64 ms readiness, the last
encoder waited 5.37 ms to start and spent 4.65 ms finishing, including
4.28 ms of thread CPU time. The longest encoder on that frame used
5.16 ms of CPU. With render-thread participation disabled, the first-HDR
frame with 13.18 ms readiness showed the same two parts. The last
encoder waited 5.74 ms and spent 2.66 ms finishing, including 2.52 ms
on CPU. Nine early encoders started within 0.08 ms and each spent
5.28–5.61 ms on CPU. The late starts lined up with early encoders
finishing. That replay had GPU queries disabled.

At the stock same-HDR close, 5.61 ms of finishing contributed to
10.35 ms readiness. The last encoder waited 3.13 ms and spent 2.46 ms
finishing, including 1.55 ms on CPU. One earlier encoder spent 3.78 ms
in finish with 1.04 ms on CPU. The thread CPU clock leaves the source
of that off-CPU time open. All six over-budget close frames had zero
pending pipelines. Across eight close batches that spent at least
3 ms finishing, the scope returned within 0.013 ms of the last encoder
finishing. The measured backlog was ahead of individual encoder start,
while the final scope return and buffer ordering added a few microseconds.

Eight additional release replays traced Vulkan calls at the same display
mode. Two late first-HDR frames reached 8.56 and 9.25 ms readiness,
including 3.44 and 3.85 ms of finishing. Both showed overlapping
`vkAllocateCommandBuffers` calls early in the batch and again as later
encoders started. Individual allocation calls took up to 1.76 and
1.69 ms. On the workers-only frame, a worker's 1.18 ms allocation
started 2.22 ms into the finish batch, matching the last encoder's
start time. The pinned Vulkan backend allocates 16 native command
buffers at a time when a command pool runs out of free buffers. Native
allocation accounts for much of the measured finishing delay on these
two frames. The individual native operations on the larger timing-only
outliers are still unverified. The traces also leave open whether the
allocations were from fresh command pools or greater use of existing
pools.

#### Warming Vulkan command pools before first presentation

A disposable release build submits a batch of tiny buffer clears on the
game's existing wgpu device before the first render frame. Holding all
finished commands through one submission gives each command its own pool,
and waiting for the submission at startup returns the pools to wgpu's
recycler. HDR handoffs can then draw from the same warmed pools. The probe
changes startup work only and uses public wgpu APIs.

Eight settings replays at each reserve size used native 2880 × 1920,
100% scale, fixed 120 Hz, fullscreen Mailbox, and 4× MSAA. Each replay
opened the menu, switched SDR to HDR, back to SDR and then to HDR again,
and closed Settings once while staying in HDR. Five runs per arm used
CPU-only timing and three also used GPU queries. Each profile matched the
fresh or seeded shader cache and query settings across arms. The 80-pool
series followed the alternating reference and 48-pool runs. A Vulkan
probe recorded every command-pool creation and allocation with its handle.

| Pools warmed at startup | Native allocation calls after first presentation, median / range per replay | Native allocation calls in the four close windows, total | Close readiness overruns / samples | Peak close finish |
| --- | ---: | ---: | ---: | ---: |
| 0 | 46 / 31–56 | 93 | 1 / 1,274 | 3.39 ms |
| 48 | 13 / 1–33 | 64 | 3 / 1,264 | 8.67 ms |
| 80 | 0 / 0–1 | 3 | 1 / 1,267 | 1.62 ms |

All observed close-window allocations used a newly created pool. With
48 pools warmed, two repeat-HDR frames reached 11.63 and 11.86 ms
readiness. On the 11.63 ms frame, ten overlapping allocations took
6.79–7.11 ms each and started within 0.24 ms of the batch beginning.
Another allocation began as those calls returned. The whole batch took
8.67 ms. This trace captures a long allocation-driven finishing spike.

With 80 pools warmed, none of the 811 close frames in the five CPU-only
replays exceeded 8.33 ms. One warm GPU-timing replay reached 9.04 ms
readiness, with 1.01 ms in finishing and 3.33 ms in queue submission.
Its one native command-buffer allocation took 0.40 ms, about 31 ms before
that frame's finish span. Startup and presentation still showed separate
overruns. The 80-pool run moves the measured allocation bursts ahead of
the first presentation and leaves the remaining late frame in other work.

The 80-pool warmup itself took 38.34–42.53 ms. Across the eight matched
profiles, the median increase in observed time to first present was
24.63 ms and the median peak process RSS increase was 13.29 MiB.
The result is a prototype for this device and workload. The appropriate
reserve for other drivers and race transitions remains unmeasured.

#### Startup command-pool warmup in the HDR experiment

The existing Linux HDR handoff runs an 80-pool warmup in Bevy's
`RenderStartup` on Vulkan. It submits short buffer clears on the
existing device and gives the startup submission up to 250 ms to
finish. A wait failure is logged and startup continues. The measured
warmup median was 37.75 ms. Fifteen of sixteen runs took 35.87–40.67 ms,
and the first cold run took 127.57 ms. All sixteen logged warmup
completion before their first presentation.

Seventeen native release replays used 2880 × 1920, 100% scale, fixed
120 Hz, fullscreen Mailbox, and 4× MSAA. Eight CPU-only HDR round
trips covered first HDR, SDR, repeat HDR, and same-HDR Settings
closes. Four CPU-only burst replays applied 20 or 21 successive HDR
edits, with fresh and seeded shader caches for each burst length.
Even bursts installed zero replacement sets and odd bursts installed
one. Each saved the expected final HDR choice.

Four HDR race replays, including two with GPU queries, canceled a
launch, started and drove a race, returned to the menu, and relaunched.
They checked the 4× HDR render configuration, the seven-car grid, and
reuse of the race HUD. All measured app and CPU render work in the race
launch, running, return, and relaunch windows met 8.33 ms, and GPU
queries met that budget in the two race captures. A separate 40.22 ms
render result was logged after the final exit marker, with most of its
time before command submission. The ordinary live-HDR replay also
completed the two-race flow and exercised startup without the warmup.

The eight round trips recorded zero CPU readiness overruns across
1,342 render samples in the first 250 ms after each Settings close.
Peak readiness was 6.98 ms. The longest finish span was 1.28 ms and
the longest queue-submit span was 2.74 ms, on different frames. The
earlier late queue-submission frame did not recur with GPU queries off.
All four rapid-edit close windows also met the app and CPU render
budgets. The sixteen warmup runs recorded two native command-buffer
allocations after first presentation, both in race replays with GPU
queries. The first took 1.20 ms after closing Settings, and the second
took 0.86 ms during the second countdown.

Opening Settings still produced a readiness overrun in fifteen of
sixteen warmup runs, peaking at 14.28 ms, mainly in view and resource
preparation. None of the first Settings-open windows recorded a
native command-buffer allocation. Startup asset uploads and
presentation waits also produced separate overruns.

The eight focused Settings tests and the GPU cover comparison
passed. The campaign car-lock and timing-preference tests failed in
both complete game-suite runs, with and without the warmup code.

#### Preparing the idle Settings cover before first open

The Linux 2D HDR handoff prepares its two single-sample cover textures
and the UI and output pipelines when the first scene output format is
available, before drawing. The cover camera stays inactive until it
owns the window. While the cover is idle, a worker prepares replacement
textures after a resize. The render world installs a finished cache
only when its device, extent, and format match. The normal camera
preparation handles a cover opened before the replacement is ready.

The comparison used the same instrumented release build in both arms,
with the 80 command pools already warmed. Replays started in SDR,
opened Settings, switched to HDR, switched back to SDR and then HDR,
and finally closed Settings without a mode change. The CPU-only
captures used a 120 Hz output, 100% scale, and 4× MSAA on the scene.
The reported first-open window is 250 ms. Resize replays left fullscreen
and set 2080×1300 in a separate action 350 ms later. They opened
Settings 750 ms after requesting that size and verified its dimensions
on close.

| First Settings open | Control peak | Warm peak | Control overruns / samples | Warm overruns / samples |
| --- | ---: | ---: | ---: | ---: |
| Physical display, 2880×1920 | 13.15 ms | 2.96 ms | 2 / 236 | 0 / 234 |
| Physical display, after resize | 9.69 ms | 2.64 ms | 1 / 287 | 0 / 301 |
| Virtual display, 2880×1920 | 13.14 ms | 4.81 ms | 3 / 384 | 0 / 389 |
| Virtual display, after resize | 7.73 ms | 2.95 ms | 0 / 461 | 0 / 453 |

The six virtual pairs ran while the physical display was locked.
Four earlier full-size pairs supplied CPU timings without presentation
feedback. In all ten warmed runs with presentation feedback, the first
open made zero cover texture allocations. Every matching control
allocated two. Both arms met the measured app budget and displayed each
refresh in the opening windows on the physical display. The warmed
physical runs also met the render budget in the sampled HDR, SDR,
repeat-HDR, and same-HDR close windows. A few display gaps still occurred
in the close windows.

On the physical display, the two resized covers were ready about
15 ms after the size request. Render readiness from the size request
to first open peaked at 5.86 ms during warmup, compared with 5.72 ms
in the control. The startup cover preparation took 5.54–28.84 ms in
the physical runs. The driver reported about 64 MiB more resident
graphics memory just before first Settings open. The nine focused
Settings tests passed, including the GPU cover comparison.

#### Startup mesh upload before first presentation and one-minute races

The Linux 2D HDR experiment now lets the loading panel submit normally
while holding the first surface texture. It releases presentation after
the initial preview meshes are resident in the render world. The
existing preview acknowledgement keeps the geometry covered until its
pipelines are ready. The startup gate also releases on a completed or
failed preview, or after five seconds.

Twelve matched release starts on the physical display compared the
existing loading panel, holding until the meshes were resident, and
holding until the complete preview was ready. All used native
2880×1920, 100% scale, fixed 120 Hz, fullscreen Mailbox, HDR, and
4× MSAA. Each arm ran two CPU-only starts with fresh shader caches,
one with a seeded cache, and one fresh start with GPU timestamps.
The notebook was on battery. Each capture included startup plus two
seconds after the replay's menu-ready marker.

| Startup behavior | First presentation range | Visible CPU render overruns / samples | Peak visible readiness |
| --- | ---: | ---: | ---: |
| Existing loading panel | 359–511 ms | 316 / 1,411 | 16.51 ms |
| Release when meshes are resident | 417–464 ms | 253 / 1,418 | 17.30 ms |
| Release when the whole preview is ready | 810–1,365 ms | 324 / 928 | 16.76 ms |

The mesh gate released after holding two surface frames in all four trials.
In the three mesh-gated uploads that reached the detailed logging
threshold, the 65-mesh frame finished 20.90–24.66 ms before first
presentation. The same uploads in the controls finished 7.37–17.45 ms
after first presentation. The median paired increase in time to first
presentation was 36.96 ms. The full-preview hold did not improve the
visible tail. The worst mesh-gated visible frame reached 17.30 ms,
including 7.99 ms in queue submission with zero extracted meshes and
zero pending pipelines. The sampled native queue submit took 1.02 ms,
and some command-pool reset calls also fell inside the measured span.
Visible startup still has preparation and submission overruns.

Three one-minute throttle replays verified the selected stages and
started in HDR at the same resolution, refresh, and sample count.
They timed the game through queue submission independently of waiting
for a swapchain image. The driver held throttle, exercising repeated
race frames and AI cars along those inputs.

| Stage | Presented FPS | CPU render overruns | GPU p95 | GPU overruns / samples | GPU peak |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 117.52 | 10 | 7.08 ms | 19 / 7,775 | 10.69 ms |
| 17 | 117.87 | 3 | 6.59 ms | 12 / 7,956 | 9.09 ms |
| 26 | 113.56 | 164 | 7.61 ms | 64 / 6,635 | 10.18 ms |

All three launch and countdown windows met the app, CPU readiness, and
GPU budgets. The peak Stage 1 driving readiness was 35.71 ms, with
32.02 ms in graph submission and 0.21 ms acquiring the surface. One
native `vkQueueSubmit` took 0.56 ms in that span. Most of the graph
delay remains unattributed. The decorative ground field was the
largest named GPU pass in the worst sample on each track, ranging
from 2.29 to 2.84 ms. Presented FPS includes additional display gaps.

A second one-minute Stage 26 run disabled GPU timestamp queries. It
averaged 118.08 presented FPS and had three CPU render overruns and one
app overrun. The biggest readiness spike still reached 30.50 ms. It
spent 26.72 ms in graph submission and 0.25 ms acquiring an image.
The traced native submit took 0.54 ms near the beginning of that span.
Both long captures therefore hit a submission delay while rendering
at full resolution. The game still has sporadic misses with GPU
timestamp queries disabled.

An optimized development-build smoke test of the integrated gate
reported that the initial meshes were ready before Wayland's first
presentation feedback. The renderer then acknowledged the complete
preview in the same launch. All twelve focused preview tests passed.

#### Racing submission delays and power mode

The Stage 26 fixture started in HDR and ran the same one-minute
throttle replay at 2880×1920, 100% scale, fixed 120 Hz, fullscreen
Mailbox, and 4× MSAA. A native recorder timed Vulkan calls and futex
waits. It sampled power source and GPU clocks every 100 ms. Matching
release binaries used the same seeded shader cache. The CPU's reported
energy preference was balance-power on battery and balance-performance
on external power. The CPU governor and GPU auto policy stayed constant.

The battery replay with GPU queries disabled averaged 118.54 presented
FPS and recorded two late CPU render frames. Their readiness times were
35.29 and 32.55 ms, including 32.06 and 29.08 ms in graph submission.
The native Vulkan submission calls took 0.58 and 0.42 ms. The app thread
parked in Bevy's pipelined extraction while the render sub-app was busy.
The render thread had no matching futex wait captured by the tracer's
1.5 ms threshold. During the comparable earlier Stage 26 spike nearest
GPU sampling showed the normal 2800 MHz memory clock.

A separate disposable release added timing inside wgpu's queue submit,
fence checks, and cleanup of completed submissions. It recorded both wall
time and CPU time on the thread executing those operations and matched
them to the stock Bevy finish, queue submit, and graph boundaries.

A plugged-in frame reached 29.68 ms readiness. Bevy spent 0.27 ms
finishing encoders and 25.36 ms in the queue call. wgpu's native-submit
and submission-tracking interval took 24.10 ms wall time with 0.51 ms
of thread CPU time. The native Vulkan call returned 0.40 ms after it
started near the beginning of that interval. Subsequent device
maintenance took 0.96 ms.

A second plugged-in capture sampled the render thread from Linux's
process interface. Two delays in the same interval, just after Vulkan
returned, had repeated uninterruptible I/O samples. The kernel wait
locations included `rq_qos_wait`, `btrfs_start_ordered_extent_nowriteback`,
and `folio_wait_bit_common`. The recorder writes a line synchronously
to the workspace filesystem after timing the native call and before
returning to wgpu. This accounts for the file-I/O delays captured by
the sampler. The largest earlier intervals share that timing signature.
Those captures lacked kernel task samples.

A control with only Wayland presentation feedback and the Rust timers
recorded two CPU overruns, with 9.07 ms peak readiness. Another pair
kept the Vulkan timing recorder and timed its file writes. The file
run had a 1.11 ms recorder write. The memory-backed run had zero
recorder writes over 1 ms, with 11.02 ms peak readiness and four CPU
overruns. The 25–32 ms submission pattern did not recur in either the
feedback-only or memory-backed control. The new Rust timers stayed in
the disposable profiler.

| Same original release binary, Stage 26 | Battery | External power |
| --- | ---: | ---: |
| Presented FPS with GPU queries off | 118.54 | 118.24 |
| Presented FPS with GPU queries on | 113.56 | 118.27 |
| GPU p95 with queries on | 7.61 ms | 6.68 ms |
| GPU overruns with queries on | 64 / 6,635 | 11 / 8,117 |

These are single one-minute samples per power and query condition.
The GPU-timed external-power capture had more headroom, while the
CPU-only rates were close. The post-submit I/O stall also reproduced
on external power with file-backed tracing. Comparisons should hold
power mode fixed and buffer diagnostic output in memory.

#### Plugged-in 120 Hz acceptance pass

An optimized build of `10a3bcf` with a disposable replay driver used
2880×1920, 100% scale, fixed 120 Hz, fullscreen Mailbox and 4× MSAA.
The game was plugged in with the experimental HDR loading cover
enabled. Audio was disabled in the replay configuration. The replays
activated the normal menu controls. The CPU-only baseline used the
game's existing timers and Wayland presentation feedback. Logs went to
a memory file until the process exited. The first five starts used
fresh shader caches. The one-minute throttle races used a seeded cache
and verified the stage, HDR camera and sample count.

The startup gate confirmed that preview meshes were resident before the
first presentation in all five cold runs. The first frame took
388–601 ms. Between first presentation and the menu-ready marker,
each run had 3–7 display gaps above 12 ms, peaking at 25.00 ms. None
recorded an app or render readiness overrun during that interval.

All five first Settings openings and three same-mode closes maintained
the nominal presentation cadence. Two replays started SDR and enabled
HDR. The 347 and 368 ms loading covers maintained that cadence as
well. One run had two 16.67 ms gaps in the first 250 ms after the
cover closed. One occurred near a 14.16 ms surface wait while the
render work and graph submission took 4.56 ms. The other run had zero
gaps in the same window. Neither had a CPU readiness overrun through
the transition.

| Stage | Presented FPS while driving | App / render CPU overruns | Gaps above 12 ms | Longest display gap |
| --- | ---: | ---: | ---: | ---: |
| 1 | 118.36 | 0 / 0 | 39 | 83.34 ms |
| 17 | 118.40 | 0 / 0 | 32 | 75.00 ms |
| 26 | 118.32 | 0 / 0 | 41 | 75.00 ms |

Race launches and countdowns also had zero app and render readiness
overruns. The longest race gaps repeated at about ten-second intervals
across replays with different start times. This matches the earlier
GNOME GJS collection signature reproduced in standalone clients. Race
surface preparation reached 63.66–65.95 ms, while none of the old
25–32 ms submission intervals recurred. The presentation timestamps
have no game frame ID, so isolated short gaps cannot be assigned to
specific game frames from this capture.

Three targeted cold runs enabled GPU queries. One of two HDR starts
had 9.18 and 8.58 ms GPU frames near the first completed preview.
The single SDR start had no visible startup GPU overrun. It reached
8.70 ms on the GPU around 16 ms after the HDR cover closed, with a
normal reported presentation cadence there. The largest named GPU pass
in the 9.18 ms startup sample was the decorative ground field at
2.84 ms. In the matched second HDR startup, GPU time peaked at
7.82 ms in the first diagnostic reporting window.

On the first timestamped Stage 26 race, the two-second driving windows
had GPU p95 values of 6.19–7.33 ms. All 13 above-refresh samples followed
four 58.33–83.34 ms presentation gaps. They were reported 11–62 ms after
the gaps ended, peaking at 10.84 ms. There were no CPU readiness overruns
on this replay. These samples establish recovery-period GPU pressure.
They leave the individual GPU pass times sensitive to device clock
behavior and the effect of GPU timestamp queries.

A second Stage 26 pass buffered read-only GPU clock samples at roughly
25 ms intervals. In all six periodic gaps, the nearest samples showed
the core falling from 2.1–2.3 GHz to about 800 MHz and memory falling
from 2800 MHz to 1000–1600 MHz. Sixteen of its 22 over-budget driving
GPU samples came 19–63 ms after those gaps. The other six formed a
cluster about seven seconds into the race, reaching 8.76 ms with nearby
clock samples at 2.1 GHz core and 2800 MHz memory. One app and one
render CPU overrun occurred around 13.30 s, at 10.40 and 10.49 ms.
This pass averaged 118.50 presented FPS. The clock readings bracket
the GPU samples and do not measure instantaneous in-pass frequency.

Two extra timestamped cold starts with clock sampling recorded zero
visible GPU overruns. One recorded adjacent 12.43 ms app and 12.99 ms
render readiness overruns around 645 ms after the first frame. Those
overruns included app PostUpdate and render graph submission time.
The cold startup tail and the isolated Stage 26 work remain open.
The steady race CPU baseline and the HDR cover passed their measured
budgets, while zero game-side overruns across the complete flow
remains unverified.

#### Per-pass timings at preview reveal and in Stage 26

Disposable optimized builds used native 2880×1920, 100% scale, fixed
120 Hz, HDR, 4× MSAA and fullscreen Mailbox on AC power. They buffered
per-frame GPU diagnostics and read-only GPU clock samples in memory.
The probes used the experimental HDR cover and disabled audio.

Three fresh shader-cache pairs compared the regular decorative ground
with the same geometry and a solid stage-palette color. The largest
GPU frame in the first quarter-second with a measurable decorative
ground draw was 8.12 ms with the texture and 7.38 ms with flat ground.
All six runs stayed under 8.33 ms during that window. GPU p95 ranges
overlapped at 6.76–7.25 ms with the texture and 6.79–7.14 ms with flat
ground. The texture removal did not consistently lower steady-menu
GPU time.

One of the cold controls reached 16.94 ms CPU render readiness about
246 ms before the renderer marked the preview ready. It spent 14.15 ms
in graph submission and 0.76 ms in surface preparation, with 18
pipelines pending. The full-screen loading panel was still up. The
timestamps identify the delayed region, but do not establish whether
pipeline work caused the stall.

The first short Stage 26 replays fixed the simulation seed but Freeplay
still shuffled car and role selections independently. One player was
eliminated before two seconds in one run and survived in the nominally
paired run. Those runs did not reproduce the earlier normal-clock
burst near seven seconds. Their trajectory difference precludes a
direct rendering comparison. The follow-up fixed the roster and roles
as well as the seed and held throttle before the countdown ended.

Two further cold pairs omitted the four constant-color ground skirts,
keeping the patterned field and authored road and rough relief. In the
first 250 ms with a measurable ground draw, GPU p95 fell from
6.77–8.25 ms to 6.33–6.41 ms. The original had two over-budget samples,
peaking at 10.14 ms. The trimmed runs had zero and peaked at 6.69 ms.
In the settled menu, the ground-pass median fell from 1.28–1.61 ms to
0.50–0.53 ms, and whole-frame GPU p95 fell from 6.65–6.95 ms to
5.98–5.99 ms. The mode changes the distant view. The comparison measured
timing without capturing matched screenshots.

All six fixed-roster Stage 26 runs kept the player in the race for
18 seconds. Each variant matched its original-ground control at every
shared sampled simulation tick. Nominal-clock samples were bracketed
by readings at or above 1700 MHz core and 2800 MHz memory, and excluded
the period from 20 ms before long display gaps to 120 ms after them.

| Ground variant | GPU p95, 6.5–7.6 s, seeds 1 / 2 | GPU p95, full 18 s, seeds 1 / 2 |
| --- | ---: | ---: |
| Original | 6.90 / 7.03 ms | 6.92 / 6.93 ms |
| Flat field | 6.91 / 6.99 ms | 6.86 / 6.91 ms |
| No distant skirts | 6.95 / 6.94 ms | 6.94 / 6.86 ms |

None of the 14,086 nominal-clock driving samples exceeded 8.33 ms.
The unfiltered traces had 26 GPU samples above budget, distributed
across the six runs. Removing the skirts lowered the 18-second median
by 0.49 ms on seed 2 and left it unchanged on seed 1. It had little
effect on race p95. The two original-ground runs logged three isolated
driving render CPU overruns at 8.41–9.12 ms. The variants had zero
in these runs, which is too sparse to establish a CPU effect.

The results support a preview-specific change to the far ground
coverage if visual comparisons are satisfactory. The Stage 26 burst
from the earlier randomized lineup remains unreproduced. The startup
CPU stalls need their own investigation. The rendering experiments
were confined to the replay builds.

#### Startup and Stage 26 CPU overrun attribution

The three original-ground Stage 26 CPU overruns from the fixed-lineup
GPU tests were single frames on two 18-second throttle runs. The car
position samples were about 100 ms apart. Interpolating the authored
X/Z coordinates gives these approximate locations.

| Seed | Since Go | CPU readiness | Location |
| --- | ---: | ---: | --- |
| 1 | 5.81 s | 8.41 ms | Off the course at (29, −187) m, about 41 m from the center of the nearby turn |
| 2 | 13.91 s | 9.12 ms | Infield at (48, 489) m, beside the first long straight approaching the first checkpoint |
| 2 | 16.26 s | 8.54 ms | Infield at (48, 595) m, beyond the first checkpoint and its turn |

None of these positions updated checkpoint progress or coincided with
a newly recorded car-to-car collision. All three frames had zero pending
pipelines and 0.25–0.59 ms of surface preparation. No Wayland
presentation gap above 12 ms began within 45 ms of any of the
overruns. This establishes budget overruns in CPU readiness, with
regular presentation around those events. The feedback has no game
frame ID.

A follow-up with GPU queries disabled compared normal parallel encoder
finalization with finalization on the render thread. The four cold
runs per arm had zero visible render-readiness overruns before the
menu-ready marker. The warm inline run hit 9.69 ms, including 9.03 ms
before graph submission and 0.66 ms in the submission span. The two
original-scheduler Stage 26 runs with GPU queries off had zero driving
CPU overruns. The inline run on seed 1 hit 10.43 ms at 5.69 s, close to
the earlier seed-1 location, with 8.29 ms before graph submission and
2.15 ms in submission. The other inline run stayed in budget.

Three fresh-cache pairs with GPU queries and buffered Vulkan tracing
included one parallel cold frame at 10.46 ms readiness and 6.89 ms
in graph submission, with six pipelines pending. An encoder task in
that span took 3.18 ms wall time and 3.15 ms of thread CPU, with 0.08 ms
between enqueue and start. The principal native Vulkan submission was
0.41 ms. Several graphics pipeline calls were in flight on other
threads. The worker's CPU time establishes real encoder work during this
frame, while the Vulkan calls and overlapping compilations alone do
not explain the whole delay. The inline arm had a 9.40 ms startup
frame, with 7.67 ms before submission. A separate seed-2 race overrun
was 8.63 ms at 9.35 s, beside the opening straight near the takeoff,
with zero pending pipelines.

Both of those follow-up race overruns had a nearby 16.67 ms display
interval. The earlier three readiness overruns had no such interval.
The temporal proximity in the follow-ups does not pair the CPU
timing sample with a specific presented buffer.

A second optimized probe timed the root render graph's final encoder
batch and wgpu queue call separately. It kept 2880×1920, fixed 120 Hz,
100% scaling, 4× MSAA and HDR fullscreen Mailbox on AC power, with
the experimental cover and muted audio. Traces stayed in memory
until exit. Four cold pairs enabled GPU queries and the Vulkan probe.
One more cold pair disabled both. Timing was evaluated after first
presentation and before the menu-ready marker.

The parallel arm had one visible startup CPU overrun, at 9.37 ms.
This frame arrived at the end of a periodic 75 ms presentation gap
and spent 63.91 ms in surface preparation. Independently of that wait,
its encoder batch took 3.60 ms, including a worker that used 3.45 ms
of thread CPU, and wgpu submission took 2.99 ms with 2.96 ms of
thread CPU. Pipelines were still compiling concurrently. The inline
arm also had one overrun. Its 8.75 ms frame had 3.72 ms in render
resource preparation and 2.35 ms of encoder finalization for 14
command buffers. The main native submit call took 0.18 ms.
The original 16.94 ms visible frame did not recur.

All four additional Stage 26 runs retained the same roster and
matched their partner at every overlapping sampled simulation tick.
Both parallel runs stayed under the CPU readiness budget while
driving. The inline runs recorded seven and one overruns. Encoder
finalization p95 rose from 0.68–0.69 ms to 1.61–1.66 ms. In the slower
inline seed-1 frames, 1.35–1.83 ms of encoder work and 2.50–3.31 ms
inside the queue API added to ordinary render preparation. The main
native submits during those frames took 0.51–0.83 ms. The seven
overruns occurred at 7.34 s and 15.04–17.04 s. The original race
overruns did not recur at the same ticks. Keeping normal parallel
finalization preserves CPU headroom. The experiment leaves the exact
cause of the original startup outlier and sporadic parallel-race
overruns open.

#### Queue CPU attribution and delaying first presentation

A disposable release instrumented the wgpu queue with wall and thread
CPU clocks. It kept the game's native 2880×1920, HDR, 4× MSAA,
120 Hz fullscreen Mailbox settings and the experimental HDR cover.
The replays ran on AC power with muted audio. Four fresh-cache pairs
compared releasing first presentation when preview meshes were
resident with holding it until the renderer acknowledged the preview.
Two pairs enabled GPU timestamps. The holds released after that
acknowledgment and before the five-second fallback.

| Fresh-cache runs | Time to first presentation | CPU overruns in first visible 600 ms |
| --- | ---: | ---: |
| Existing mesh gate | 403–602 ms | 0 |
| Hold until preview ready | 1,150–1,303 ms | 4 |

The original path had two later startup CPU overruns, at 8.67 and
8.93 ms, while the preview was still covered. The first included a
4.35 ms encoder batch and a worker that used 4.20 ms of thread CPU.
The second included 2.80 ms of encoder finalization and 2.82 ms in
wgpu submission for 18 command buffers. The largest part of that
queue call was 2.14 ms preparing command buffers and resource
barriers, with 2.12 ms of thread CPU. Initial locks took about
0.001 ms and native submission plus tracking took 0.29 ms.

In the held runs the graphics acknowledgment preceded first
presentation by 42–119 ms. The subsequent overruns all had zero
pending pipelines. One 8.44 ms frame included 3.07 ms in wgpu
submission, with 1.72 ms of device maintenance and 0.87 ms of native
submission plus tracking. Another 8.88 ms frame spent 4.15 ms in
render preparation and 3.03 ms in the queue API, including 1.30 ms
preparing command buffers and barriers. Delaying first presentation
moved pipeline compilation out of the visible window and left CPU
overruns from preparation and submission. The original 16.94 ms
startup spike did not recur.

Seven 18-second Stage 26 runs kept the original parallel finalization
and matched the driving inputs and roster within each seed. The four
runs with GPU timing off had zero CPU readiness overruns across
10,381 graph flushes. Two of the three GPU-timed runs recorded a
combined 11 CPU overruns, at different simulation ticks than the
original three. They ranged from 8.35–9.68 ms. The worst frame was
at tick 1014, in the infield beside a takeoff ramp while following
the opening straight. It had 5.46 ms in pre-submit work and 4.21 ms
in the submission span. Within the latter, wgpu's device maintenance
took 1.88 ms, including 1.78 ms recycling completed submissions
(1.74 ms of thread CPU). Initial locks and the fence check together
took about 0.01 ms. The principal native submit took 0.48 ms.

The nine-overrun replay used separate memory buffers for the native,
Rust and wgpu records after one merged record had to be excluded from
the shared-buffer startup runs. Its frames were spread over the first
9.39 seconds, and some had a nearby 16.67 ms presentation interval.
Queue device maintenance ranged from 0.86–2.03 ms on those frames.
An additional separately buffered cold start caught an 8.36 ms
covered-preview frame with 3.87 ms in encoder finalization and
0.68 ms in the queue call.

The sampled CPU overruns involve varying amounts of preparation,
encoder finalization, and completed-work recycling. The repeated
Stage 26 section gives no evidence of a specific track asset or
simulation tick causing a repeatable CPU hitch under normal
GPU-timing-off operation. These fixed-throttle runs are short and
do not establish a bound for all races. The preview hold remained
a replay experiment.

#### Coarser preview batching at native 120 Hz

A disposable release compared the existing 256 m static preview
batches with 512 and 1024 m cells. The variants kept the same
materials, geometry, HDR and 4× MSAA at native 2880×1920 and fixed
120 Hz, with the experimental HDR cover and fullscreen Mailbox.
The laptop was on AC power and replay audio was muted. An initial
12-run pass verified mesh counts. The per-frame CPU target was
missing from its logging filter, so a further 12 fresh-cache starts
captured the timing comparison with two runs per stage and cell size.

| Stage and cell | Static batches | Covered CPU readiness p95 / peak | CPU samples above 8.33 ms | Settled preview CPU p95 |
| --- | ---: | ---: | ---: | ---: |
| Stage 1, 256 m | 48 | 4.69 / 6.62 ms | 0 / 284 | 4.54 ms |
| Stage 1, 512 m | 34 | 4.75 / 8.08 ms | 0 / 308 | 5.21 ms |
| Stage 1, 1024 m | 34 | 4.73 / 7.27 ms | 0 / 304 | 5.40 ms |
| Stage 26, 256 m | 174 | 5.72 / 8.99 ms | 1 / 227 | 5.20 ms |
| Stage 26, 512 m | 91 | 5.51 / 10.15 ms | 2 / 263 | 4.96 ms |
| Stage 26, 1024 m | 59 | 5.11 / 9.25 ms | 1 / 256 | 4.72 ms |

The covered interval runs from first physical presentation to the
renderer acknowledging the preview. The settled interval begins
250 ms after that acknowledgment. Combining cells reduced static
vertex bytes by less than 0.02% on either stage. Stage 26's typical
settled render time improved, while all sizes still exceeded budget
during the first covered frames. Stage 1 was already within budget
and its settled p95 increased with either larger size. None of the
three sizes exceeded budget in the first 250 ms after the preview
acknowledgment on either stage.

The Stage 26 route replay followed the fourth AI car (`lescrab`), in
seed 2 while the normal physics and six-car opposing lineup ran.
Both 60-second releases with GPU timing off completed the same
first two checkpoints. This exercised steering, traffic, and the
opening turns and ramps without covering the entire stage. Both
recorded zero CPU readiness overruns and averaged 118.27 FPS
(256 m) and 118.26 FPS (512 m), including display-path stalls.
Three 18-second GPU-timed runs followed the same car and recorded
overlapping GPU p95 ranges of roughly 6.4–7.6 ms across all sizes.

A cold SDR-to-HDR Settings replay at each of 256 and 512 m stayed
within both CPU budgets in Settings and through Back. Each had one
display gap in the measured Back window. Separate settled Stage 26
snapshots at 2880×1920 matched the 256 m control in 99.77% of color
channels at 512 m and 97.91% at 1024 m. The independent captures
include small frame-to-frame differences.

The additional Stage 1 route run used the existing 256 m setting and
the same chase-camera method with GPU timing off. The tracked car
completed three laps in 60 seconds, with zero CPU readiness overruns
and 118.40 presented FPS. The experiment retains 256 m cells. It found
no reduction in visible startup misses from larger batches, while
the larger Stage 26 settled-scene gains and Stage 1 tradeoffs were
measured on two cold starts per configuration.

#### Skip covered scene drawing before the first preview

The render graph keeps preparing the first menu preview and drawing
the opaque loading panel while asynchronous pipelines are pending.
It skips the covered 3D prepass, main pass, and post-processing until
the preview can execute a complete draw under the panel. The
render acknowledgment checks whether the draw was skipped. After
the first preview has a result, the startup resource is removed.
The prototype used the same UI, native window size, HDR, and 4× MSAA.

Three cold release pairs per stage used 2880×1920, fixed 120 Hz,
fullscreen Mailbox and the experimental HDR cover. GPU queries were
off. The frames below were sampled after the first presentation and
before the first preview acknowledgment.

| Stage and renderer | CPU readiness p95 | p99 | Peak | Samples above 8.33 ms |
| --- | ---: | ---: | ---: | ---: |
| Stage 1, original | 4.19 ms | 5.20 ms | 8.25 ms | 0 / 446 |
| Stage 1, skip covered draws | 2.42 ms | 2.79 ms | 3.44 ms | 0 / 713 |
| Stage 26, original | 5.59 ms | 6.60 ms | 9.26 ms | 2 / 345 |
| Stage 26, skip covered draws | 2.88 ms | 4.95 ms | 11.12 ms | 1 / 506 |

With this sample size p99.9 would pick the maximum in each group.
The Stage 26 outlier had 9.92 ms in pre-submit work and 1.20 ms
in graph submission. All four groups stayed within the CPU budget
in the 250 ms after preview acknowledgment. In that window p99 is
the peak for each group. It moved from 5.92 to 6.58 ms on Stage 1
and 5.46 to 6.77 ms on Stage 26. The optimization reduced covered
draw work and left other cold setup and presentation costs visible.

The integrated release drew the opaque panel and a complete
preview on Stages 1 and 26 in both the default FIFO configuration
and the experimental HDR cover configuration. Separate screenshot
runs captured both checkpoints. Some very early screenshot requests
returned black in both the original and prototype runs, so those
captures do not establish every displayed frame. The integrated
Stage 26 SDR-to-HDR switch stayed within the CPU budget through the
cover and return. A short Stage 26 race launch, countdown, and
18-second steering replay also stayed within the CPU budget. The
race presentation capture still included the periodic surface waits.

#### Cold startup CPU tail after skipping covered scene draws

A Stage 26 outlier in the first covered-draw comparison spent
9.92 ms before graph submission and had 37 pipelines pending.
A nearby app frame took 15.75 ms, including 7.18 ms in Update.
A subsequent optimized probe split the render preparation region
and counted newly extracted mesh and image assets. Its Stage 26
cold starts kept HDR, 4× MSAA, native 2880×1920 and fixed 120 Hz.
All used the integrated preview cover, fullscreen Mailbox and
the experimental HDR handoff. Standard audio was muted and GPU
timestamp queries were disabled.

Six fresh-cache launches per arm compared the usual worker
settings, two async workers, and the usual async worker count at
a lower Linux scheduler priority. The two-worker arm retained
the original compute pool's eight-thread limit on this host.

| Async pool | Median first frame | Median preview ready | Covered render p99 / p99.9 / peak | Render overruns |
| --- | ---: | ---: | ---: | ---: |
| Normal | 552 ms | 1,212 ms | 3.08 / 3.49 / 3.50 ms | 0 / 1,147 |
| Two workers | 1,104 ms | 2,048 ms | 2.82 / 4.56 / 4.74 ms | 0 / 1,823 |
| Lower-priority workers | 544 ms | 1,194 ms | 3.85 / 7.74 / 10.70 ms | 1 / 1,089 |

The lower-priority arm also had four app frames over 8.33 ms in
one launch. Its 10.70 ms render frame had no newly extracted mesh
or image. Asset preparation took 0.13 ms. The interval covering
mesh setup, view creation and pipeline specialization took
3.08 ms, while render resource preparation took 3.57 ms, of
which the batch and phase-buffer write region accounted for
1.92 ms. The swapchain wait was 0.18 ms. The sample identifies
work outside asset upload and presentation. It does not isolate
which worker or render system caused the original outlier. Main
thread CPU readings from this probe were discarded because the
timing systems could run on different executor threads.

The earlier 11.12 ms CPU outlier was within a 33.33 ms Wayland
presentation interval. Presentation feedback lacks the game
frame identifier needed to pair the delayed buffer with that sample.

The next scratch release kept the default workers and compared
the integrated cover with a UI-only schedule while the preview
pipelines were pending. The variant omitted 3D batch preparation
and the corresponding phase-buffer writes and collection during
that interval. The UI-only schedule kept the UI and final window
blit. The full 3D schedule ran with its usual batch preparation
before the preview acknowledgment. The two arms alternated six
fresh-cache Stage 26 launches each. Main schedule CPU timestamp
systems were pinned to the main thread in this build.

| Covered render readiness | Integrated cover | UI-only and no hidden batches |
| --- | ---: | ---: |
| p99 | 3.08 ms | 2.28 ms |
| p99.9 | 3.70 ms | 4.22 ms |
| Peak | 4.19 ms | 4.46 ms |
| Samples above 8.33 ms | 0 / 1,091 | 0 / 1,502 |
| Median time to first frame | 547 ms | 549 ms |
| Median time to preview acknowledgment | 1,190 ms | 1,256 ms |

Neither arm had an app or render overrun during visible loading
or the first 250 ms after reveal. A Stage 1 smoke test passed and
separate Stage 26 captures showed the opaque loading panel and
complete track. The UI-only schedule lowered ordinary frame work
but did not improve the tail or reproduce the earlier hitch.
Across both experiments, all 12 launches with the current worker
and covered-draw settings had zero visible covered render
overruns. The exact cause of the previous 11.12 ms frame remains
unverified. The worker and batch scheduling changes stayed in the
scratch builds.

#### Dedicated startup loading camera

A scratch release drew an opaque loading panel with a single-sample 2D
camera and left the scene camera inactive until that panel submitted.
It then prepared the 3D preview with the scene camera's window output
disabled, retaining the existing graphics acknowledgment before removing
the cover. One arm kept the existing mesh gate, which withholds the first
presentation until the preview meshes are resident. The control used the
same scene camera for startup and preview. Replays used native
2880×1920, 100% scaling, fixed 120 Hz, fullscreen Mailbox, HDR and
4× MSAA on AC power. The comparisons muted audio and skipped both GPU
timestamp queries and screenshot readback.

| Fresh-cache starts | Median first presentation | Median preview acknowledgment | Covered render p99 / p99.9 / peak | Render samples above 8.33 ms |
| --- | ---: | ---: | ---: | ---: |
| Stage 26, existing, four starts | 560 ms | 1,184 ms | 3.15 / 6.45 / 6.45 ms | 0 / 694 |
| Stage 26, early 2D, four starts | 440 ms | 1,179 ms | 13.30 / 151.05 / 151.05 ms | 8 / 582 |
| Stage 26, 2D with mesh gate, four starts | 615 ms | 1,187 ms | 3.23 / 3.87 / 3.87 ms | 0 / 610 |
| Stage 1, existing, two starts | 427 ms | 1,144 ms | 2.85 / 4.85 / 4.85 ms | 0 / 421 |
| Stage 1, early 2D, two starts | 375 ms | 1,077 ms | 5.01 / 549.24 / 549.24 ms | 2 / 232 |
| Stage 1, 2D with mesh gate, two starts | 982 ms | 1,110 ms | 3.77 / 3.77 / 3.77 ms | 0 / 74 |

The early 2D path exceeded the render deadline on the activation frame
in all six cold starts. Stage 26 spent 102–151 ms getting that frame
ready, including less than 0.07 ms waiting for a swapchain image. It
also exceeded the budget again during track preparation in each
of those launches. Stage 1 took 34 and 549 ms on the activation
frame. Its 549 ms sample coincided with a 550 ms Wayland presentation
interval. Even the seeded-cache Stage 26 replay had a 43 ms activation
frame. The mesh gate hid the initial activation work and the preview
upload before first presentation. It extended time to the first buffer
and recorded 8.69 ms and 12.93 ms readiness samples during the first
250 ms after reveal in one cold Stage 1 run and the warm Stage 26 run
respectively. The control had no render overruns in either of those
windows in this set. Separate captures showed the opaque loading message
and the complete track. One additional replay started in SDR, applied
HDR through Settings, verified 4× MSAA at race countdown and finished
18 seconds of Stage 26 driving. Its HDR return peaked at 5.99 ms of
render readiness, with one 9.38 ms readiness sample during driving.

Five subsequent launches collected native Vulkan timestamps in a
separate memory buffer. Two cold Stage 1 activation frames took
532–585 ms. Native allocation calls on the render thread summed to
8.09–9.28 ms, and individual allocations stayed under 6 ms. The frame
spans overlapped dozens of native graphics and compute pipeline calls
on asynchronous workers. The longest graphics pipeline calls took
49–53 ms each. A seeded-cache Stage 26 activation still took 67.57 ms
while native pipeline creation peaked at 0.17 ms per call.

With the 3D camera's output set to Skip, Bevy still prepares
its first window blit pipeline and can wait for its compilation.
A follow-up gave the 2D camera the scene's blit key by drawing
the loading screen first and using its normal replacement output.
This kept the same covered 3D workload. Three fresh-cache
Stage 26 launches still took 93–122 ms on the activation frame
and the seeded-cache launch took 63 ms. Two fresh-cache Stage 1
launches took 43 and 96 ms. Adding the mesh gate again hid those
overruns in one fresh-cache launch per stage. The gated Stage 26
run presented at 608 ms, compared with the existing path's
560 ms median, and acknowledged the preview at 1,163 ms. There is
no demonstrated smoothness advantage to adding the extra camera.
The separate camera and its blit changes stayed in the scratch builds.

#### Stage 26 game-side frame budget

Four one-minute release replays used the same Stage 26 seed (2),
lineup and followed driver (slot 4). Sampled car positions and progress matched at
the shared simulation ticks. The runs used 2880×1920, 100% scale,
fixed 120 Hz, fullscreen Mailbox, HDR and 4× MSAA on AC power with
muted audio. They buffered trace output in memory. Two runs collected
GPU durations and polled GPU clocks, and two used CPU and presentation
timings alone.

The four baselines recorded 12 driving CPU render-readiness overruns
and five app schedule overruns at 8.33 ms. Readiness excludes swapchain
preparation. Peak readiness was 10.62 ms and peak app time was 10.32 ms.
The earlier cluster at 9.3 s did not recur. The new overruns included
frames near 0.35, 11.08, 19.34, 45.31 and 57.27–57.43 s. The two GPU
runs recorded 44 GPU durations over 8.33 ms. Of those, 43 were reported
in or within 120 ms after a display gap longer than 40 ms. A single
8.60 ms sample remained away from those gaps with nominal GPU clocks
on both bracketing readings.

A detailed build measured render preparation by stage and timed
presentation systems on their executing thread. A pair with GPU
queries recorded no overruns across 14,577 GPU samples away from
long gaps with nominal core and memory clocks. The largest CPU
render frame reached 11.96 ms, with 8.05 ms before graph
submission and 3.91 ms in that submission span. It acquired a
swapchain image in 0.15 ms and extracted no new mesh or image.
Another 9.12 ms app sample spent 7.96 ms in PostUpdate. The
instrumented system bodies lacked a corresponding spike, which
left the exact cause of the app delay open.

Replacing one index-buffer write per terrain index with a bulk
copy gave 0 versus 2 render overruns and 0 versus 1 app overruns
in one 18-second and one 60-second CPU-only pair. Render p99.9
was 7.02 versus 7.34 ms. The comparison is too small to attribute
the tail change to upload, and neither path exceeded 0.45 ms in
the upload system. The bulk-copy variant remained a probe.

The terrain painter traversal is a measured recurring CPU cost.
It formerly rebuilt and compared the entire index list every
frame. Each face owns an exclusive contiguous index range. The
updated traversal checks the first index at the destination and
rewrites just the ranges that have moved. It truncates the
index list when the overview mask hides faces. The render
world still compares the index stream before uploading it.

| Two 18-second Stage 26 replays per arm, GPU queries off | Rebuild indices | Update indices in place |
| --- | ---: | ---: |
| Terrain sort median thread CPU | 0.288 ms | 0.246 ms |
| Terrain sort p99 / p99.9 thread CPU | 0.413 / 0.511 ms | 0.368 / 0.469 ms |
| Terrain sort peak thread CPU | 1.059 ms | 0.713 ms |
| Main-loop p99.9 / peak | 6.769 / 7.823 ms | 6.268 / 7.046 ms |
| Render readiness p99.9 / peak | 7.309 / 8.360 ms | 7.018 / 8.168 ms |
| Render readiness overruns | 1 / 5,192 | 0 / 5,180 |

Both arms had zero app overruns. A third arm expanded a list of
face ranges only when its order changed and had similar sort
cost at the expense of two extra buffers. A separate verification
replay checked the in-place index stream against the original
traversal on every terrain sort. The in-place change saves CPU
time and scratch storage. These short runs do not establish a
bound on rare CPU render overruns.

A final matched one-minute pair also completed with zero app and
render overruns in both arms. Terrain sort median thread CPU fell
from 0.287 to 0.231 ms. Render readiness p99.9 fell from 6.95 to
6.72 ms. The updated traversal stayed within the CPU render budget
in all 13,819 timed driving frames across its three measurement
runs. The three controls recorded one overrun in 13,805 frames.

The four terrain unit tests passed. Both terrain readback fixtures
passed serially on software Vulkan. The independent multisampled
transparency fixture returned the same unexpected blend pixel on
the unmodified baseline and the updated tree.

One further one-minute control pinned both app timers to the same
thread and traced long waits. Its 9.01 ms app schedule spent 1.91 ms
on the app thread. Two futex waits in Bevy's multithreaded schedule
executor accounted for 3.65 ms. The PostUpdate visibility bracket
measured 3.77 ms and includes time waiting for the scheduler. The
relief sort in the same app frame used 0.11 ms thread CPU. The waits
identify where the app was parked and leave the delaying worker or
system unverified. Two independent render overruns peaked at 8.57 ms
and included 3.69–3.90 ms of graph submission. Both had zero extracted
assets and no render-thread futex wait above the probe's 1.5 ms
threshold. The remaining app and render tails are open.

#### Stage 26 GPU check after reusing terrain indices

Three matched one-minute replays used the updated terrain order with
the same Stage 26 seed, lineup, followed driver and throttled inputs.
The native release settings remained 2880×1920, 100% scale, fixed
120 Hz, fullscreen Mailbox, HDR and 4× MSAA on AC power. Audio was
muted. Two runs enabled GPU timestamp queries and polled GPU clocks.
The CPU-only control left both probes off. Sampled car positions
and progress matched at shared simulation ticks.

| Driving measurements | Samples | p99 | p99.9 | Peak | Above 8.33 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| GPU, all samples | 15,465 | 7.66 ms | 8.92 ms | 13.22 ms | 38 |
| GPU, away from long presentation gaps | 15,276 | 7.60 ms | 7.83 ms | 8.04 ms | 0 |
| GPU, away from gaps with nominal bracketing clocks | 15,156 | 7.60 ms | 7.83 ms | 8.04 ms | 0 |
| CPU render readiness, queries on | 16,151 | 6.78 ms | 7.82 ms | 9.22 ms | 5 |
| CPU render readiness, queries off | 8,535 | 6.37 ms | 7.00 ms | 9.92 ms | 1 |

The earlier 8.60 ms nominal-clock GPU overrun away from gaps did
not recur. All 38 new GPU overruns were reported inside the window
from 20 ms before to 120 ms after a presentation gap longer than
40 ms. The largest timed passes at most peaks in those windows were
ground rendering and solid or relief geometry. The clock readings
bracket asynchronous diagnostics delivery and approximate GPU conditions.
Both timing modes stayed within the main app schedule budget.

The CPU-only render overrun spent 5.60 ms in Bevy's Prepare stage,
including 4.17 ms around phase-buffer collection and flushing.
It waited 0.20 ms for a swapchain image and extracted no new mesh
or image. The GPU-query runs included 2.99–4.64 ms graph submission
spans on their late frames. The 9.92 ms control sample establishes
a render-readiness tail with GPU queries disabled.

Two further CPU-only one-minute runs recorded Vulkan calls in a
separate memory buffer. They had one late render frame across 16,960
driving samples. It reached 8.53 ms at 5.710 s with 4.60 ms in
graph submission and 0.29 ms in swapchain acquisition. The
first GPU-query run had an 8.83 ms CPU frame at 5.712 s with
4.64 ms in graph submission. The position samples put those
events near the opening straight at approximately (0, 232) m.
The other three runs met the budget around that point.

The late native frame's primary Vulkan submit took 0.78 ms and
included 53 command buffers, a normal count in these replays.
The trace found no overlapping slow native buffer allocation.
Native timestamps cover calls into the driver and leave the
remaining graph time unattributed. This is a second CPU lead
alongside the phase-buffer preparation spike.

#### Stage 26 CPU submission and buffer preparation

Five native release replays retained the updated terrain sorting,
the Stage 26 seed-2 roster and followed driver, fixed 120 Hz at
2880×1920, HDR, 4× MSAA, fullscreen Mailbox and AC power. Three
ran for 18 seconds and two for a minute. All left GPU timestamp
queries off and used a scratch build with encoder and wgpu CPU
timers. Three also traced Vulkan. The five runs paired
24,631 render samples with their final queue flush and recorded
two readiness overruns. Sampled car positions and progress matched
at shared simulation ticks.

One run caught two frames near the earlier 5.71 s submission
spike. At 5.678 and 5.710 s, encoder index 2 used 2.31 and 2.12 ms
of worker CPU. The tasks waited 0.01 and 0.15 ms to start. Encoder
finalization for the entire batch took 2.40 and 2.36 ms. The
subsequent queue call took 1.35 and 1.34 ms, with the principal
Vulkan submits taking 0.37 and 0.38 ms. Those frames took 7.72 and
7.53 ms of CPU readiness. The original over-budget frame in this
part of the race did not recur, while the smaller samples identify
extra encoder CPU work in the same area.

One independent overrun was an 8.58 ms frame at 16.66 s with
2.24 ms in the wgpu queue call. Device maintenance accounted for
1.37 ms of that span, including 1.33 ms of thread CPU. The initial
locks took about 0.002 ms. The other overrun reached 9.45 ms at
38.18 s with 7.51 ms of preparation and 1.94 ms in the graph.
The largest measured preparation interval for that frame was
resource setup at 1.20 ms. The detailed preparation stages account
for only part of its measured time.

Separating buffer collection and flushing caught three slow flush
intervals at 2.20, 3.00, and 3.00 ms, with accompanying collection
times of 0.08–0.11 ms. Across all five runs' frames above 7.00 ms,
the slowest measured collection interval was 0.53 ms. This
narrows the earlier combined bracket to flushing as the repeatable
lead. The 9.92 ms frame from the earlier combined trace remains
unmatched. These are wall-clock intervals around render stages
and include schedule waits.

A label capture used a separate memory buffer with disjoint writes
to recover the Vulkan command lists in order. wgpu adds a
resource-transition command before each logical command buffer.
The resulting groups mapped encoder index 2 to the light-clustering
passes in all 16 submissions in the 5.65–5.77 s window. This was a separate replay and the
encoder was within budget there. The match identifies the repeated
encoder slot and leaves the cause of the slow finalization open.

Stage 26 leaves the local car lights hidden during daylight. A
disposable follow-up set the scene camera's `ClusterConfig::None`
for daytime and retained the default cluster configuration at
night. The control completed. The daytime variant exited before
the first presentation. Bevy still prepared a GPU clustering
dummy texture from the zero-sized grid and wgpu rejected its
width. The same startup failure prevented the planned night-stage
replay of that variant. The camera change stayed in the scratch
build.

#### CPU light clustering and night car lamps

The release replay compared Bevy's default GPU clustering with CPU
assignment via `GlobalClusterSettings` before the first frame. A
third arm kept GPU clustering and omitted the car spotlights and
point lights while leaving their emissive surfaces intact. The
tests used native fullscreen 2880×1920, 120 Hz, Mailbox, HDR, and
4× MSAA on AC power. Stage 26 was daytime with 11 hidden lamps.
Stage 24 was night with 11 visible lamps at countdown. The fixture
validated the stage and seed, and sampled positions and progress
matched at the shared simulation ticks.

CPU clustering removed one encoder in the typical Stage 26 frame.
Removing the hidden lamps left the GPU clustering encoder in place.
The 18-second run without GPU queries had zero CPU render-readiness
overruns in 2,539 samples with CPU clustering and one in 2,452
with GPU clustering. In the 60-second runs with a Vulkan copy and
wait trace, the CPU path had four overruns in 8,101 samples and
the GPU path had 24 in 7,822. Those runs have additional tracing
cost. CPU clustering recovered frame budget in both scenes and
became the startup default, with the local lights retained.
Both clustering modes completed a separate live SDR-to-HDR change
and returned from Settings to the Stage 24 menu preview.

The table shows separate 18-second replays with GPU timing queries.
Render readiness excludes swapchain acquisition. GPU times below
omit samples near presentation gaps longer than 40 ms.

| Stage and arm | CPU render p99.9 | CPU render overruns | GPU p99.9 | GPU overruns |
| --- | ---: | ---: | ---: | ---: |
| 26, GPU clustering | 9.76 ms | 60 / 2,345 | 8.51 ms | 3 / 1,800 |
| 26, CPU clustering | 8.58 ms | 5 / 2,366 | 7.78 ms | 1 / 2,177 |
| 24, GPU clustering | 9.83 ms | 24 / 2,338 | 9.75 ms | 65 / 1,962 |
| 24, CPU clustering | 8.24 ms | 2 / 2,359 | 9.19 ms | 50 / 2,111 |
| 24, GPU clustering without car lights | 8.21 ms | 1 / 2,353 | 7.60 ms | 0 / 2,180 |

Stage 24 race-start captures looked nearly identical for all three
arms. One unobstructed road crop was pixel-identical between the
CPU and GPU clustering images and differed by at most one
8-bit level per channel with the lamps removed. The lamps can
still affect surfaces and nearby cars later in the race. The
measurement supports evaluating emissive-only lamps during night
driving. The night GPU overruns with both clustering paths remain
open.

During the 60-second GPU-clustering trace the two longest observed
race flush intervals were 1.95 ms and 1.72 ms. The render thread
parked in Bevy's multithreaded render scheduler for 1.88 ms and
1.67 ms during those intervals. Each had 16 native buffer copies
totaling 72,732 or 85,736 bytes, near the 66,524-byte median of
the detailed frames. Buffer object creation calls totaled 0.008 ms
in each interval. There were no new Vulkan memory blocks, meshes,
or images. CPU clustering still performed comparable copies and
its longest observed flush was 0.88 ms. These timings point to a
worker or scheduling delay for the two captured flushes. They do
not identify the worker system or recover the original 9.92 ms
frame from the earlier trace.

The longer CPU-clustering replay also hit a 10.02 ms readiness
frame with only 0.88 ms of flushing. Queue maintenance used
2.26 ms, including 2.14 ms in wgpu's lifetime recycling bracket
and 1.93 ms of thread CPU in that bracket. The native submit was
0.37 ms. This leaves a separate submission-side cost to address.
A flush change should target a measured late worker or a proven
source of repeated writes. Preallocation alone has little scope
to help the two captured scheduler waits.

#### Emissive lamps on the built-in night stages

Moving night replays compared the current CPU light-clustering
path with and without the dynamic car spotlights and taillight
spill. The render settings were native 2880×1920, 120 Hz,
fullscreen Mailbox, HDR, and 4× MSAA. The camera followed the
same moving AI car after the local driver was eliminated.
The paired runs shared a race seed and matched progress and
positions at shared sampled ticks.

The results exclude samples from 20 ms before to one second
after the two requested screenshots, and GPU samples near
presentation gaps longer than 40 ms.

| Stage | GPU p99.9, dynamic lamps | GPU p99.9, emissive only | GPU overruns, dynamic lamps | GPU overruns, emissive only |
| --- | ---: | ---: | ---: | ---: |
| 8, The Fast & The Furious + The Radical | 8.63 ms | 7.60 ms | 36 / 2,016 | 0 / 2,084 |
| 20, Ghosts and Magic | 9.67 ms | 7.54 ms | 59 / 2,024 | 0 / 2,088 |
| 24, The Gun Run | 8.95 ms | 7.01 ms | 43 / 2,065 | 0 / 2,151 |
| 31, Space Walk | 9.60 ms | 7.53 ms | 81 / 1,947 | 0 / 2,045 |

The moving screenshots at ticks 410 and 930 showed the same
visible lamp-face glow and car shadows. Spill on the road and
nearby surfaces was subtle in the sampled views. Each stage
had zero GPU overruns in the emissive-only comparison.
Stage 8 still had one CPU render-readiness overrun at 8.71 ms
in that arm.

The game now uses emissive car lamps on night stages, including
custom stages that use the same lighting flag. The standard
directional light and Bevy shadow map remain in use. The
material update continues to turn off lamp emission for day
stages and update outline scale.

#### Stage 26 buffer-flush worker timing

A follow-up aligned worker copies to the existing Vulkan trace
without starting another run. The two GPU-clustering flushes
above 1.70 ms had different timelines:

| Render frame | Flush | Worker copy timing from flush start |
| --- | ---: | --- |
| 6140 | 1.95 ms | Copies across multiple workers stopped after 0.105 ms and resumed at 1.541 ms. |
| 7238 | 1.72 ms | One worker recorded 15 copies by 0.365 ms. The final 10,496-byte copy began at 1.710 ms. |

No recorded Vulkan copy or buffer creation call was long enough
to account for either gap. Both frames were within the 8.33 ms
readiness budget at 7.62 ms and 7.60 ms. The trace covered futex
waits on the app and render threads. It lacks queue-to-start and
CPU timings for the workers. The gaps could include runnable
delay, CPU work, or contention before recording a copy.

The Bevy flush set includes the indirect-parameter writers and
mesh instance and culling buffer writers. The first two paths
fan out into scoped compute tasks. A worker copy's size cannot
uniquely identify the system that scheduled it. The smallest
attribution trace should pair flush system start and finish
times with the scoped tasks' enqueue, start, and finish times.
Use thread CPU time for the tasks and compare with the copy
probe disabled to check for instrumentation overhead.

For a game-side comparison, Bevy supports spawning the 3D
camera with `NoIndirectDrawing`. It is a diagnostic control
for the indirect parameter work, with a potential increase
in draw submission cost. Compare full render readiness and
GPU time across Stage 26 and the Stage 24 night start before
considering it for the game.

The 10.02 ms CPU-clustering frame spent 2.14 ms in wgpu
`LifetimeTracker::triage_submissions`. That function drops
completed submission trackers and temporary resources. The
native trace recorded no command-pool reset taking at least
0.15 ms inside that interval. This measurement cannot split
tracker destruction, staging-buffer destruction, and the sum
of shorter native calls. It is a separate cost from waiting
for the flush workers.

#### Stage 26 flush scopes under CPU light clustering

A 60-second native release replay instrumented the two Bevy
buffer writers that spawn scoped tasks and the indirect build-job
writer. It recorded system and task spans with thread CPU time.
Worker spans were recorded when queue delay or wall duration
reached 0.35 ms. The earlier Vulkan per-copy trace was off.
The run used the CPU light-clustering path, native 2880×1920,
120 Hz, fullscreen Mailbox, HDR, and 4× MSAA.

| Frame | Flush | CPU render readiness | Observation |
| --- | ---: | ---: | --- |
| 9645 | 2.52 ms | 7.51 ms | The indirect writer used 2.38 ms of thread CPU, including a nested instance writer using 2.04 ms on the same thread. |
| 5218 | 1.71 ms | 6.03 ms | The same nesting used 1.57 ms of thread CPU, including 1.20 ms inside the instance writer. |
| 8903 | 1.32 ms | 6.40 ms | An indexed batch-set task queued for 0.11 ms and ran for 1.03 ms with 0.03 ms of thread CPU. |

Bevy's default `ComputeTaskPool::scope` polls the shared compute
executor while awaiting its tasks. It can execute other work
before returning. The two nested system spans count the same
thread CPU during their overlap. Their totals cannot be assigned
to buffer uploads or added together. The indexed batch-set task
in frame 8903 spent most of its wall time off CPU after it
started. Its timing does not distinguish preemption from a wait
inside the upload. The longest observed queue delay was 0.45 ms,
and neither of the largest flushes had a recorded task queued for
0.35 ms or longer. A comparison with work stealing disabled only
for those scopes could test whether the nested execution matters
to the full frame. These measurements do not establish that such
a change would reduce readiness time.

There were two CPU render overruns in 8,538 samples at 9.02 ms
and 8.36 ms. Their flushes took 0.27 ms and 0.35 ms. wgpu device
maintenance took 1.93 ms and 1.56 ms within their submit spans.
The first included 1.83 ms of completed-submission recycling and
1.62 ms of CPU in that recycling span. The native queue submits
took 0.47 ms and 0.51 ms. Every sampled app frame was within the
budget. This replay puts queue maintenance ahead of buffer
flushing for the remaining readiness overruns it reproduced.

#### Stage 26 bursts of completed queue submissions

A 60-second release replay used the same native 2880×1920,
120 Hz Mailbox, HDR, 4× MSAA, and CPU light-clustering setup.
It added a native Vulkan trace that records buffer lifetime,
descriptor cleanup, command-pool resets, and timeline semaphore
counter values into memory. The native buffer filled at 44.04 s
of driving. Both readiness overruns were in the captured prefix.

A normal advancing poll observed three completed submissions.
Six-value advances coincided with retiring about twice the
resources in one call. Counts here cover the interval from each
counter result to the next counter poll on the same semaphore.

| Completion advance | Polls | Median pool resets | Median buffer destructions | Median time inside native pool resets |
| --- | ---: | ---: | ---: | ---: |
| 0 | 6,137 | 0 | 0 | 0.000 ms |
| 3 | 6,010 | 14 | 88 | 0.125 ms |
| 6 | 37 | 28 | 169 | 0.354 ms |

The two late render frames followed six-value advances:

| Frame | CPU render readiness | Maintenance wall / CPU | Native pool resets | Native buffer destructions |
| --- | ---: | ---: | ---: | ---: |
| 7459 | 8.89 ms | 1.45 / 1.43 ms | 28 in 0.44 ms | 184 in 0.07 ms |
| 7513 | 10.03 ms | 1.33 / 1.31 ms | 28 in 0.41 ms | 176 in 0.07 ms |

Both fence queries finished within 0.01 ms. These maintenance
intervals are primarily CPU execution while processing two
frames' worth of completed work. Native pool resets account
for the largest measured Vulkan cost. Most destroyed buffers
were transfer-source-only buffers, consistent with staging
writes. Their native destruction is a small share. Tracker
drops, allocator bookkeeping, and other work outside the
traced API calls remain grouped in the higher-level timing.
There were two render overruns and zero app overruns in
8,382 samples. The slower frame also had 6.66 ms of render
work before graph submission, so its 1.70 ms miss cannot be
recovered by reducing maintenance alone.

The native trace around the slower queue calls shows three
submits per ordinary frame, with 37, 1, and 1 Vulkan command
buffers in that order. The Bevy and wgpu paths account for
the graph submission, Bevy's unconditional post-graph
screenshot and readback submission, and the swapchain
transition for presentation. The race replay requested no
screenshots or GPU timing queries. Skipping an empty post-graph
submission is a candidate comparison. That submit also polls
completion, so the comparison should measure retirement cadence
and full readiness. Another lever is fewer graph encoders and
temporary staging buffers per frame.

#### Skipping Bevy's idle screenshot and readback submission

One disposable release binary ran two 60-second Stage 26 replays
at native 2880×1920, 120 Hz, Mailbox, HDR, and 4× MSAA with
CPU light clustering. The candidate skipped the post-graph
encoder and its submit when both the screenshot-target map and
the requested readback list were empty. The control always
submitted the encoder. Stage, seed, car progress, and positions
matched at the shared sampled simulation ticks.

| CPU timing | Control p99.9 | Skip idle submit p99.9 |
| --- | ---: | ---: |
| Render readiness | 6.63 ms | 7.02 ms |
| Post-graph phase including present | 1.46 ms | 0.60 ms |
| Readiness plus post-graph phase | 7.40 ms | 7.57 ms |

Render readiness excludes surface acquisition. The combined
median was 5.55 ms for the control and 5.47 ms for the
candidate. The control had no readiness overruns in 8,769
samples and the candidate had one in 8,805. The combined
interval had one and two overruns respectively. The combined
interval includes the presentation call and is a CPU timing,
with no direct mapping to dropped presentations.

Between consecutive native presents, the trace confirmed
three queue submits per frame in the control and two in
the candidate. The usual nonzero completion advance therefore
changed from three to two. The control had 52 advances of six
submissions, and the candidate had 446 advances of four.
Both represent two frames of completed work. That is about
0.6% versus 5.1% of the respective rendered frame counts.
Median command-pool resets on those polls were 28 and 26,
taking 0.42 ms and 0.40 ms in native reset calls. The
candidate removed a small submission and its completion
poll. In this comparison it shifted more cleanup onto
subsequent graph submissions and raised the combined tail.

A separate candidate run changed SDR to HDR through Settings,
returned from the modal, saved a native-resolution race screenshot,
and read back the expected storage-buffer bytes. The production
renderer keeps the existing submit. Reducing the per-frame
resource and encoder work remains a more direct way to reduce
the cost of each retirement batch.

#### Stage 26 shadows, direct drawing, and a poll-only submission path

Four 60-second Stage 26 release replays used the same scratch
binary and native fullscreen 2880×1920, fixed 120 Hz, Mailbox,
HDR, 4× MSAA, and CPU light clustering. The fixture checked the
race camera and shadow settings. Track, seed, and sampled race
positions and progress agreed. The three changes were evaluated
individually.

The shadow variant disabled the one 60-metre directional map
while keeping the sun and the authored scenery. The direct
variant added Bevy's `NoIndirectDrawing` when spawning the
scene camera. The poll-only variant used the normal post-graph
submit for screenshot or readback requests and used
`RenderDevice::poll(PollType::Poll)` otherwise.

| Arm | Readiness median | Readiness p99.9 | Readiness plus post-graph p99.9 | Two-frame cleanup polls |
| --- | ---: | ---: | ---: | ---: |
| Control | 5.06 ms | 6.77 ms | 7.53 ms | 58 / 8,782 |
| Shadow map off | 4.80 ms | 6.27 ms | 7.03 ms | 18 / 9,192 |
| Direct drawing | 4.52 ms | 6.38 ms | 7.06 ms | 401 / 9,308 |
| Poll-only | 5.11 ms | 6.83 ms | 7.55 ms | 123 / 8,782 |

The combined CPU timing includes native present. All four had
zero CPU render-readiness overruns. Direct drawing had one
combined interval over 8.33 ms and two app wall-time overruns
with only 1.71 ms and 2.23 ms on the app thread. The other arms
had no app or combined overruns. Native graph submission sizes
fell from 37–40 Vulkan command buffers in control to 28–31
without the map and 27–30 with direct drawing. The poll-only
path removed the single empty submit and preserved its poll.
Its combined tail was within 0.03 ms of the control.

Three short replays in reverse order included GPU timings
and screenshots. These comparisons exclude the first second
after the race-start screenshot. GPU samples also exclude
the window around long presentation gaps.

| Arm | CPU readiness p99.9 | GPU p99.9 | GPU maximum | GPU overruns |
| --- | ---: | ---: | ---: | ---: |
| Control | 7.31 ms | 7.46 ms | 7.67 ms | 0 / 2,176 |
| Shadow map off | 6.48 ms | 6.77 ms | 7.72 ms | 0 / 2,304 |
| Direct drawing | 7.15 ms | 7.29 ms | 7.42 ms | 0 / 2,382 |

The shadow-off images remove soft contact shading under
the cars and make the close truck wheels look less grounded.
Direct drawing retained the race-start shadow and looked
similar to the control. The shadow map is worth simplifying
given the measured tail headroom. The direct path also
recovered CPU headroom, with more pooled retirement bursts
and app wall-time spikes in this comparison. The production
renderer keeps its current settings pending a visual
replacement for the shadow map or broader evidence for direct
drawing. The poll-only comparison provided little overall gain.

#### Tuning Bevy's directional shadows on Stage 26

The release replay kept Bevy's directional shadow map enabled
and varied one setting at a time. Five 18-second chase-camera
arms used native 2880×1920, 120 Hz, Mailbox, HDR, 4× MSAA, and
CPU light clustering on AC power. The fixture verified resolution,
camera filtering, and cascade distance. Stage, seed, and
sampled positions and progress matched across runs. GPU timings
exclude samples around presentation gaps longer than 40 ms.

| Shadow option | CPU readiness p99.9 | GPU median | GPU p99.9 |
| --- | ---: | ---: | ---: |
| 2048, Gaussian, 60 m, rims cast | 6.72 ms | 6.21 ms | 7.36 ms |
| 1024 map | 7.37 ms | 6.18 ms | 7.37 ms |
| Hardware 2×2 filter | 7.09 ms | 5.97 ms | 6.99 ms |
| Rims excluded from casting | 6.86 ms | 6.19 ms | 7.33 ms |
| 40 m cascade | 7.20 ms | 6.17 ms | 7.34 ms |

All five primary arms stayed within the CPU readiness budget.
The 40-metre arm recorded one GPU overrun outside long
presentation gaps. Its nominal-clock samples stayed in budget.

A reverse-order repeat included two moving-race screenshots
and omitted samples within one second of each capture, beginning
20 ms before it. GPU p99.9 was 7.35 ms for the control,
7.22 ms for 1024, and 6.99 ms for hardware filtering. The
hardware-filter gain of about 0.36 ms repeated. At native
resolution it produced noticeably harder, jagged edges under
the followed car. The hardware repeat had two CPU readiness
overruns at 9.66 ms and 8.67 ms, mostly in graph submission.
The capture does not establish a link between those CPU spikes
and the filter. The smaller map gave a broader soft edge and
little repeatable speedup.

Two trackside replays captured the same moving race ticks at
60 and 40 metres. At tick 410, a visible car was about 54 metres
deep in both views. Its contact shadow was visible at 60 metres
and dropped out at 40. The trackside camera starts roughly
51 metres from its subject, given the authored camera offset.
The chase captures also included a visible opponent at about
59 metres of view depth, with the followed car at about 8 metres.
The common 60-metre reach serves both views. The 40-metre
setting gave little measurable GPU benefit and dropped visible
shadows in the matched trackside capture.

The production renderer retains the 2048 map, Gaussian filter,
existing casters, and 60-metre reach. Hardware filtering is a
measured GPU headroom tradeoff with a visible quality cost.

#### Release acceptance after the night lamp change

A release build from `50e8ec9` ran with a disposable input
fixture and additional timing logs. The renderer and its
dependencies used the pinned committed versions. The replay
exercised the regular menu, native 2880×1920 at 100% scale and
fixed 120 Hz, HDR, and 4× MSAA on AC power. The stock replays
used fullscreen FIFO. Audio was disabled in isolated replay
preferences. The fixture verified the camera settings, the
race seed, the absence of local spot and point lights, and the
directional shadow map. Timing and Wayland feedback were
buffered in memory until exit.

Two cold stock starts used fresh per-run shader caches. First
presentation took 879 ms and 368 ms. From first present through
Settings entry, each had two CPU readiness overruns. The maxima
were 11.98 ms and 9.82 ms, and the repeat had an app overrun at
12.04 ms. Both issued ten interleaved HDR and MSAA edits and
closed Settings within about 8 ms with HDR and 4× MSAA confirmed.
Neither had a CPU readiness or app overrun from opening Settings
through the following home-menu interval. GPU queries were off
for the cold Settings runs.

One cold comparison enabled the experimental 2D HDR cover and
fullscreen Mailbox. First present took 427 ms. It completed
the same edits and final settings verification. It recorded
11.83 ms of readiness during the edit sequence and 10.85 ms
just after returning home. There are too few cold samples to
rank initial startup times across presentation modes.

The stock races used one minute of driving on the same seed
with GPU timing and clock sampling. Driving GPU values exclude
samples around presentation gaps longer than 40 ms.

| Stage | Driving CPU readiness p99.9 / maximum | CPU readiness overruns | GPU p99.9 / maximum away from gaps | GPU overruns away from gaps |
| --- | ---: | ---: | ---: | ---: |
| 8 | 6.49 / 8.25 ms | 0 / 7,119 | 8.00 / 9.27 ms | 5 / 6,996 |
| 24, repeat | 6.32 / 8.52 ms | 1 / 7,132 | 7.78 / 8.32 ms | 0 / 7,031 |
| 26 | 6.42 / 6.82 ms | 0 / 7,009 | 8.87 / 9.51 ms | 40 / 6,784 |

No driving app sample in these three runs exceeded 8.33 ms.
The earlier Stage 8 CPU miss did not recur. The Stage 24 miss
had 5.83 ms of render work and 2.69 ms in graph submission.
The initial Stage 24 run lost focus. All 251 of its CPU
readiness overruns occurred while unfocused, so the table
uses the repeat. Race loading and countdown stayed within
the CPU and GPU budgets in the table runs after the same
GPU gap exclusion.

With both adjacent GPU clock samples at or above 1700 MHz
core and 2800 MHz memory, Stage 8 had one late GPU sample in
6,717, Stage 24 had zero in 6,754, and Stage 26 had one in
6,256. This is a sampled-clock association. It does not
establish why clocks were lower in other samples. The first
second of the home menu also showed GPU overruns on all
three race launches, peaking at 10.35 ms.

This pass confirms the rapid Settings sequence and the
Stage 24 GPU improvement. It leaves repeatable CPU misses
in the first rendered startup frames and GPU tail work
during racing and initial menu reveal.

#### First preview upload in stock Linux startup

Three fresh-cache native traces of the stock FIFO path each
reproduced an over-budget render frame 2 after first presentation.
Readiness ranged from 9.26 to 11.68 ms. Swapchain acquisition
took 0.06–0.16 ms, and the native queue submit calls in each
frame's timing window summed to 0.20–0.29 ms. Asynchronous
compute pipeline creation overlapped all three intervals.
That overlap alone does not establish render-thread contention.

A detailed release replay alternated the stock path with just
the existing first-presentation gate enabled. Both arms kept
the stock FIFO mode, allocator, and HDR Settings path. The
replays ran fresh shader caches on AC at native 2880×1920,
fixed 120 Hz, HDR, and 4× MSAA with GPU queries off. The
replay and render phase timings were disposable instrumentation.

| Startup track | First present, stock | First present, gate | Visible loading render overruns, stock | Visible loading render overruns, gate |
| --- | ---: | ---: | ---: | ---: |
| Stage 1, two launches per arm | 357–400 ms | 335–385 ms | 2 / 148 | 0 / 158 |
| Stage 26, two launches per arm | 426–446 ms | 472–491 ms | 2 / 145 | 0 / 130 |

All four stock misses were on frame 2, when the preview
worker's result was first installed and the renderer
prepared its assets. The Stage 1 frames extracted 65
meshes and two images, with 5.41–6.67 ms in asset preparation.
Stage 26 extracted 218 meshes and two images, with
5.79–10.15 ms in asset preparation. The slowest stock
sample took 15.07 ms to get ready. The gate still incurred
the upload but did so before the first presentation. It
released with the mesh residency check satisfied in all
four runs. Peak render readiness during the visible
loading interval was 4.90 ms with the gate.

Linux now installs the preview gate for normal startup.
The existing timeout and preview failure paths apply.
The experiment isolated this change from the experimental
2D HDR cover and Mailbox flags.

The same replay also exercised rapid Settings edits.
Five later render overruns, ranging from 11.44 to 17.96 ms,
occurred across both arms while Settings was open. The
early render-resource preparation bracket was 9.66–15.57 ms
on those frames, with no newly extracted meshes or images.
These repeat a separate Settings issue and are outside
the startup gate's lifetime.

#### MSAA allocations during rapid Settings edits

Two cold release replays per arm used the stock Linux path,
native 2880×1920, 120 Hz FIFO, HDR, and an initial 4× MSAA
camera. Each arm sent twelve regular Settings control
activations at least 25 ms apart and ended at HDR and 4× MSAA.
The fixture logged the settings actually applied to the scene
camera. A disposable variant deferred MSAA until Back, matching
the stock policy for HDR edits.

| Arm | Camera quality changes while editing, per run | Full-size images created while editing, per run | Readiness overruns | Worst readiness |
| --- | ---: | ---: | ---: | ---: |
| HDR-only, stock | 0 | 0 | 0 / 201 | 5.46 ms |
| MSAA-only, stock | 12 | 20 | 3 / 190 | 53.06 ms |
| Interleaved, stock | 6 | 10 | 2 / 200 | 55.03 ms |
| Interleaved, deferred MSAA | 0 | 0 | 0 / 202 | 4.16 ms |

The first four main overruns occurred on the first 2×-to-4×
camera change with HDR still enabled. Each coincided with
creation of full-resolution 4× HDR color and depth images.
One 256 MiB Vulkan device-memory allocation took 9.40,
13.72, 49.39, or 51.46 ms in the four slow frames. The
53.06 ms frame was followed by an 8.60 ms frame dominated
by graph submission, with no matching large allocation.
The CPU measurements exclude surface acquisition.

The stock renderer has a short texture cache retention window.
Rapid cycles let unused attachments age out before they are
requested again. Stock HDR already waits for Back, so the
cancelled HDR-only requests left the active targets alone.
Deferred MSAA prevented any rebuild on the two interleaved
runs that ended at their original settings.

A follow-up waited until after the camera update to verify
a new final setting. When 4× was changed to 2×, the stock
replay peaked at 5.46 ms in the Settings and return interval.
The deferred replay committed 2× on Back and peaked at
6.35 ms. Both verified the final camera and saved preference.

Two pairs instead started at 2× and selected 4× for the
first time. Stock rendered a 13.96 or 19.00 ms frame
while Settings was open. Deferral kept the editing interval
under 2.75 ms but produced a 14.80 or 15.53 ms frame upon
return to the menu. The deferred frames still created the
full-resolution 4× attachments and allocated a 256 MiB
block, which took 9.68–9.76 ms. All four finished with
HDR and 4× MSAA applied and saved.

Deferring MSAA can eliminate work for superseded requests.
A genuine change to 4× still needs an allocation strategy
that keeps submitted frames on time. The deferral remained
a scratch experiment.

#### On-demand MSAA handoff under the Settings cover

Native Stage 26 release replays compared a confirmed 2×-to-4×
MSAA change at 2880×1920, fixed 120 Hz FIFO, 100% scale, and HDR.
Every arm deferred MSAA edits until Back. The smaller-block arm
changed only wgpu's memory hint to `MemoryUsage`. The cover arm
used the existing Linux Settings cover and procedural spinner,
retired the old scene targets after a cover presentation, and
prepared the required color and depth targets on demand in a worker.
The cover waited for the new pipelines and an offscreen scene
draw before closing.

| Cold-cache arm | Runs | CPU render overruns from Back through 250 ms after close | Worst CPU render readiness | Back to close |
| --- | ---: | ---: | ---: | ---: |
| Direct with default allocator | 4 | 4 / 107 | 19.82 ms | 8–9 ms |
| Direct with smaller blocks | 3 | 3 / 80 | 13.74 ms | 8–9 ms |
| Cover with default allocator | 5 | 0 / 271 | 4.39 ms | 236–262 ms |
| Cover with smaller blocks | 2 | 0 / 101 | 5.01 ms | 253–262 ms |

CPU readiness excludes surface acquisition. The normal graph's
timer omits the spinner's direct draw. Wayland presentation feedback
covered that interval. All 207 presentation intervals ending
between Back and close across the seven cold 2×-to-4× cover runs
stayed at the 120 Hz cadence. The two traced default-allocator
cover runs allocated a 256 MiB block in 10.63–10.80 ms on the
worker. Their new 4× HDR color and depth images each appeared once,
on that worker. There was no duplicate full-size attachment
creation during the camera handoff. The default-allocator traces
queued 21 destination pipelines and spent roughly 200 ms waiting
for the cold pipeline variants after the new targets were installed.
Three warm-cache cover runs closed in 75–77 ms.

With the stock render path, smaller blocks split the large
allocation into a 169.45 MiB HDR color allocation and an 84.75 MiB
depth allocation in the traced runs. A separate twelve-edit live
MSAA stress run with that allocator still overran four times, once
at each 2×-to-4× edit. The cover's twelve-edit HDR and MSAA reversal
run applied no camera quality changes and created no full-size
attachments. A confirmed 4×-to-2× cold cover run closed in 269 ms
with 32 presentation intervals at the 120 Hz cadence while closing.
All settings cases verified the resulting camera and persisted
preference.

The normal HDR and 4× menu still recorded 16.67 ms display gaps
after the cover closed. GPU timestamps in a cold and a warm cover
replay measured 11 regular menu frames over 8.33 ms, peaking at
8.79 ms. A direct control also had two GPU overruns. The measured
4× preview GPU work therefore contributes to the remaining frame
budget problem. The largest named pass in the warm peak was the
ground field at 2.16 ms. A separate 66.67 ms display gap in a
smaller-block cover run coincided with a 62.93 ms surface wait and
4.25 ms of CPU render readiness.

These changes stayed in the disposable release replay. The cover
can keep presenting while the worker allocates the new targets.
The full-quality preview still needs more GPU headroom after the
handoff.

#### Shorter distant ground in the menu preview

Twelve matched Stage 26 release replays combined the on-demand Settings
cover with three preview ground widths. Each variant had two cold and
two warm runs at 2880×1920, fixed 120 Hz FIFO, 100% scale, HDR and a
confirmed 2×-to-4× MSAA change. The probe kept the textured field,
authored rough terrain, road and shadows. The ground widths changed
only the four quads that extend past the textured field. Every replay
verified the applied camera settings and saved preference.

| Cache and preview ground | GPU p99.9 / peak in the roughly six-second menu return | GPU samples over 8.33 ms | GPU samples over 8.33 ms in the first 250 ms |
| --- | ---: | ---: | ---: |
| Cold, original | 9.34 / 9.34 ms | 13 / 934 | 7 / 26 |
| Cold, 600 m extension | 10.04 / 10.04 ms | 1 / 924 | 0 / 28 |
| Cold, extension omitted | 7.66 / 9.88 ms | 1 / 1,047 | 0 / 35 |
| Warm, original | 9.22 / 9.22 ms | 50 / 859 | 8 / 23 |
| Warm, 600 m extension | 9.48 / 9.48 ms | 9 / 914 | 2 / 23 |
| Warm, extension omitted | 8.34 / 8.55 ms | 2 / 1,009 | 0 / 36 |

The two clock readings bracketing a nominal-clock sample each had
at least 1700 MHz GPU core and 2800 MHz memory. None of the
3,488 nominal-clock frames in the six groups exceeded 8.33 ms.
At those clocks, omitting the extension reduced GPU p95 by
0.63–0.66 ms. The 600 m extension recovered 0.14–0.17 ms.
Every sampled CPU render frame after close stayed within budget.
The trace still recorded presentation gaps, and a GPU budget
overrun and a presentation gap are distinct observations.

Separate native screenshots matched the overview pose and a pose
60% through the camera descent. Omitting the extension exposed a
sharp boundary between the rectangular textured field and the sky
color at both poses. A 600 m extension hid the boundary in the
descended view and exposed its straight outer edges in the overview.
The cuts stayed in the replay build.

#### Blending the preview ground into the haze

A follow-up replaced the distant quads in the Stage 26 preview with
a transparent band around the textured field. The band used the
same base texture and stage fog. Its opacity fell from one at the
field boundary to zero at the outer edge. Matched native screenshots
showed that both widths softened the rectangular edge in the overview
and descent. The farther background became lighter.

The release replay used the same native HDR and 4× MSAA Settings
return. Each fade width had two cold-cache and two warm-cache
runs. Each cache regime had one fresh control from the same binary.

| Cache and preview ground | GPU p99.9 / peak over the roughly six-second return | GPU samples over 8.33 ms | GPU samples over 8.33 ms in the first 250 ms |
| --- | ---: | ---: | ---: |
| Cold, original | 8.75 / 8.75 ms | 4 / 493 | 4 / 18 |
| Cold, 150 m fade | 8.56 / 8.56 ms | 2 / 932 | 0 / 35 |
| Cold, 300 m fade | 8.24 / 8.24 ms | 0 / 980 | 0 / 34 |
| Warm, original | 9.78 / 9.78 ms | 19 / 426 | 3 / 11 |
| Warm, 150 m fade | 8.21 / 8.21 ms | 0 / 983 | 0 / 39 |
| Warm, 300 m fade | 8.49 / 8.49 ms | 3 / 910 | 1 / 28 |

The 150 m fade had no recorded app or CPU render overruns from Back
through the end of the replay. It kept all 74 captured GPU samples
in the first 250 ms after close within 8.33 ms. The two later GPU
overruns occurred in the same cold run. The 8.50 ms sample fell
within the long-presentation-gap analysis window and the 8.56 ms
sample fell outside it. Both were bracketed by below-1700 MHz
GPU core readings with 2800 MHz memory. Under the nominal-clock
filter, the 150 m fade had zero overruns in 716 samples and GPU p95
of 6.41 ms. The 300 m fade had zero in 1,383 samples and GPU p95
of 6.61 ms.

Both fades remained in the disposable release replay. The 150 m
version is the better candidate for the immediate Settings return.
The menu and offline race can reuse the same stage entity, so a
preview-only implementation needs to restore racing ground coverage
on that handoff and reapply the preview coverage on return.

#### Integrating the preview ground fade

The menu now registers both the full race ground mesh and the
smaller preview field with its 150 m fade. An offline grid handoff
selects the full mesh and hides the fade on the retained stage.
Reclaiming the stage for the menu selects the preview mesh again.
The integration test verifies the field mesh and fade visibility
on the same stage entity through preview, race and menu return.
A native functional replay used the committed handoff in an optimized
development build and verified the full mesh during countdown and
the fade after returning to that same Stage 26 preview.

Three native Stage 26 release measurements used the production
ground geometry and mesh registration at 2880×1920, HDR, fixed
120 Hz FIFO and a 2×-to-4× MSAA edit. Two combined the fade with
the experimental Settings cover, one cold and one warm. Neither
had a CPU or GPU budget overrun in the first 250 ms after close.
Their 33 GPU samples in that window peaked at 8.07 ms. Two of 910
GPU samples exceeded 8.33 ms across the six-second
return, with a 9.19 ms cold peak and an 8.52 ms warm peak.
The release measurements exercised the menu ground. The default
Settings path still reached 13.51 ms of CPU render readiness during
the direct edit. Display gaps also remained.

#### Native acceptance of the default Settings cover

Ten native Stage 26 release replays exercised the new default
Settings path at 2880×1920, fixed 120 Hz FIFO and 100% scale on
AC power. They verified the applied camera and saved preferences.
A twelve-edit HDR and MSAA reversal kept the original camera
settings through every edit, started no replacement request,
and closed in 7.58 ms. Confirmed changes covered MSAA increases
and decreases, HDR in either direction, and a combined HDR
disable and MSAA increase.

A separate native replay of the committed code used the optimized
development profile. It raised MSAA to 4× with HDR enabled,
launched Stage 26, verified full ground coverage at countdown,
and returned to the menu with the same stage, restored fade
and confirmed camera settings.

| Cold 2× to 4× HDR replay | 256 MiB worker allocation | Cover Vulkan queue submit | Display gap while closing |
| --- | ---: | ---: | ---: |
| Native trace, first | 65.69 ms | 59.59 ms | 66.67 ms |
| Native trace, repeat | 30.35 ms | 23.89 ms | 25.00 ms |
| Wayland feedback only, first | — | — | 16.67 ms |
| Wayland feedback only, repeat | — | — | 16.66 ms |

Both traces created the 4× HDR color and depth images on the
worker. The cover's slow queue submissions overlapped the
allocations and finished within 0.1 ms of the allocation
return. The two lightweight runs reproduced a late presentation
during the same part of the transition. The normal render CPU
counter excludes the direct spinner submission. A combined
HDR and MSAA change also recorded a 9.43 ms queue submission
during a 16.23 ms allocation. One HDR-off replay recorded
12.30 ms of ordinary render readiness while warming the
destination scene, dominated by 10.32 ms of graph submission.
Its presentation intervals remained regular.

Two fresh-cache pairs compared memory hints in the same older
cover replay binary. The smaller-block setting reduced the
largest allocation from 19.27–19.39 ms for 256 MiB to
9.64–12.31 ms for 169.45 MiB. The slowest cover submit in each
run dropped from 12.13–12.33 ms to 7.89–10.82 ms. All four
comparisons still recorded a 16.67 ms presentation interval
while closing. The smaller allocator blocks reduced the measured
driver waits, and the cover still missed the 120 Hz cadence.

#### Reserving the alternate HDR MSAA attachments

A disposable variant reserved the inactive color and depth attachments
before the first presentation and retained both sample counts in the
scene's texture caches. The active view drew with its selected sample
count and reused the same two single-sample color targets. The probe
covered fixed-size HDR swaps between 2× and 4×. A different format,
unsupported sample count, or size change invalidated the reservation.

Six matched cold-cache pairs at native 2880×1920, HDR, fixed 120 Hz
FIFO and 100% scale changed 2× to 4×. Four pairs traced Vulkan and
two used presentation feedback without Vulkan tracing.

| Cold release arm | Median first presentation | First presentation range | Full-size image creations on Back, per traced run | Display gaps over 10 ms while closing |
| --- | ---: | ---: | ---: | ---: |
| On demand | 524.5 ms | 522.3–567.2 ms | 4 | 0 / 179 |
| Reserved | 521.3 ms | 494.8–544.8 ms | 0 | 0 / 164 |

The on-demand path created the multisampled HDR color and depth
images and two single-sample HDR color images when Back was pressed.
Its worker allocated a 256 MiB Vulkan block in 10.27–11.64 ms.
The reserved path moved that block before first present and issued
no Vulkan memory allocations of 16 MiB or larger during close.
The slowest Vulkan queue submit during any traced close was
5.14 ms on demand and 0.22 ms with the reservation. The earlier
23.89–59.59 ms submission stalls did not recur in these controls,
so this comparison establishes removal of the allocation and its
overlap with submission. Both release arms met the presentation
cadence during the sampled closes.

In the two pairs with per-process DRM residency samples, the
reservation raised median graphics-memory residency before Settings
from 629.4–630.0 MiB to 885.4–885.6 MiB. The extra 255–256 MiB
was in shared GPU memory on this machine. After applying 4×, both
arms were at about 886 MiB in the sampled interval. The startup
timings varied across pairs without a consistent first-present cost.

One native optimized-development replay exercised 2× to 4× to 2×
to 4× in the same process. All three switches reused the cached
attachments and created no full-size images or large Vulkan
allocations. The second and third closes took about 59–61 ms
and each presented seven consecutive refreshes on time. The first
close had a 66.67 ms display interval that coincided with 65.03 ms
of surface preparation. Its longest Vulkan queue submission was
0.25 ms. This reservation remained in the replay build.

#### Default Linux startup reservation

The Linux renderer now reserves the alternate attachments for an
initial HDR 2× or 4× view when both formats support the sample pair.
It caps the pixel count at the native 2880×1920 test budget. Resolution,
format, device, or attachment-usage changes invalidate the reservation
for the session. The existing on-demand handoff handles those changes.

A cold native Stage 26 release replay completed 2× → 4× → 2× → 4×.
A second cold launch started at 4× and switched to 2×. Both used native
resolution and 120 Hz FIFO. Vulkan traces in all four closes recorded
zero new full-size images and zero allocations of 16 MiB or more.
All 73 presentation intervals while closing matched the display
cadence. The first 4× close took 228 ms with a fresh pipeline cache.
Subsequent switches in that process took 60 ms. The longest native
queue submission among the four closes was 0.28 ms.

A combined HDR disable and MSAA increase used the on-demand path,
created the expected SDR color and depth targets, and verified the
camera and saved preference. A separate release replay enabled
4× MSAA in HDR, launched Stage 26, verified full ground coverage at
countdown, and returned to the same stage preview. The isolated game
suite passed 354 tests.

#### Following up on the HDR-off and Stage 26 timing outliers

Six native Stage 26 release replays used the default Linux reserve at
2880×1920, fixed 120 Hz FIFO, 100% scale, and AC power. Three disabled
HDR at 4× MSAA, two raised MSAA from 2× to 4× in HDR, and one closed
Settings after reversing all edits. Every replay verified the final
camera and preference.

The original HDR-off outlier was the covered frame that marked
the SDR scene ready. The readiness estimate was 12.30 ms, including
10.32 ms in the render graph submission span and a separate 5.70 ms
surface wait. The presentation cadence held. That trace recorded
Wayland feedback and could not identify the specific work or wait
inside submission. The three additional HDR-off replays completed
that handoff in 309–395 ms. Their 758 CPU render samples from Back
through the end of the menu dwell all met the 8.33 ms budget, peaking
at 5.45 ms. The longest Vulkan queue submit after Back in the two
traced HDR-off replays was 0.49 ms.

The GPU exceeded the refresh interval three times on the HDR 4×
preview before Settings opened, at 8.57–8.90 ms. One more sample
reached 10.17 ms about 266 ms after Back in the unchanged-mode
replay, next to a 66.67 ms presentation gap with a 66.71 ms surface
wait and 3.03 ms of CPU render readiness. All three overruns with
nearby clock readings were bracketed by 800 MHz core and 2800 MHz
memory at sample collection. The three replays ending in HDR 4×
had one overrun in 398 post-close GPU samples. Their 177 samples
bracketed by at least 1700 MHz core and 2800 MHz memory peaked
at 7.05 ms.

Eight more HDR-off replays disabled GPU queries. Seven recorded longer
app and render thread waits, including three that also traced Vulkan.
The outlier still did not recur. Across all eleven HDR-off replays,
none of 2,783 render readiness samples from Back through the menu
dwell exceeded 8.33 ms. All eleven maintained the presentation cadence
until Settings closed. Two cold Vulkan traces showed a brief
16.67 ms cadence after close while CPU render readiness remained
within budget. The original submission spike remains unclassified.

Three longer HDR 4× replays held the returned menu for 12 seconds.
Two raised MSAA and one kept the display mode. The CPU stayed within
budget. All 50 GPU samples in the first 250 ms were timely. Six of
2,916 post-close GPU samples exceeded 8.33 ms, peaking at 10.73 ms
at about 7.8 s. Five overruns were collected near low or changing
clocks. The sixth reached 9.22 ms near 2052–2104 MHz core and
2800 MHz memory, shortly after a 33.33 ms presentation gap. The
clock readings surround asynchronous timestamp collection and cannot
identify the GPU clock during the exact sampled frame.

The detailed GPU trace associated the measured pass spans with each
overrun. On the 10.73 ms frame, the largest were the ground field at
1.31 ms, tonemapping at 0.85 ms, output at 0.72 ms, and the first
ground patch layer at 0.61 ms. The 9.22 ms frame's largest named span
was the 0.70 ms output pass, with ground and tonemapping near
0.6 ms each. The named draws cover parts of the graph and leave the
difference unresolved.

All six long-replay overruns were collected within 100 ms of a
presentation gap over 10 ms. In the six replays ending in HDR 4×,
7 of 684 post-close GPU samples within that window exceeded 8.33 ms,
compared with zero of 2,630 outside it. The association alone cannot
establish whether rendering caused or followed a specific missed refresh.

A second diagnostic build wrapped the entire main 3D render pass,
including attachment clear, store, and resolve, with GPU timestamps.
It also logged the individual pass spans on the same samples.
Three further HDR 4× replays collected 2,854 post-close samples.
The three overruns, 8.70–8.95 ms, occurred in the cold 2×-to-4×
replay. Its sampled in-budget frames had a median 4.23 ms in the
main pass, including 1.24 ms across named draws. The overruns
spent 6.13–6.34 ms in the main pass with 1.72–1.75 ms in those
draws. The main-pass time outside those draw spans rose from a
2.99 ms median to 4.38–4.61 ms. These timestamps cover attachment
operations and other time between writes. They cannot determine
whether a clear, store, resolve, synchronization, or preemption
accounts for the extra time.

All three samples were within 100 ms of 16.67 ms present intervals.
Two were collected near 800 MHz core readings and one near a
core-clock change. All 2,444 samples outside the presentation gap
window came in under the budget. The traces stayed in the
disposable build.

Two controls in the same diagnostic build returned to HDR 2×.
They recorded zero GPU overruns in 2,174 samples, with a 7.90 ms
peak. Their periodic pass samples had a 3.19 ms median main pass,
including 1.45 ms of named draws and 1.73–1.74 ms outside them.
Across the three HDR 4× runs, per-run medians for the interval
outside named draws were 2.99–3.03 ms. The comparison points to a
sample-count cost in that part of the pass. The exact cause of the
transient spikes remains open.

Across the nine full-quality returns, 10 of 6,168 GPU samples
exceeded 8.33 ms and all ten were within the presentation-gap
analysis window. The 5,074 samples outside the window met the
GPU budget.

#### MSAA attachment store operations

Eight native Stage 26 release replays compared retaining both
attachments with discarding multisampled color, depth, or both at the
end of the combined main pass. The color resolve still wrote the
single-sample image. The probe selected discard only when transparency
could draw in the same pass. Each arm ran with a fresh and a warm
shader cache, at 2880×1920, fixed 120 Hz FIFO, and HDR 4× after
closing Settings. The camera and saved preference matched in each
replay.

| Attachment stores | Median main-pass time outside timed draws | GPU p99 | GPU peak | Samples over 8.33 ms |
| --- | ---: | ---: | ---: | ---: |
| Retain both | 3.00 ms | 7.96 ms | 10.45 ms | 8 / 1,821 |
| Discard color | 3.01 ms | 7.14 ms | 8.92 ms | 1 / 1,922 |
| Discard depth | 3.00 ms | 7.46 ms | 9.06 ms | 1 / 1,927 |
| Discard both | 3.01 ms | 7.76 ms | 10.52 ms | 4 / 1,838 |

GPU clock distributions varied across the arms. With sample collection
bracketed by at least 1700 MHz core and 2800 MHz memory, whole-frame
GPU p99 was 6.47–6.51 ms across all four arms. Median main-pass time
outside the named draws was 2.99–3.00 ms under that filter. All four
arms still produced overruns across their full samples. The store
operation change stayed in the replay.

#### Packed floating-point color for the HDR scene

The packed RGB11/11/10 floating-point format uses four bytes per
color sample. RGBA16 uses eight. Both release variants rendered the
scene at the native 2880×1920 with HDR, 4× MSAA, and the same lighting,
depth, transparencies, and draw order. The prototype verified that
the Radeon 780M supported blending, filtering, and multisample
resolve with the packed target. Vulkan tracing confirmed that the
packed 2× and 4× images were both created.

Two RGBA16 controls and three packed runs measured the 12-second
Stage 26 menu dwell after the 2×-to-4× Settings transition. The
replays included cold and warm shader caches and verified the
camera and saved settings.

| HDR scene color | Median main-pass time outside timed draws | GPU p99 | GPU p99.9 | GPU peak | Samples over 8.33 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| RGBA16 float | 3.00 ms | 7.15 ms | 8.13 ms | 8.52 ms | 1 / 1,855 |
| RGB11/11/10 float | 1.49 ms | 5.77 ms | 6.53 ms | 6.94 ms | 0 / 3,506 |

The packed target has lower color precision and omits alpha. The
persistent game camera draws an opaque scene, and the separate
Settings cover owns its own target. The compared Stage 26 sky
samples changed by up to nine levels in an 8-bit channel, compared
with up to three levels between consecutive RGBA16 captures at
those points. The Stage 24 night screenshot had an RGB root mean
square difference of 1.11 levels. The prototype also completed the
Stage 26 menu-to-race roundtrip, including restoring the preview.

On Linux Vulkan, the game selects the packed scene format at render
startup when the device supports the format, blending and filtering,
and 2× and 4× MSAA with resolve. Other configurations use RGBA16.
The game applies the selected format to the scene's UI and view
pipeline keys and uses it for startup reservations and replacement
HDR targets. The selected format stays fixed across MSAA changes.

The integrated release completed a cold 2× → 4× → 2× → 4× replay
without creating any full-size images after Back. In two
independent Stage 26 4× returns it recorded no GPU overruns in
2,115 samples, with p99.9 of 5.80 ms and a 6.14 ms peak. CPU render
readiness peaked at 5.03 ms in those post-close windows. Wayland
feedback still recorded eight intervals above 10 ms across the two
runs, with a 66.67 ms peak.

Separate native release replays verified HDR on and off at 4×,
a Stage 26 race and return to its retained preview, and an HDR
2×-to-4× change with the RGBA16 fallback selected by Bevy's
lower-feature device configuration.
The isolated game suite passed 354 tests.

#### Native launch-to-race review and campaign save recovery

The review used the committed packed HDR renderer on the Radeon 780M
at 2880×1920, fixed 120 Hz FIFO, and 100% scale on AC. Three short
release replays opened Settings, applied 4× MSAA, browsed through
Freeplay, reached countdown, observed one second of live racing, paused, and
returned to the retained track. They covered Stages 8, 24, and 26
with audio muted. The first presentation took 487–542 ms, and
the menu-ready marker arrived at 754–1,097 ms.

No app, render-readiness, or GPU samples exceeded 8.33 ms from the
first displayed frame through those replays. The observed peaks
were 5.21 ms for app work, 6.51 ms for render readiness, and 7.64 ms
for GPU work. Wayland feedback included missed presentation intervals.
The app takes roughly 1.25 s from Start Race to the countdown even
with the renderer ready. The fixture exercises the existing camera
descent and lineup.

Four longer replays started in HDR 4×, reversed twelve Settings
edits, and followed the same opponent slot in a seeded offline
race. The Stage 26 pair compared normal audio with a muted game.
Stage 24 used a fresh shader cache. The enabled runs started menu
and stage soundtracks. The player car was idle.

| Stage and audio | Racing duration | CPU readiness p99.9 / peak | GPU over 8.33 ms | GPU p99.9 / peak away from presentation gaps |
| --- | ---: | ---: | ---: | ---: |
| 26, enabled | 60 s | 3.69 / 4.34 ms | 3 / 6,804 | 6.27 / 6.54 ms |
| 26, muted | 60 s | 3.70 / 4.31 ms | 0 / 6,633 | 6.39 / 6.63 ms |
| 24, enabled | 22 s | 3.89 / 4.34 ms | 1 / 2,474 | 6.40 / 6.49 ms |
| 8, enabled | 22 s | 4.23 / 4.27 ms | 2 / 2,362 | 7.36 / 7.91 ms |

Every app and CPU render readiness sample met the budget from
first presentation through menu return. Six GPU samples
exceeded the budget during racing. Each was collected within
100 ms of a Wayland interval over 10 ms. The remaining 17,651
driving GPU samples met the budget. GPU sample collection is
asynchronous and does not establish the cause of a particular
missed refresh. Stage 8 had the tightest GPU headroom during
regular presentation.

Seven isolated game tests passed for fullscreen Settings and local
persistence, controller restart, rapid selection, cancelling a
pending preview or lineup, failure during lineup preparation, and
return to the menu.

A campaign win calls the atomic progress save from the app update
schedule. The save serializes the data and synchronously flushes
the temporary file before replacement. Campaign reset uses the
same save method. In a disposable test, delaying the first
`fsync` by 40 ms added about 40 ms to the existing campaign-win test.
Returning one `EIO` from the first `fsync` left zero stages completed
on disk. The next invocation of the same update system issued no
retry. The error is available in the menu and completion is already
recorded in memory. The next work here is to queue progress writes
outside rendered frames, retain the latest unsaved result for
recovery, and verify persistence across failure and normal exit.

#### Campaign progress writes on the I/O pool

Campaign wins and confirmed resets update the in-session progress
immediately and queue it for the I/O pool. Each write atomically
replaces the save file. Only one writes at a time, so a reset or
new unlock received during an older write is saved afterward.
Failed writes retain the latest progress for another attempt after
one second. The menu continues to show the save error until a write
succeeds. Normal exit waits for the active write and makes a final
attempt to save pending progress.

The regression checks cover a win returning before disk I/O,
a temporary filesystem failure followed by a newer unlock, and a
reset during an older write followed by normal exit.

### Nimi's Stage 26 opening

The graphics trace race used seed 0 at 120 Hz with Tornado Shark, Masheen,
Nimi, Formula 7, El King, Radical One, and Dr Monstaa in that order. The
launch file omitted explicit AI profiles and used the basic profile.

Nimi slowed to about 2.3 m/s from roughly 2.25 through 4.5 simulation seconds
on the approach to the first small ramp. It still had wheel support, took
zero damage, and alternated braking and throttle under the driving controller.
The same opening occurred with a parked player, full player throttle, and
the player's grid position moved off course.

Removing only Nimi's obstacle policy in a diagnostic run let it pass the ramp
with zero damage and reach 37 m/s at three seconds. Removing its traffic
policy also shortened the slowdown by changing its approach. Removing corner
braking reproduced the original trace. The advanced racer reached the ramp
sooner but took damage later in the opening pack. The reproducible case is
for testing a qualified ramp approach that retains obstacle and traffic
protection.

The obstacle planner's simulated ramp clearance could succeed, then the
basic controller would apply the flat braking probe again between plans.
It now reuses the existing checked-command path for that interval. Changed
motion, checkpoint progress, or live traffic inputs still invalidate the
commands. In the regression, Nimi clears the first small ramp without
damage and is moving about 18 m/s after three seconds, with either a parked
or accelerating player. Before the fix it was still approaching at
roughly 2.6 m/s.

### Menu boot and grid arrival

The opening menu requests its selected car and track preview. Browsing
tracks, cars, or the lobby triggers the first full car-catalog request.
Starting an offline race hands the frozen lineup to the background loader
during the menu camera descent. The preview brings in the opponents as a
group and eases them onto the grid over 450 ms. The race screen still waits
for the complete scene and render readiness before the countdown.

Two fresh-shader-cache release launches per build on the Radeon 780M laptop
reached the first Wayland presentation in 397–398 ms before the change and
444–604 ms after it. The launches varied, and deferring the catalogue showed
no boot-time gain in this sample. The first long render schedule took
94–205 ms across the four launches and ended with 36–37 pipelines pending.
The next boot investigation is the work on that first render schedule.

### Four Dimensional Vertigo racing line

In the 120 Hz seed-0 basic pack, Radical One spent over 40 seconds near the
half-pipe turn before checkpoint 7. Its target pointed toward the half pipe
beside the road. Java selects half-pipe markers for specific maneuvers. The
racing planner now passes these markers and keeps the checkpoint as the
required destination. With the new line, Radical One took about eight seconds
between checkpoints 6 and 7 in the same pack.

The lower lane now connects checkpoints 12 and 13 in the stage's guidance.
In an A/B run with the same driver code and seed, Radical One took about
32 seconds on the upper loop and 8.25 seconds on the lower lane. The course
still has 14 required gates. Two basic opponents and five advanced racers
completed a lap within 210 seconds in seed 0. Three basic opponents
completed a lap in seed 7. Formula 7 and El King were wrecked in the opening
pack with the basic profile in seed 0.

Heuristic airborne steering now preserves a valid estimated gate crossing
when a lateral correction would move the car outside the opening. The
regression tests exercise both Stage 26 turns at 21 and 120 Hz with rollback,
and a lateral correction near a gate before touchdown.

### Crossing traffic and contact selection

Ground driving now checks an approaching sideways car before it enters the
current lane when either its remaining damage capacity and handling make the
exchange unfavorable or its current contact momentum is higher. A diverging
car still leaves the route alone. Opportunistic pursuit and interception can
take a near-term side opening against a stronger car when current speed,
power and handling favor the attacker. An imminent losing head-on exchange
declines the attack. Explicit pursuit and ambush setup retain their own
admission rules.

The seed-0 basic roster on Four Dimensional Vertigo had identical one-second
samples through 55 seconds before and after this change. The opening trace
in `report_vertigo_traffic` shows that the first Masheen / Formula 7 contact
starts near 0.95 seconds with both moving in the same direction. Further
contacts involve cars arriving at the same ramp from the air and from the
ground. At roughly 3.4 seconds Formula 7 is moving sideways while the faster
El King approaches from behind. The new crossing check targets a car closing
ahead of the planned route. The opening pack needs a separate investigation
of ramp sequencing and post-landing merges.

### Side lanes on crowded ramp approaches

The traffic policy can hold a racer's current offset when moving toward the
usual line would merge into a car ahead. It checks the existing ramp support
polygons along the parallel line, including both sides of the vehicle's
footprint, connected faces through the crest, and walls. A final approach must
still line up with the required checkpoint opening. This extends ground lane
holding and leaves the landing and obstacle controllers responsible for their
existing checks.

In the seed-0 basic Stage 26 roster at 120 Hz, six bots remained active after
five seconds instead of four. Five reached checkpoint index 2 by 55 seconds
instead of four. The later pack still had a wreck. An earlier trial also held
lanes for cars behind and changed approaches even when the other car was beyond
the intended merge. That introduced damage in the advanced opening fixture.
The current rule preserves the two existing Nimi ramp regressions and has a
focused test for usable ramp width, the edge of support, and traffic behind.
The Garden low-power repair-before-waste diagnostic fails at the same tick on
the preceding commit and remains separate.

### Garden repair in faster traffic

At 120 Hz the 70%-damaged Lead Oxide waited for a convenient repair and
followed the first racing ramp. Its first damage came from the wall at
tick 684, just after touchdown and before the pack made contact. Rejecting the
optional power commitment still produced the same jump from the ordinary race line.
A comparison prioritizing the reachable Fixit took a different run-up and
repaired on the starting power.

Repair now considers nearby active cars with greater power and pace that
would also win the estimated damage exchange. This can advance an existing
repair need before the fixed urgency threshold. A repair that has already
started retains its run-up when those rivals move out of range. Existing
geometry, strategic cost, and attempt expiry still apply. The mixed Garden
fixture now asserts an actual repair and reaches it at tick 191 (21 Hz) and
1034 (120 Hz). The separate wall-landing case remains relevant to cars
that stay on the racing line.

### Garden racing ramp and the following wall

The seed-0 Lead Oxide reproduction starts at 40 power and 70% damage in the
six-bot pack. A diagnostic-only repair opportunity radius of one source unit
keeps the car on its initial racing line. The front face of the next ramp
blocks that line at authored z = 19030.

| Rate and stunt controller | Takeoff tick | First wheel support | First wall contact | First checkpoint |
| --- | ---: | ---: | ---: | ---: |
| 21 Hz, heuristic | 80 | 117 | 124 | Wasted before collection |
| 21 Hz, predictive | 80 | 111 | None before collection | 202 |
| 120 Hz, heuristic | 457 | 683 | 684 | Wasted before collection |
| 120 Hz, predictive | 457 | 667 | 664 | Wasted before collection |

At 120 Hz the heuristic and predictive variants have the same centered
takeoff. In a single-car replay from that exact state, neutral controls reach
first support at authored z = 17201, about 1624 source units short of the
recorded touchdown. The recorded flight uses balanced lift during a sideways
tabletop and then applies forward boost during leveling. Replacing only the
final combined Up+Down command with handbrake lets the car touch down cleanly
at tick 681, but the isolated replay ends at that first support.

In a live trial, ending the heuristic's extra lift during the landing margin
also gave a clean first touchdown at tick 681. The car still hit the wall at
687 and was wasted. A separate trial suppressed scoring and forward racing
assist. It reached clean support at tick 646 but still hit the wall at 684.
Removing the optional power goal alone reproduced the original 120 Hz
takeoff, touchdown and first impact. These comparisons isolate both the
effect of airborne controls and the unresolved wall approach after landing.
The 21 Hz heuristic pack lands cleanly and takes car contact damage before
the wall encounter, so its failure has a different sequence.

The bounded follow-up is to qualify the route through stable support and
past the next obstacle, with an earlier speed or line decision when the exit
is blocked. Validate actual first-checkpoint collection at both rates.
The trial controller changes were discarded.

```sh
cargo test --locked -p nfm-content --test ai_diagnostics report_garden_racing_ramp -- --ignored --nocapture
```

The later Four Dimensional Vertigo wreck is a separate case. In the seed-0
basic pack at 120 Hz, Dr Monstaa took 16,907 damage across ticks 1239–1243
while airborne. Collision credit named Masheen on each of those ticks, with
no wall contact. Dr Monstaa was eliminated before the next recorded wall hit.

### Garden tick-rate comparison

The live runs diverge on the ramp. At 21 Hz the ground lookahead flags traffic
and selects braking from ticks 75 through 79. Its baseline is throttle and its
terrain sweep is clear. At 120 Hz with the automatic six-tick planning period,
the car holds throttle. Takeoff forward and upward velocities are 147.3 and
74.3 at 21 Hz, versus 179.0 and 87.6 at 120 Hz, in source units per authored
update. Both launches are centered.

Holding 120 Hz physics fixed and planning every tick restores braking and
lowers forward launch velocity to 169.0. Planning every three ticks also
brakes and launches at 171.0. Both heuristic runs collect the first
checkpoint, while the automatic-period run is wasted. At 21 Hz, changing the
period from one to two ticks removes the brake and changes the race outcome
as well.

In pipelined planning, the subject car is forecast to the application tick
while the planar traffic check starts from peers' observations at the earlier
capture tick. A disposable trial advanced the peers at observed velocity by
the planning lead inside the slow steering forecast. At 120 Hz with the same
six-tick period it restored ramp braking and lowered forward launch velocity
to 156.5. The heuristic run still hit trouble before the checkpoint. The
predictive run reached the checkpoint at tick 3319. This demonstrates the
effect of mismatched observation times on the brake decision in this case.
Both the lead adjustment and the runtime tracing were removed after the trial.

Matched-state throttle replays also expose a remaining ramp physics
difference. Each row starts both rates from the same captured state shortly
before the ramp, then holds throttle through the first unsupported tick.

| Entry snapshot from | 21 Hz launch (forward, up) | 120 Hz launch (forward, up) |
| --- | ---: | ---: |
| 21 Hz | (162.0, 83.2) | (179.5, 88.3) |
| 120 Hz | (181.0, 90.3) | (179.0, 87.6) |

With the 120 Hz entry snapshot, disabling retained contact history changes
the 120 Hz launch to (187.0, 74.1), with little effect at 21 Hz. The matched
approaches depend on entry state and retained contacts. The tests leave the
captured wheel state and contact history intact when swapping the clock.

Once airborne, neutral replays from the same launch reach first support
within 13 track units longitudinally across rates. With the slower launch,
both stay clear of the wall for the following half second. With the faster
launch, both hit it during that window. The predictive 21 Hz input sequence
likewise stays clear with the slower launch at either rate and hits with the
faster launch at either rate. These input replays stop shortly after first
support. They do not make live steering decisions or establish checkpoint
completion.

```sh
cargo test --locked -p nfm-content --test ai_diagnostics report_garden_racing_ramp_rates -- --ignored --nocapture
cargo test --locked -p nfm-content --test ai_diagnostics report_garden_ramp_planning_period -- --ignored --nocapture
```

### Garden AI tuning at 120 Hz

Physics stayed at 120 Hz with the default planning period. Each variant used
the same Lead Oxide, 70% starting damage, and diagnostic repair setting. The
six seed-0 cases combine 40 or 55 starting power with the stock pack, staggered
grid positions, or the other cars moved out of interaction range.

| Driving variant | First checkpoint | First checkpoint with no wall contact | First checkpoint with no added damage |
| --- | ---: | ---: | ---: |
| Default | 4/6 | 2/6 | 1/6 |
| Run-up speed cap only | 6/6 | 5/6 | 4/6 |
| 600 ms ground lookahead | 6/6 | 1/6 | 0/6 |
| 750 ms ground lookahead | 4/6 | 2/6 | 0/6 |
| 900 ms ground lookahead | 5/6 | 3/6 | 1/6 |

For the original 40-power pack case, the run-up cap of 150 reduces forward
takeoff velocity from 179.0 to 135.5 in source units per authored update. The
car touches down at z = 16226, about 2804 units before the wall face. It uses
that road to steer left, passes the face on the ground at x = -970, and
collects the checkpoint at tick 1255 with zero added damage. Seed 7 repeats
the clean pass at tick 1252. Applying the same cap only after first support
reproduces the baseline impact at tick 684 and the loss before the checkpoint.
With the pack moved away, the baseline still hits the wall but recovers and
collects the checkpoint. The pack makes the original wall strike more costly.

At 55 power in the stock pack, the default already crosses above the wall
and collects cleanly at tick 993. The run-up cap can also get there cleanly,
at tick 1235 with less remaining power. In the staggered 40-power pack it
still hits the wall and reaches the checkpoint after a repair. Longer ground
lookahead alone changes the traffic response without reliably preventing wall
contact. A separate stunt-margin sweep moved some landings earlier, but every
tested margin still hit the wall in the original case.

The next AI change to qualify is a ramp-exit decision made before the crest.
Use the landing line and remaining supported road to decide whether the car
can clear the obstacle at current pace or needs an earlier slowdown and a
ground route around it. Keep the higher-speed pass as a counterexample. The
local speed limit in the report is a diagnostic profile swap keyed to the
run-up region. The experiments make no runtime changes.

```sh
cargo test --locked -p nfm-content --test ai_diagnostics report_garden_ai_tuning -- --ignored --nocapture
```

#### Angled power jumps (driver v68)

Reserved power ramps now screen the predicted flight and the road beyond
the landing. A clear overflight keeps the straight run-up. For a blocked
straight jump the planner tests diagonal entries, checks usable width and
crest support, and projects the same heading through the flight and past the
obstacle. The airborne controller keeps the side exit as its landing aim.
A detected obstruction with no viable diagonal drops the optional power attempt.

The 120 Hz Garden regression takes the diagonal at 40 power and banks a
stunt reward. A neutral replay from the exact takeoff coasts past the same
side of the wall. The 55-power and full-power runs clear the face in the air.
All three collect the first checkpoint with zero added damage. The diagonal
also replays exactly from a saved run-up state. Admission uses static
geometry estimates. Live traffic and stunt motion can change the result.
With the other cars moved out of interaction range, the 40-power run also
passes cleanly and banks power. The 55-power isolated run still clips the
ramp during landing, as it did before the diagonal change.

#### Ground steering and the planning clock

Planning and live steering now share one ground-control path for refreshing
driver memory, reusing checked controls, applying driving policies and
honoring a deliberate stop. The planner can still qualify a new approach
through physics. Live steering can reuse that proof and apply its ordinary
feedback.

A trial gave both the ground traffic policy and steering lookahead peer
positions advanced at their observed velocity to the subject car's
forecast frame. The trial used the frozen source frame during the lead
rollout and the actual application frame for the final plan. With both
consumers aligned, the stock 40-power Garden run lost its verified
power-building diagonal. The 55-power run hit the front wall. Aligning
either consumer alone also failed the existing diagonal regression. Leaving
traffic decisions entirely to live feedback let the takeoff coast hit the
wall. The runtime retains its original traffic timing.

A separate 120 Hz flat-road probe held the subject state fixed and scripted
the peer's motion across 45 starting offsets. Planned and live steering
chose the same first input in every case when they used the same peer
sample. Using frozen peer positions one, six and twelve ticks older caused
2, 7 and 13 disagreements respectively. The controlled result isolates the
timing issue from the feedback between cars in a pack. The shared
ground-control refactor preserved the Garden launch and checkpoint traces
at all six sampled rate and planning-period combinations.

#### Traffic braking at plan application (driver v69)

Steering lookahead records when it chose to brake for predicted traffic
without a wall contact or checkpoint bypass in the same score. A deferred
result carrying that brake is discarded at application, even when the
driver's predicted motion matches. The live controller then evaluates the
current peer positions and velocities. A scripted case exercises planning
leads of two, six and twelve ticks with the same driver motion and checks
that braking continues if the lane is still blocked and releases if the
peer starts moving clear.

Discarding every deferred traffic-screened trajectory made the 40-power
Garden takeoff coast hit the wall. Discarding suggested steering maneuvers
when the baseline forecast saw traffic also changed a verified Garden
overflight. The handoff change is scoped to traffic braking. The planner
still supplies steering candidates ranked against its captured peers, and
live feedback still refreshes them when current lane guidance changes.
The 120 Hz Garden regression still passes for the diagonal and both
overflights. The separate cadence report reached the first checkpoint
without elimination in all six combinations at 21 and 120 Hz.

#### First-lap power in mixed packs

Stage 1 and Garden each ran at 120 Hz with six advanced racers for seeds 0,
1 and 2. The neutral human started off course. Sampling stopped per car at
its first lap, elimination or 90 seconds. The report counts time below
78.4 raw power (80% of 98), records the longest uninterrupted dip, and uses
peak damage so later repairs cannot hide earlier impacts.

| Track | First laps | Eliminations | Drivers with over a second below 80% | Lead Oxide minimum |
| --- | ---: | ---: | ---: | ---: |
| Stage 1 | 12/18 | 6 | 6 | 86.1 |
| Garden | 18/18 | 0 | 6 | 84.5 |

Lead Oxide completed each lap without damage in 15.8–15.9 seconds on Stage 1
and 28.1–28.9 seconds on Garden. The traced deficits differed:

- Stage 1 Nimi and Canyenaro reserved and launched from the opening ramp.
  In seed 0 both hit peers in the air and banked no power there. Neutral
  continuations from their exact takeoffs landed without wall contact.
  They repaired later and refilled on the return straight. Across the
  seeds their longest low-power runs were about 14.0 and 12.8 seconds.
- Garden LeScrab took off at 78.0 power, landed before the first wall, and
  hit the face on its center line. A peer-free neutral continuation from
  the actual takeoff also landed short and hit the wall. The driver banked
  a refill 3.6 seconds after launch, with damage already incurred. A
  disposable reservation trace confirmed that the straight line was
  approved at an assumed speed of 288 legacy units. Actual takeoff speed
  was 167.
- Garden seed 0 Nimi banked 98 on the opening jump. Its later jump on the
  third leg at 77.1 yielded no refill. It recovered to 98 on the final leg
  after 8.75 continuous seconds below 80%.
- Garden seed 1 Max Revenge reserved the final-leg ramp after an earlier
  jump yielded no award. It passed the ramp grounded and finished at
  57.1 power. The final-leg approach and the failed third-leg stunt are
  separate from the opening wall contact.

The sampled runs support investigating shared takeoff-lane conflicts on
Stage 1 and straight-line clearance at reachable crest speeds on Garden.
The trace samples geometric launch estimates once per second. These are
opportunity estimates. The logged objective and movement show what the
driver actually chose.

```sh
cargo test --locked -p nfm-content --test ai_diagnostics report_pack_ -- --ignored --nocapture --test-threads=1
```

#### Review straight overflights during the run-up (driver v70)

A reserved straight overflight gets one more clearance check once the
captured runway is within one second of the crest at the driver's current
pace. The planner uses the observed speed to check the flight and can
replace the straight line with a supported diagonal when one still fits.
It keeps the current approach if it cannot qualify a replacement. The
pending review belongs to the runway reservation and survives rollback.

In all three 120 Hz Garden packs LeScrab took the diagonal past the first
wall without damage and banked a refill to 98. The new regression also
checks that a neutral continuation from the exact takeoff passes the wall,
the live driver collects the first checkpoint, and a saved pre-review
run-up replays exactly. The existing Lead Oxide diagonal and both straight
overflights still pass. A disposable earlier review using a five-second
run-up and projected traffic improved LeScrab's line but introduced a pack
collision in the verified 40-power Lead Oxide approach.

LeScrab's three first-lap times improved from 46.2, 44.3 and 44.8 seconds
to 30.5, 34.7 and 41.0 seconds. Its longest first-lap power dip fell to
3.5 seconds in seeds 0 and 1. In seed 2 a later dip lasted 8.6 seconds
following the clean opening. Across all 18 Garden laps, mean time fell
from 39.0 to 37.1 seconds and total time below 80% fell from 56.3 to 48.1
car-seconds. The number of drivers spending over a second below 80%
increased from six to nine. Airborne peer collisions remain a separate
problem.

#### Max Revenge's final Garden ramp

The 120 Hz seed-1 miss reproduces on driver v68 (`64c61c4`). Max Revenge
reserved ramp 258 and captured its run-up at tick 4006. An isolated replay
from tick 4080 reached the crest under neutral input without touching a
wall. By tick 4140, the live driver had slowed from 134 to 92 source
speed units and its steering target shifted about 1,070 cm sideways
from the planned ramp line. From that later snapshot, neutral input hit
the ramp face, while holding throttle still produced a wall-free
takeoff. In the pack the car followed the side target, then crossed the
crest plane grounded and roughly 7 m off line. It finished at 57.1 power.
The isolated replays establish reachability from those states without
peer interactions, through the crest.

The same pack on driver v71 (`1b8e32d`) launches from ramp 258 at tick
4067, refreshes its full-power protection after landing, and completes
the lap at tick 4756 with 98 power. The recorded trace also matches
driver v70 (`5b6c65a`); this comparison does not isolate an individual
change within v70. The earlier jump on the third leg still hits a wall
at tick 2720 before Max Revenge refills later on that leg.

#### Max Revenge's third-leg wall contact

The 120 Hz seed-1 trace reserves ramp 153 at tick 2419. At reservation,
the exit screen's centerline road probe sees no wall. The car leaves the
ramp at tick 2550 near the same centerline, with essentially zero lateral
velocity. Its first airborne input is a left roll. By tick 2640, the
chassis has moved about 7.8 m sideways from takeoff. At tick 2720 its
offset is still about 6.8 m and a wheel hits the wall. Max Revenge earns
no power before the hit and refills later on the third leg.

An isolated production-physics replay of the recorded inputs hits the
same wall on the same tick. A neutral replay from the exact takeoff
clears it and reaches wheel support. Removing lateral buttons from the
first 48 ticks of the recorded inputs also clears it; removing them for
24 ticks still hits. Neither clean replay earns a refill over the
recorded 300-tick window. The isolated replays establish that the
airborne inputs turn a clear takeoff into a wall strike.

From the same tick-2550 snapshot, changing only Max Revenge's allowed
stunts to a backflip or front tabletop let it land and bank 98 power
without wall contact, peer contact or added damage over the next 480
ticks. They banked at ticks 2912 and 2919. Both rolls and both lateral
tabletops hit walls in that window, as did the back tabletop. Suppressing
new scoring attempts produced a clean landing without a refill.

The existing predictive controller, with the three pitch maneuvers
available, qualified a clean flight and banked 98 at tick 2915. With
the full maneuver list it banked 98 without damage at tick 2856, then hit
Formula 7 after landing. Both predictive cases stayed clear of walls.
All variants replayed exactly from the saved takeoff. These were
takeoff-local profile trials with the rest of the pack running normally.

A disposable heuristic trial screened lateral candidates by feeding
their estimated net input duration into the existing fixed-pose
landing and wall forecast. From the unmodified tick-2550 state it
rejected both rolls, then the normal ranking chose the front tabletop
and banked 98 at tick 2919 with zero added damage. Replay was exact.
Using the full maneuver duration as one directional hold missed the
left-roll hazard and broke the 55-power Garden overflight. The
net-duration lateral screen passed all 43 active AI diagnostics,
including the 11 Garden checks and the Stage 1 crest regression.

In three 4,800-tick Garden seed-1 pack runs per variant, release tick
p99 was 2.83–3.15 ms with the screen off and 1.86–2.50 ms with it on.
The screen changes earlier stunt decisions and thus the later pack
workload, so this compares end-to-end runs rather than the isolated
cost of a wall query.

Driver v72 uses the net-duration screen for lateral maneuvers in the
heuristic controller within the existing attitude and angular-rate
limits for fixed-pose wall avoidance. A candidate that forecasts a
wall intersection yields to another eligible maneuver or ordinary
landing feedback. The broader screen changed a steep Stage 7 takeoff
and caused Formula 7 to miss the first checkpoint.

The regression runs the seed-1 Garden pack and checks for full power
with renewed protection, no wall contact or added damage, and exact
rollback through the refill. It saves the live takeoff to retain the
pack, actuator state, and AI planning history. In the separate replay
from the v71 takeoff, the restricted screen still chose the front
tabletop and banked 98 at tick 2919 without added damage.

#### Stage 1 opening-ramp traffic

The 120 Hz seed-0 pack uses six advanced racers. The opening contacts were
between racers pursuing power, so elimination totals do not identify whether
either approach decision was poor.

Canyenaro was already braking near the crest. In the observation used for
tick 420, LeScrab was about 467 cm ahead and 250 cm above, with the forward
gap closing. Holding the observed relative velocity constant for one
second gives a closest center separation of about 218 cm. This is a
warning from the available motion, not a prediction of the exact contact.
Canyenaro took off on tick 445 and first touched LeScrab on tick 461
without earning a refill. From snapshot frame 420, holding brake and
steering right for 24 ticks allowed the car to pass without peer contact,
wall strikes or damage, earn a refill, and make more progress by tick 840.
The other drivers continued to react, and Canyenaro resumed ordinary
control after the brief override.

Nimi took off on tick 396 and first contacted Formula 7 on tick 459.
Their passive forward speeds were nearly equal after takeoff. A straight
extrapolation of their observed velocities during the early flight did not
show their actual convergence under stunt inputs. A brief neutral interval
during flight avoided contact and preserved a refill in this replay.
A different pre-crest line also worked, but these trials did not identify
a reliable pre-crest warning for Nimi. It is a separate case for flight
control.

Driver v71 checks for convergence in three dimensions when a power
run-up is already climbing toward a higher car. The traffic policy
tries a heading away from the other car and requires a supported,
wall-clear ramp path before using it. The speed limit preserves headway
based on the cars' combined footprint. The existing traffic policy
handles cases without a qualified side path.

In the seed-0 regression the AI clears the approach without contact or
damage, banks a refill to 98, and collects the first checkpoint. The
test checks exact rollback from the run-up. The verified Garden
diagonal and straight overflight cases also pass.

The same change resolves the recorded Nimi–Formula 7 encounter. In a
paired Stage 1 replay with the crest policy disabled, the frame-421
forecast held the last applied input for each driver over 48 ticks. It
predicted a minimum center gap of 238 cm, compared with 364 cm if only
Nimi coasted. Holding both cars neutral showed no convergence in that
forecast. Live contact occurred at frame 458. Giving Nimi 24 neutral
ticks from frame 421 in the full pack avoided damage and earned 98 power.
The forecast used the simulation's recorded inputs and isolated motion,
so the gaps describe that trial rather than a general contact threshold.

With the crest policy enabled, Formula 7 is farther behind in flight
and the same held-input forecast bottoms out at 455 cm from frame 421.
Nimi earns 98 power at tick 746 with no peer contact or damage and no
input override. This case does not require an airborne policy change.

```sh
cargo test --locked -p nfm-content --test ai_diagnostics stage_one_racer_clears_crest_traffic_and_refills_with_rollback
```

#### Mixed-pack first-lap recheck (drivers v70 and v72)

The first-lap report reran `3504e4b` (v70, including the straight-overflight
review) and `98e9789` (v72) in release builds at 120 Hz. Each track used the
same six advanced racers in the same lineup for seeds 0, 1 and 2. Stage 7
was the holdout. Sampling ended at the first lap, elimination, or 90 seconds.
The [per-car results](measurements/ai-mixed-packs-v70-v72-2026-11-25.csv)
include peak damage and uninterrupted time below 78.4 power. The lap-time
change is the median of the paired differences among cars that finished at
both revisions.

| Track | First laps (v70 → v72) | Eliminations | Drivers with a dip over 1 s | Paired lap-time change |
| --- | ---: | ---: | ---: | ---: |
| Stage 1 | 12 → 18 | 6 → 0 | 6 → 6 | −0.62 s (12 pairs) |
| Garden (Stage 17) | 18 → 18 | 0 → 0 | 9 → 9 | +0.37 s (18 pairs) |
| Stage 7 | 15 → 15 | 3 → 3 | 14 → 15 | +0.28 s (15 pairs) |

On Stage 1, Formula 7 and LeScrab went from elimination before the first gate
to finishing in every seed. Nimi and Canyenaro no longer dropped below 78.4
power. The six remaining dips over one second belong to Formula 7 and LeScrab,
which previously went out too early to record those dips.

Garden seed-0 Nimi stayed above 84 power on both revisions. In v72 it banked a
30-point surf award on the earlier third-leg flight at tick 2941 and took off
from the next rise at tick 3106 with 98 power and 76 reserve units. It landed
upright and banked zero from that second flight. Its earlier refill kept it
at 98 through the landing. It finished in 37.45 s in v72, down from 43.93 s
in v70. The 8.75-second dip from the pre-overflight-review run did not recur.
Garden still had individual setbacks. For example, seed-2 Canyenaro lost
9.13 s and its longest dip grew from 5.26 s to 9.45 s.

On Stage 7, Formula 7 collected the first gate in each pack and was eliminated
at ticks 826–827, with identical timing, progress and peak damage at both
revisions. This is a repeatable post-gate case for a separate traffic and
contact trace. The holdout also exposed slower surviving cars, including
seed-0 LeScrab, which took 14.90 s longer.

```sh
cargo test --locked --release -p nfm-content --test ai_diagnostics report_pack_lap_power -- --ignored --nocapture --test-threads=1
```

#### Stage 7 Formula 7 elimination starts before the gate

The 120 Hz v72 pack trace reproduced the same encounter in seeds 0–2.
Formula 7 was grounded and undamaged before colliding with the descending
Canyenaro at tick 775. Its damage passed Formula 7's 4,200 limit by tick
781 and reached 4,847–5,054 by tick 786. It collected gate 1 at tick 816
and was eliminated at tick 826 or 827 when the destruction timer expired.
The trace showed no wall contact through the elimination.

Same-input replays retained each car's saved motion, progress and the race
random state, then fed all seven recorded input streams into the normal
simulation. Formula 7's body, dynamics, integration and progress matched
the AI-driven pack on every tick. The ordinary AI also replayed exactly
from the original rollback states. Moving the other cars out of reach from
frame 774 yielded zero damage through the original elimination tick in
all three seeds. The recorded inputs in that branch still had to cover
more ground to reach the gate, since they no longer had the impact's speed
gain. Moving the peers away one tick before gate collection was too late:
the destruction timer was already running and expired on the original tick.

A disposable live-pack experiment replaced only Formula 7's input after the
AI selected controls. Holding brake and left for 24 ticks from frame 724
or 736, then handing control back to the AI, avoided both car and wall
contact and collected the gate at tick 915 or 914 respectively in all
three seeds. Formula 7 took zero damage through tick 1100. The same
24-tick input from frame 748 still touched Canyenaro but reduced damage to
381–420 and survived. Brake alone in the seed-0 sweep still collided and
was eliminated at every tested start (frames 700–774) and hold (12, 24
or 36 ticks).

The observations available to Formula 7 showed a descending peer close
to its route. At the start of tick 756, Canyenaro was about 7 m above,
1.7 m to the side, and 0.5 m behind along the straight. The ordinary
traffic policy evaluates peers within 4 m vertically and ahead of the
current aim. The specialized three-dimensional crest check applies to
power approaches, while Formula 7 was following its race route on the
ground. A follow-up should qualify when an airborne peer is likely to
enter the grounded driver's path, including a clear overhead pass as a
counterexample. The successful inputs establish room to maneuver in this
pack. The trigger and side choice still need qualification.

#### Predicting descending traffic before choosing a lane

A disposable policy estimated when a falling peer would enter the shared
height band, using observed vertical speed and authored gravity. It checked
the minimum horizontal gap during that interval, including peers slightly
behind. Five controlled cases distinguished the Stage 7 geometry from a
peer crossing the line while still high, remaining overhead, rising, or
descending outside the lane.

The initial response reused the ordinary traffic detour and following speed.
Formula 7's damage, gate progress and elimination tick were identical to v72
in all three Stage 7 packs. Stage 1, Garden and Stage 7 retained their first-lap
completion counts, but the Garden Max Revenge stunt regression hit a wall at
frame 2521. The prototype was kept out of the driver.

On the final approach in seed 0, the live detector flagged Canyenaro at
frame 719, 56 ticks before contact. At frame 736, one of the successful
manual intervention frames, it projected a conflict about 26 ticks ahead.
The ordinary passing planner returned no target at either
frame, and it kept rejecting both sides through the encounter. Its two
candidates are fixed 600 cm lateral offsets and must pass the full
straight-line lane screen. The manual replay established that a short
steering input could work within that same time window. These results
support comparing reachable short steering arcs at the projected conflict
time before widening the detection rule. Such a comparison should include
static wall checks, other nearby peers, and a clear overhead pass.

#### Short steering arcs at the predicted contact

From the saved Stage 7 pack, disposable rollouts used the production
single-vehicle physics for Formula 7 and each nearby car. For the initial
comparison Formula 7 returned to its recorded inputs after the short hold.
Peers coasted, held their last applied inputs, or used their recorded
inputs as a reference. The rollouts screened walls and measured minimum
three-dimensional centre separation. They did not resolve car-to-car
contact, so the distances are comparative estimates.

| Canyenaro inputs, frame 736 | Recorded Formula 7 line | 24 ticks of brake and left | 24 ticks of brake and right |
| --- | ---: | ---: | ---: |
| Neutral | 314 cm | 380 cm | 127 cm |
| Last applied input held | 163 cm | 495 cm | 287 cm |
| Recorded inputs | 192 cm | 467 cm | 208 cm |

Every branch in the table stayed clear of walls over the 72-tick forecast.
Brake and left increased separation in every peer-input model, and a
36-tick hold could bring Formula 7 closer to LeScrab later in the window.
This is a short steering decision through traffic with different arrival
times, rather than a choice of a permanent lane.

A live-pack probe then selected controls using only observations and the
last applied inputs. It forecast the straight continuation and two 24-tick
brake-and-steer candidates, discarded wall strikes and paths that entered
the clearance envelope of any active peer, then ran the selected hold in
the actual pack. All bots resumed ordinary AI control after the hold. The
72-tick version selected brake and left at frame 720 in all three Stage 7
seeds, avoided Canyenaro and collected the first gate at tick 908. It hit
LeScrab at tick 881, taking 307–319 damage, and survived to tick 1100.

Nine forecast horizons between 36 and 72 ticks selected starts at frames
720, 732 or 744. All 27 Stage 7 trials avoided Canyenaro, stayed clear of
walls and collected the gate. Each still contacted LeScrab, 114–137 ticks
after the end of its steering hold. The earlier manual intervention from
frame 736 cleared both cars. The result supports qualifying the return to
the racing line against live traffic, since the later encounter is beyond
the initial forecast and changing its length did not remove the contact.

The Garden seed-1 holdout selected no overrides at any tested horizon.
Max Revenge still refilled at tick 2919 with no wall contact or added
damage during the jump. These probes use 120 Hz and one lineup per track.
The selector and its hold timers stayed in the disposable experiment.
