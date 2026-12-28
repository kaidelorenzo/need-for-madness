# Testing AI with the real game simulation

AI quality needs three kinds of evidence. Use small tests to understand a
specific decision, complete scenarios to prove the decision can accomplish its
goal, and repeated races to measure the consequences. These run the production
`Simulation` and ordinary inputs, without graphics, networking or mock physics.
Bevy menu/schedule tests remain separate UI coverage.

## What should pass or fail

A behavioral test asks whether a specific decision or capability is appropriate
in a controlled situation. Pair it with a nearby counterexample: attack a
reachable vulnerable rival, decline the same chase at insufficient power, and
reconsider when a wall separates the cars. Verify execution too: a goal label
alone does not establish that steering produces contact or reaches a repair.
Save/load and rollback equality remain hard contracts.

Pack survival, population lap-time quotas and uninterrupted power exposure are
comparative observations. Offense and defense oppose each other: stronger
attackers can reduce survival without making the opponents worse drivers.
Taking damage or spending power can be worthwhile when it advances a win.
Do not require every metric to improve, or tune policy just to meet those quotas.
Keep progress, damage, power, outcomes and individual traces together, then
investigate concrete poor decisions or execution failures.

Treat avoidable braking as a candidate driving failure. Start the replay when
the driver could first observe the hazard, then compare braking with earlier
steering at speed and with steering while coasting. Check clearance from the
hazard and nearby cars, checkpoint collection, and pace through the next
segment. Include a nearby case where slowing is necessary.

The former grid-health, mixed-pack finisher, full-pool pace and lap-power quotas
are optional reports, not acceptance gates. Their commands are documented in
[tactical opportunity qualification](ai-tactical-opportunities.md). Controlled
traffic, checkpoint, resource and physical contact tests remain active.

## Wasting and ambush checks

Driver 75 uses the same ordinary collision physics as driver 74. The
`wasters_finish_a_wounded_rival_before_chasing_a_closer_healthy_car` test
checks all three combat presets at 21 and 120 Hz. The attacker must select the
off-line rival at 95% damage, receive credit for wasting it and survive.
`overlapping_traps_follow_the_leaders_lane_and_ignore_trailing_rivals` moves
the leader between lanes, swaps the standings and advances the leader past
both windows while the trailing car still has a viable site.

For a short campaign comparison, run the first 20 seconds of NFM2 stages
17, 18, 21, 22 and 26 (combined numbering), seeds 0 through 2, with the
human holding throttle in 2000 Tornados. Sum post-step ticks where a bot is
still alive and its goal is combat or ambush. At 21 Hz the 15 openings gave
the following totals.

| Driver | El King | M A S H E E N | Other bots | All eliminations |
| --- | ---: | ---: | ---: | ---: |
| 74 | 1,279 | 144 | 1,584 | 12 |
| 75 | 2,014 | 1,967 | 3,539 | 13 |

At 120 Hz driver 75 recorded 22 eliminations in the same openings. The
simulation credited five to El King and four to M A S H E E N using
`wasted_by`. Collision credit includes incidental hits. These short runs
measure combat activity and outcomes separately and do not establish a
full-race kill rate.

## First-lap comparison

Run `cargo test --locked -p nfm-content --test route_pace -- --ignored --nocapture`
to measure one advanced Lead Oxide racer on each of the 32 original stages.
The human car starts away from the circuit. Each run uses seed 0 and 120 Hz
and ends at the first lap, destruction or 60 seconds.

The [paired stage data](measurements/ai-route-pace-v74.csv) compare driver 73
with 74. Both finished the same 17 laps within the limit. Their combined time
fell from 581.20 to 565.63 seconds. Six laps were faster, nine unchanged and
two slower (stages 6 and 20). Across all stages, gates collected rose from
149 to 151. Time outside the corridor fell from 6,555 to 5,020 ticks, though
stage 26 worsened from 258 to 671. Wall contact starts stayed at 114, with
93 on stages 30 and 31 alone. These runs cover one car without traffic.

A possible miss is a crossing of the next checkpoint plane within 30 m
without progress (13 to 10). This can include repeated crossings. Outside
ticks count horizontal distance over 20 m from the projected route, which is
bounded by checkpoint progress. Clean landings (295/319 to 304/322) require
at least 250 ms airborne followed by support inside the corridor without
wall contact or capsize. These measures use the driver's pre-step observation.
The report also times simulation steps in nanoseconds, excluding sampling.
Host load affects these timings, so compare them separately from driving results.

## Capability contracts

Keep fast Rust tests beside the capability they exercise. Examples include:

- Comparing a car-specific roll-duration forecast against actual rotation at
  21/120/240 Hz and different handling strengths.
- Keeping the immobilized-car reverse controller out of moving-path and wide-turn
  navigation, even when the steering target recedes.
- Releasing a Recovery direction latch, then growing rotation in the actual
  solver without accidentally applying the drivetrain brake.
- Checking conservative wall-query filtering against the complete collider list.

Checkpoint recovery scenarios cover both collection axes and both directions,
including sideways and backwards-facing landings outside the opening. They use
an authored route so outgoing-road preview cannot hide an uncollected gate, and
compare complete state with rollback replay at 21 and 120 Hz. A diagonal road's
arrival plane is not the checkpoint's actual collection plane. These are
collection and guidance contracts, not identical-trajectory or lap-time targets.

Use exact assertions for discrete gates and deterministic state. Use physical
bounds for geometric/continuous behavior. Raising a binding cruise cap should increase attainable pace on an empty
straight; it need not improve lap time through bends and jumps.
Do not demand identical trajectories between different simulation rates.

## Complete goals

A useful scenario starts before the decision, not halfway through its successful
outcome. The resource scenarios begin grounded and offset from a ramp. One must
approach, jump, perform a source-awarded trick and earn power. Another must
approach, launch toward an elevated ring and actually repair. Both run at 21 and
120 Hz and compare complete state against rollback replay every tick.

```sh
cargo test -p nfm-sim --all-features
cargo test -p nfm-content --test loading
```

Existing content scenarios cover the full car pool, mixed traffic, compound
rails, Nimi's blocked-road detour and the stage-26 finish. Small scenarios explain
failures; the real-track checks protect the integration. A failing broad race
should lead to a saved state or focused scenario, rather than a track-specific
steering exception or a relaxed finish budget.

## Banking an earned refill

The Lead Oxide stage-1 check locates an airborne pending reward sufficient for
strict max-power overflow on the return leg, then requires the actual award and
countdown. It runs the ordinary game from the grid and compares every tick with
rollback at 21 and 120 Hz. The original five-second landing budget starts at
the actual takeoff, not when the pending reward becomes sufficient. An ended
stunt without the award fails immediately; a later jump cannot rescue the test.

This replaces an obsolete assumption that update 252 is airborne. The earlier captured
21 Hz run was still on the ramp then, departed at 254, earned a sufficient pending
award at 265 and banked it at 314 without damage. The former failure was in the
test setup, before it reached the banking decision. No AI or award logic was
changed to preserve that old timestamp.

```sh
cargo test -p nfm-content --test ai_diagnostics an_earned_refill
cargo test -p nfm-content --test ai_diagnostics report_earned_refill_timeline -- --ignored
```

The optional trace writes `nfm-earned-refill-{stage}-{model}-{hz}.csv` and its
corresponding `-states.txt` under the system temporary directory. These retain
pending reward, controls, landing state, actual power/countdown and race progress.

## Full-physics prediction checks

[Motion prediction](ai-prediction.md) describes branch isolation and current
qualification. Exact single-vehicle forecast tests compare production body,
actuator, integration and RNG state against actual ticks. The low-power flight
case requires an actual landing award; corner and straight-line tests measure
physical motion rather than counting input reversals. Both the default ground
follower and the selectable predictive follower retain straight-line coverage.

Advanced presets now use predictive ground steering after the additional
qualification below. Basic/custom defaults retain the direct follower. The
optional `report_predictive_steering_cost` diagnostic records mean, p99 and
maximum real step cost without a machine-dependent pass threshold.

## Repeated race evaluations

```sh
cargo run --locked -p nfm-tools -- ai-eval examples/ai/evaluation.toml > report.toml
```

The config supplies real `RaceOptions` for each case, seeds, tick rates and a
bounded duration. The example runs six-car packs on stages 1, 3 and 7 for 90
seconds, with three seeds at 21/120 Hz. The stationary human is moved off the
racing grid. Change car order/lineup as well as seeds: deterministic profiles
and an unchanged grid can produce very similar runs despite different seeds.
Reserve additional tracks and lineups as holdouts before enabling a policy by
default. Combat needs separate cases with actual opponents and combat profiles;
a racing-only pack does not qualify waster behavior.

The TOML output records each bot's first lap (absent if not completed), completed
laps/checkpoint, mean power/damage, low-power time, time stationary, recovery and
resource-goal time, repairs, actual distance travelled and elimination. Means
cover active simulation time; wasted/finished cars stop accumulating those means.
Stationary means supported chassis displacement below 1 m/s, not an indicated
speed that can remain high against a wall. It is a symptom, not proof of a bug.
Report finishers alongside lap times: ignoring nonfinishers makes a failing
controller look fast. Keep individual car results as well as aggregates.

A run also records tick rate, seed, duration, content fingerprint, final checksum
and evaluation wall time. Keep the suite and source commit with reports. Wall
time includes measurement overhead and is not a CPU-only performance benchmark.
Set `verify_replay = true` to additionally check full rollback state every tick;
it deliberately costs more. Same-rate replay must be exact. Cross-rate quality
comparisons are observations, not golden checksums or Java parity requirements.

Before/after comparisons should use the same content, lineup, seed set, runtime
budget and machine. Review pace, survival and resources separately rather than
inventing one score. A policy can earn more power and still be a worse racer.
No CI, headless input protocol or testing-only simulation behavior is needed.

## Movement foundation qualification

Recorded AI-driver-v15 comparison (`8fa5567`) against `d4c9114`, using the example suite: six different bot models,
three seeds, 90 seconds, identical lineups/settings. Each row covers 18 bot-runs.
These are bounded observations, not statistical confidence or new acceptance
thresholds. Some seeds produce closely related races.

| Stage | Hz | Bots completing a lap, before → after | Total laps, before → after | Wasted, before → after |
| --- | --- | --- | --- | --- |
| 1 | 21 | 12 → 15 | 36 → 45 | 6 → 3 |
| 1 | 120 | 15 → 15 | 47 → 43 | 3 → 6 |
| 3 | 21 | 15 → 12 | 18 → 17 | 3 → 6 |
| 3 | 120 | 15 → 15 | 19 → 21 | 3 → 3 |
| 7 | 21 | 7 → 0 | 7 → 0 | 3 → 10 |
| 7 | 120 | 3 → 3 | 3 → 3 | 3 → 6 |

The retained capabilities do not yet make a consistently stronger racer.
Stage 7 remains a clear navigation/survival weakness, including regressions.
Track/car-level observations and a narrow reproduction should drive the next
change; neither movement alone nor extra power proves better racing. The next
study should isolate the first rail encounter or missed turn of a particular
car, keeping the pack as a separate integration observation.

Disposable steering-unwind/pure-pursuit controllers assumed a turning-circle
model that did not match the source tyre slip and were removed. A signed
waypoint-progress reverse detector also interrupted moving cars; immobility
and navigation failure remain separate responsibilities. Tabletops and explicit
power-ramp goals are implemented but absent from the advanced defaults because
their additional power did not consistently repay their pace/survival costs.
The retained corner preview follows a finite path and spends its lookahead
reaching the incoming corner before considering the outgoing leg. It still
requires a clear shortcut. A pure geometric contract and the existing Nimi wall
scenario cover that distinction; it does not qualify steering at all speeds.
The remaining runtime changes are path lifetime/corner preview, car-specific
stunt feedback, correct aerial capability use and reusable resource approaches.
Physics and human controls are unchanged.

The later v16 focused-racer forward-flip/ordered-selection preset and car-role
preferences have focused capability/transfer tests; the table above does not
qualify their whole-race pace. Explicit-profile evaluation cases bypass automatic
role assignment, so add menu lineup tests when studying car-role mixtures.


## Predictive ground steering qualification

AI-driver-v18 comparison, using the example suite reduced to seed 0 and 60 seconds.
Each row contains six bot-runs with identical content, lineup and settings. This
small exploratory comparison complements the unchanged full-car-pool, traffic,
Stage 26 and Stretch/Nimi regression budgets; it does not qualify every track.

| Stage | Hz | Bots completing a lap, direct → predictive | Best lap seconds, direct → predictive | Wasted, direct → predictive |
| --- | --- | --- | --- | --- |
| 1 | 21 | 5 → 5 | 21.4 → 17.5 | 1 → 1 |
| 1 | 120 | 5 → 6 | 22.0 → 17.8 | 1 → 0 |
| 3 | 21 | 5 → 5 | 38.7 → 34.9 | 1 → 1 |
| 3 | 120 | 4 → 4 | 40.9 → 32.9 | 1 → 2 |
| 7 | 21 | 0 → 0 | — | 2 → 1 |
| 7 | 120 | 0 → 0 | — | 1 → 1 |

Stage 7 still needs a narrow rail/turn investigation. Faster finishers alone do
not establish a stronger whole pack. Safety-cost pruning preserves all six final
checksums and has bounded/unbounded unit comparisons. See
[the prediction design](ai-prediction.md) for its proof and measured release cost.


## Resource planning and race-aware repair qualification

The evaluator reports active seconds and fractions below **80% / 90% of maximum
power** (maximum 98, thresholds 78.4 / 88.2), alongside mean power. Ground and air
count; finished/wasted cars stop contributing. Always compare survival, pace and
active time too: dying early must not look like better power maintenance.

`repair_requests` starts when the driver's damage policy says repair matters,
including strategic waiting and power preparation. Completion delays use actual
repair counters, not selecting a repair goal. `repair_waiting_seconds` and
`repair_preparation_seconds` distinguish those phases; unfinished requests expose
`unresolved_repair_seconds` rather than disappearing from successful averages.
Incidental repairs without a request increase `repairs`, not completed decisions.

For an elevated repair, strategic proximity uses the stable **run-up entry**.
The active steering target may already be the crest; using it for proximity
would let racing consume the alignment distance before repair takes control.
Ground-level repairs still use the ring itself. The repair planner chooses when
to hand over; the shared driving controller continues to own steering.

The moving low-power regression starts Tornado Shark at 70% damage, 40 power,
speed 160, and a 600-unit lateral offset. Its entry is within the ordinary
opportunity radius while its crest is farther away. Previously the 120 Hz car
waited until update 109, lost run-up speed and failed to repair in ten seconds.
Claiming the entry on update one repairs in approximately 2.82 seconds, with no
change to physics, lift strength, power requirements or execution timeouts.
These timings are observations; the tests require the decision and actual repair,
not a fitted launch speed or timestamp.

```sh
cargo test -p nfm-sim --all-features a_nearby_repair_runway
cargo test -p nfm-sim --all-features repair_run_up_keeps_its_corridor
cargo test -p nfm-sim --all-features report_moving_low_power_repair -- --ignored
```

The optional report writes `nfm-moving-repair.csv` and
`nfm-moving-repair-states.txt` under the system temporary directory. The complete
resource suite also checks strategic waiting, urgent repairs, power preparation
and per-tick rollback replay at 21/120 Hz.

The resource study uses six mixed models, seeds 0/1, 60 seconds at 21/120 Hz on
stages 1/3/7, focused racers on 26, and reserved stage 16. The runnable
[evaluation suite](../examples/ai/evaluation.toml) includes those cases; set its
duration/seeds to those values to reproduce this study. Report aggregates live
in [the resource comparison](measurements/ai-resource-v21.csv). Each row is twelve
bot-runs, but some seeds repeat trajectories; they are not twelve independent
statistical samples. The baseline is `32dfcf0`, instrumented only for metrics;
all twenty final checksums match its uninstrumented report. Baseline repair
request times are inferred from damage thresholds (potential one-tick offset),
whereas the new implementation records the actual decision tick.

Focused contracts cover:

- Close finish, comfortable lead, trailing late, on-line repair, early investment,
  and a lapped racer whose opponent is on the final lap.
- Strategic waiting followed by actual repair versus an urgent immediate attempt.
- Low-power preparatory scoring, real power award, then an elevated ring, at
  21/120 Hz with exact replay through the entire sequence.
- Stationary and off-center ramp approaches at different starting powers/speeds;
  real stage-1 repair at both rates and urgent stage-7 repair selection.
- Full-power protection renewal, lift-assisted short flights, and replay.

At AI v21, the two pre-existing stage-1 quality budgets were unchanged. The
repeated-lap Drifter case completes three of four required laps in 125 seconds
at 21 Hz; the 120 Hz mixed pack, seed 1, has three of the required four lap
finishers in 35 seconds. The diagnostic `report_stage_one_resource_plans` shows
repeated moving loops near the lower turn after resource jumps; this is not
immobility and must be addressed in navigation/control. The broad full-car-pool
pace budget still passes. These recorded failures qualify that version; individual repair/stunt successes
do not establish stronger racing on
every track. Stage 7 still has no completed laps in this study.

The optional five-second cost report (six bots, optimized test profile, this
cloud machine) measured predictive mean/p99 step times of 1.19/10.57 ms on stage
1 and 2.28/9.79 ms on stage 7, with peaks 37/47 ms. This includes both airborne
and ground planning, with no wall-clock decision cutoff. It is not a release
laptop benchmark. Episodic search cost and long-horizon navigation remain work.


## Checkpoint-directed navigation (AI v22)

Navigation reuses the existing tick-local projection instead of maintaining a
second monotonic waypoint cursor. Racing forecasts re-root at the car, evaluate
the actual next checkpoint through temporary detours, and can choose rolling
slowdowns when steering alone would orbit a missed gate. Resource run-ups keep
their deliberate alignment. The first-lap route query excludes the artificial
finish-to-start closure until a later lap.

Short contracts cover both gate orientations, four car models, and 21/120 Hz.
Cars start just past a missed gate and must collect it through ordinary inputs
within eight seconds; every tick matches GGRS replay. Separate decision tests
cover continuous reprojection after displacement, an uncollected gate near its
outgoing road, a gate hidden by a temporary detour, and the long-stage closing
segment. Neither actual checkpoint envelopes nor physics have changed.

The earlier stage-1 repeated-lap and mixed-pack pace regressions pass again,
with their original budgets. The real stage-1 repair contract also passes at
both rates. Three unchanged full-Stage Stretch/Nimi 90-second checks regress:
normal and experimental direct steering, and experimental predictive steering.
These are retained failures, not removed tests or relaxed budgets.

The new focused Stretch matrix starts at the ramp and wall approaches: both
physics modes, direct/predictive steering, and 21/120 Hz all pass with exact
replay. That separates local traversal from earlier route/resource decisions.
The ignored `report_stretch_ramp_safety_stop` captures a full-run slowdown near
the ramp at 186830: a ground forecast reports a wall touch and selects safety
braking. The longer run can stop/retry there despite the isolated approach
working. Safety admission, approach speed/attitude, and controller handoff remain
an investigation; weakening wall safety also breaks the real barrier contract
and is not retained. The v21 CSV above is historical, not a measurement of this
navigation version.


Checkpoint supports are one example of general solid-obstacle feasibility.
The pole matrix contains 56 cases: both gate axes/sides, Tornado Shark and Nimi,
21/120 Hz, center-clear/body-clipping approaches, immediate contact, a clear
opening, and checkpoints already collected. A previous-version reproduction
(`78417e7`) gets Tornado Shark stuck at a collected gate's pole at 21 Hz; the
current shared planner clears the tested cases through ordinary controls and
exact replay. This does not establish that every possible collision state clears.

Configured ground prediction now applies to point goals too. Previously an
absent approach/following waypoint bypassed it, including ordinary combat
targets. A point goal's implicit moving origin is not a path change; cached input
sequences retain their normal planning cadence. A focused real-solid scenario
proves that a point pursuit uses the configured predictor and avoids the barrier.
No checkpoint-specific avoidance rule or physics change was added.

## AI v23: distinguish a blocked ray from a blocked drive

The three v22 Stretch failures above now pass with their original budgets at
21/120 Hz. The geometric obstacle policy was replacing an achievable rising
approach because its conservative horizontal ray intersected the ramp's sides.
The policy now forecasts that approach before detouring, checks swept footprint
clearance between ticks, and requires the endpoint to clear the same reported
obstruction. Collision-safety scoring was not relaxed and physics is unchanged.

Small custom tracks belong beside the capability under test. Construct `Track`
and `Tracker` geometry directly in Rust, then build a normal `RaceDefinition`
and run `Simulation`. This avoids art, music and loader setup while exercising
the authoritative collision representation and ordinary controls. Current
obstacle tests compare a ramp that clears a low barrier, the same ramp against
a taller barrier, and the low barrier without a ramp at 21/120 Hz. A separate
test prevents a safe forecast prefix before a wall from authorizing passage.
Keep real asset-loaded tracks as integration coverage; these fixtures do not
replace testing authored content or justify a new track editor.

The default racer's blocker test now checks its swept footprint every tick
instead of demanding a fixed lateral offset 100–600 cm after the obstacle's
far edge. Merging back after clearing the solid is valid. No-contact, finish
budget and exact rollback assertions remain in place.

Qualification: 408 simulation tests pass (83 ignored diagnostics); all three
focused navigation/replay tests pass, and the full content loading suite reports
20 passing, one failing and one ignored. The remaining failure is the 21 Hz,
seed-0 mixed stage-1 pack: 3/6 rather than 4/6 lap finishers within 35 seconds.
The full car-pool pace contract still passes. Giving every valid saved detour
priority restores that pack result but regresses a full Stretch traversal, so
that blanket change is not retained. Detour persistence versus adopting a
forecast-validated approach remains a quality investigation; neither timing
budget was relaxed. Strict Clippy passes.

The full game/menu run has 282 passes, eight ignored tests and one regional
migration timeout before a race starts. That exact test passes when run alone
(7.78 seconds). Keep the full-run timeout visible as a concurrency/timing
qualification limit; the isolated retry does not make the original run green.

## AI v24: shared physical navigation map

[AI navigation](ai-navigation.md) describes the new cached support/connection
map, directed A* ground routes and footprint-aware compound ramp runs. Tests
cover finite vertical clipping, different-height overlaps, point-only contacts,
opposite ascents, narrow successor faces, rotated compound lanes, overlapping
different grades and a launch query reaching the actual combined crest. Full
route tests check every segment and stable repeated results. A loaded custom
rough-road model verifies that raised decorative vertices leave physical
support and predicted landing height on the flat collision surface. The obsolete
derived visual-triangle path has been removed; rendered artwork is unchanged.

Current qualification:

| Check | Result |
| --- | --- |
| Simulation library, all features | 418 pass, 83 ignored diagnostics |
| Focused real-track navigation with exact rollback | 3 pass |
| Content loading and full-race contracts | 19 pass, 2 fail, 1 ignored |
| Network/server libraries | 58 / 9 pass |
| Strict simulation/content Clippy | Pass |
| Game/server all-target compilation | Pass |

The retained content failures are the 21 Hz seed-0 mixed stage-1 pack (3/6 lap
finishers by 35 seconds; minimum 4/6), and experimental non-predictive Stretch
at 21 Hz (z=273669 by 90 seconds; must pass 320000). The latter is a regression
from v23's timing contract. The predictive Stretch driver, isolated wall/ramp
matrix, repeated stage-1 laps, real repair scenarios and full car-pool pace
contract pass. Neither failing budget has been relaxed.

The full Stretch trace shows progress interspersed with slow/revisited power
run-ups. It does not establish that a single wall traps the car throughout.
Next isolate run-up selection and approach completion against shared routes and
ramp passages. Passing geometry contracts is not a claim of stronger racing on
every track.

For one-time construction cost and feature counts:

```sh
cargo test -p nfm-content --test ai_diagnostics report_navigation_map_construction -- --ignored --nocapture
```

The optimized-test cloud report measured roughly 1–7 ms per map over stages
1/7/16/26/32 after removing the decorative triangles. This runs when track data
changes; it is not a release/laptop frame-time guarantee. Car-specific graph
edges and motion admission still have runtime costs.

## AI v25: resource approach lifecycle and reachable joins

`a_missed_resource_launch_retires_instead_of_turning_back_after_its_exit`
checkpoints an actual selected power/urgent-repair approach, displaces the car
past its crest, and verifies forward progress without retaining the old task.
`entering_a_run_up_lane_aims_forward_even_before_heading_alignment_finishes`
checkpoints an approach with incomplete alignment inside its usable lane and
verifies that actual driving continues toward the crest. Both cover 21/120 Hz
and compare complete GGRS replay snapshots each tick.

The region-routing tests enclose the preferred point while leaving another
portion of the lane reachable. They validate the selected alternative and every
route edge, both polygon windings, stable repeated results, already-inside joins
and invalid input rejection. These establish geometric reachability, not that
all cars can execute every admitted approach at their current speed. Existing
real-jump power and elevated repair scenarios retain their original budgets.

Qualification: 423 simulation tests pass, 83 diagnostics ignored; the three
real-track navigation/replay contracts pass; strict simulation/content Clippy and
game/server all-target compilation pass. Content loading is 20 pass, one fail,
one ignored. All three full Stretch traversals pass again, including experimental
non-predictive 21 Hz. The unchanged mixed stage-1 seed-0 21 Hz failure remains
3/6 lap finishers by 35 seconds (requires 4/6). Full car-pool pace passes. These
results supersede the v24 qualification above; no timing budget was relaxed.

## Paired traffic and arbitrary-state scenarios

Tests can build a race with arbitrary content, lineup, seed, rate and AI profiles,
then edit a complete `Snapshot` or capture one during actual driving. Load it
through `RollbackState` with GGRS's `LoadGameState` request. This keeps production
physics, progress and AI control in use. A captured state retains wheel velocities,
contact/integration state, damage, power, AI memory, randomness and absolute frame
clocks, which avoids inventing an internally inconsistent landing or skid.
An intervention defines a new history: a live GGRS session's older save cells
still describe the original race. The focused traffic contract saves/loads and
replays four-tick blocks from the altered state, preserving the original clocks
and comparing complete snapshots after every forward tick and replay.

The optional paired experiment keeps all roster slots and the selected car's
original grid state, moving the other cars far away rather than declaring them
eliminated or altering collisions. Later RNG consumption and strategic observations
can diverge; this is a gameplay counterfactual, not a claim of identical subsequent
random draws. The full baseline still reproduces the original failing pack.

```sh
cargo test -p nfm-content --test ai_diagnostics compare_pack_with_isolated_grid_slots -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_displaced_racer_branches -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics displaced_pack_survivor
```

Seed-0 Stage 1 observations with AI v25 (first lap, seconds):

| Car / grid slot | 21 Hz isolated | 21 Hz pack |
| --- | ---: | ---: |
| Formula 7 / 1 | 16.29 | Wasted at 1.10 |
| Canyenaro / 2 | 23.71 | 33.90 |
| La Vita Crab / 3 | 22.19 | 33.95 |
| Stretch Nimi / 4 | 22.57 | Not within 35 |
| Max Revenge / 5 | 24.10 | 22.62 |
| Lead Oxide / 6 | 18.43 | Wasted at 20.43 |

At 120 Hz, all six isolated cars finish in 16.95–23.10 seconds; five pack cars
finish within 35 seconds and one is wasted at 1.03 seconds. Traffic changes both
survival and pace, and can even improve an individual's lap. The pack's 4/6 budget
therefore mixes several concerns; it does not diagnose a navigation defect alone.
It remains unchanged.

The focused fixture captures Stretch Nimi after six seconds of the failing 21 Hz
pack. With the surrounding cars moved away and all its own state intact, it
captures the first gate 1.905 seconds later (race time 7.905), versus race time
15.381 in the original pack. Clearing its AI memory does not improve that capture.
The active regression verifies actual checkpoint capture, survival and exact
rollback; it already passes without an AI behavior change. At 120 Hz the same
six-second timestamp describes an earlier off-road displacement, not this missed
gate scenario, so it is covered by the paired observation rather than given the
same short gate-recovery expectation.

This does not prove every displaced racer recovers well. Next isolate checkpoint
approaches while traffic remains present, especially a returning racer meeting
oncoming cars. Do not infer that all saved detours should be discarded, that cars
must avoid every contact, or that a runtime memory reset is justified.

## AI v26: moving takeoffs and Nimi's traffic losses

The detailed contact report (`report_nimi_contact_recovery`) records actual
car-contact attribution, wheel-mean velocity before/after each contact tick,
heading change, wall contact and damage, plus source power increases. Counts are
contact ticks, not distinct impacts; power increases are capped by the engine's
98-point maximum and do not measure the uncapped award. First-leg sideways offset
is measured from Stage 1's straight first-gate centerline, not a general route
width classifier. Power-duration thresholds are 80%/90% of 98.

In the v25 21 Hz pack, Lead Oxide hits returning Nimi at race time 7.190 seconds:
its mean source-Z velocity reverses from -93.0 to +188.2 in that tick. More contact
between 7.19 and 8.05 seconds sends it away from the missed gate again. At 120 Hz,
early grid contacts give it a large sideways/upward velocity and it reaches about
150 metres sideways from the first-leg centerline. These are observed contact
and subsequent motion, not isolated per-pair impulse measurements: each tick also
includes ordinary movement and may include multiple cars.

Nimi's `moment` is 1.1 versus Lead Oxide's 1.43 and Formula 7's 0.75. The source
collision engine uses power, speed and this mass-like coefficient for dominance;
it does not divide received velocity impulses by target mass like a rigid-body
solver. Its handling alone therefore does not establish why a particular crash
is worse. No handling, mass, collision response or damage was changed here.

The solo trace found an independent decision problem: at 21 Hz Nimi corrects
its first airborne attitude but never starts a scoring maneuver. The full-motion
admission call required angle error below 15 degrees and angular rate below 0.5,
so residual takeoff rotation could exclude the entire opportunity. At 120 Hz it
passed that gate and earned first-jump power.

Removed that prerequisite only from full coupled-rollout admission. The rollout
already starts from current pose and actuator channels, executes the actual
controller, and rejects wall contact, excessive damage, capsized landings and
out-of-corridor landings. Analytical/fallback maneuver gates remain unchanged.
Existing attempt limits, search cooldown, time budgets and safety limits remain.
This can evaluate more candidates; it is not a claim of reduced CPU cost.

`solo_nimi_earns_power_on_the_first_ramp` reproduces the failure at 21 Hz before
the change. It now verifies an actual source-awarded power increase at 21/120 Hz,
without collision/landing damage, with complete GGRS replay equality. It does not
require identical jump paths or lap times between rates.

Over the same 35-second solo scenario:

| Tick rate | Below 80% power, before → after | Below 90% power, before → after |
| --- | ---: | ---: |
| 21 Hz | 18.571 s → 0 s | 30.857 s → 10.429 s |
| 120 Hz | 0 s → 0 s | 8.625 s → 4.867 s |

The 21 Hz pack first-gate time also improves from 15.381 to 11.762 seconds;
the 120 Hz pack first-gate time changes from 14.117 to 14.617 seconds. Traffic
outcomes remain coupled and chaotic; neither result justifies tuning a car's
handling or treating a full-pack timing result as a component-level proof.

```sh
cargo test -p nfm-content --test ai_diagnostics report_nimi_contact_recovery -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_nimi_first_flight -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics solo_nimi_earns_power_on_the_first_ramp
```

Qualification: simulation library 423 pass/83 ignored; active AI diagnostic
contracts 4 pass/15 optional reports ignored; focused navigation/replay 3 pass;
full content loading 21 pass/one ignored. The mixed-pack 4/6 budget now passes at
21/120 Hz for seeds 0/1/2; full Stretch and full-car-pool pace also pass. Strict
simulation/content all-target/all-feature Clippy passes. No budgets were relaxed.
This supersedes the retained v25 pack failure above. Physics and wire schema
are unchanged; deterministic AI agreement advances to v26.

## AI v27: checkpoint approach constraints

The optional `report_solo_checkpoint_crossings` runs 32 fresh solo scenarios:
stages 1/3/7/26, Tornado Shark/Nimi/Formula 7/Lead Oxide, and 21/120 Hz. It records
pending-gate plane crossings and authoritative checkpoint progress. Its raw
crossing count is deliberately not a miss count: normal travel elsewhere on the
circuit can cross a gate's infinite plane. `report_stage_seven_first_gate` adds
tick-local tasks and controller memory for short approach investigations.

The first isolated defect was Tornado Shark's Stage 7 opening jump at 21 Hz.
It passed gate 0 around 7.48 seconds at x=-1064, outside the real ±700 cm opening,
without another car touching it. A power maneuver could be admitted because its
landing was safe and inside the broad racing corridor, even though its rollout
passed the required gate uncredited.

A shared forecast passage tracker now uses the production collection predicate
for the actual opening/height, remembering collection even if it happens before
the nominal plane. Passage direction comes from the authored incoming route,
with the gate's thin-axis direction as fallback when that path is unknown. Gates
can be approached along their thin plane; ordinary travel across that source
axis must not be mistaken for passing the gate. Tests cover both orientations,
both travel directions, height misses, early collection, earlier route legs and
an approach parallel to the gate's thin axis.

Ground prediction ranks an uncollected bypass below an approach which remains
before the gate, even if the bypass gives a shorter immediate route distance.
Physical contact/damage safety still takes priority. Braking is considered for
an imminent missed gate, without allowing a distant guidance point to justify
parking. Scoring-flight admission rejects a sampled gate bypass on the final
approach. It does not assume that a car coasting badly after landing could not
subsequently steer back onto the route.

The gate constraint follows the task's objective, not just its transient movement
kind. In particular, power preparation owned by a repair task must not silently
become a different checkpoint-interception task. The existing elevated-repair
and stunt/landing contracts remain qualification for this distinction.

`power_plans_keep_stage_sevens_first_checkpoint_on_the_first_approach` verifies
Tornado Shark, Nimi and Lead Oxide at both rates: six actual approaches with no
car contact, immediate failure for an uncredited pass, and complete GGRS replay
equality on every tick. The reproduced Tornado Shark miss now collects at
7.286 seconds. Current first-gate capture times are:

| Car | 21 Hz | 120 Hz |
| --- | ---: | ---: |
| Tornado Shark | 7.286 s | 7.700 s |
| Nimi | 9.190 s | 12.233 s |
| Lead Oxide | 6.714 s | 6.892 s |

The new first-pass test uses a bounded 35-second observation, separately from
existing lap-pace contracts. An exploratory 12-second bound classified a Nimi
turnaround before the gate as a miss; that was not a valid first-pass metric.
The times above expose that pace loss rather than conceal it. Existing full-race
acceptance budgets are unchanged.

**Still unresolved:** Formula 7's Stage 7 first approach can drift outside the
opening at both rates without contact. A prototype using the existing point
interceptor could correct that crossing but also produced a capsized landing in
another airborne-control fixture. That extension was not retained. It needs a
safe aerial correction plan which qualifies both checkpoint capture and landing,
not a reactive steering patch. The first-pass contract above is intentionally
scoped to the qualified cars, while the discovery report retains Formula 7.
Other stages/gates have not been qualified as universally miss-free.

```sh
cargo test -p nfm-content --test ai_diagnostics report_solo_checkpoint_crossings -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_stage_seven_first_gate -- --ignored --nocapture
cargo test -p nfm-content --test ai_navigation power_plans_keep_stage_sevens_first_checkpoint
```

Qualification: 427 simulation tests pass (83 diagnostics ignored), four active
resource/diagnostic contracts pass (17 optional reports ignored), all four
navigation/replay contracts pass, and content loading reports 21 pass/one ignored.
The existing mixed-pack, full-car-pool and Stretch pace budgets pass unchanged.
Strict simulation/content all-target/all-feature Clippy passes. AI agreement
advances to v27; physics and wire schema are unchanged. These passing suites do
not supersede the explicitly unresolved Formula 7 first-pass case above.

## AI v28: complete maneuver continuations

`power_plans_keep_stage_sevens_first_checkpoint_on_the_first_approach` now
includes Formula 7 alongside Tornado Shark, Nimi and Lead Oxide at 21/120 Hz.
Each solo case must collect the opening gate without an uncredited first pass,
then reach upright settled contact. The real simulation and GGRS replay must
agree at every tick. Formula 7 previously bypassed this gate at both rates;
the checked continuation collects it at 5.810 seconds (21 Hz) and 6.150 seconds
(120 Hz). These are observations, not newly tuned pace thresholds.

The retained contracts distinguish an unknown horizon from a predicted bypass,
and preserve existing roll-navigation, trick-power, repair and racing budgets.
`race_forecasts_share_live_checkpoint_lap_and_award_order` additionally compares
a real airborne approach against the private race-aware forecast, including
checkpoint/lap state, motion and source stunt awards at both rates.
`checked_commands_replay_and_reject_displacement_before_the_next_input` verifies
execution against actual motion, snapshot cloning, command exhaustion and
invalidation by a physical displacement. The integration approach test covers
rollback of complete checked routes.

The mixed-pack recovery fixture no longer assumes its driver is still missing
gate 0 at six seconds: improved navigation now collects it sooner. It retains
real post-contact pack history, then applies an explicit missed-gate displacement
before isolating traffic. Its original eight-second recovery budget and full
rollback checks remain in place.

This closes the reproduced Formula 7 first-gate gap. It does not qualify every
car/gate combination or establish optimal pace. Nimi's slower 120 Hz approach
and mixed-traffic displacement/replanning remain useful targets for further
navigation work and playtesting. Collision-free forecasts cannot certify a
future opponent's actions.

## AI v29: captured landing state and feedback qualification

A physical-state sample in `tests/fixtures/nimi-stage7-landing.toml` records
Nimi at frame 840 of the v28 Stage 7 opening (120 Hz). It includes all drivetrain
channels and chassis pose. `VehicleSample` applies only those facts: the scenario
provides content, AI/integration memory, RNG and clocks. This deliberately isolates
the landing from upstream decision history rather than preserving a complete
race snapshot or depending on today's seven-second trajectory.

`recorded_nimi_landing_rejoins_without_waiting_for_stall_recovery` reproduces the
old optimizer's parking trap with fresh memory: original v28 steering invokes
stall recovery at tick 180. With feasible-feedback arbitration it collects the
gate in 3.408 seconds, without damage or recovery takeover, with exact GGRS
replay at every tick. Its six-second observation window is not an expert pace
threshold. The paired optional report
`report_recorded_nimi_ground_branches` compares the same physical state using
450/1000 ms predictive horizons and ordinary feedback.

A separate flat-ground matrix covers six sideways headings, both equivalent
upright poses and 21/120 Hz, with no recovery takeover and a required gate/replay
check. This is broader qualification, not evidence that every such pose failed
before the fix. The existing turnaround test now uses the real controller's
feedback fallback when predictive search yields no plan, preserving its original
three-second physical-progress requirement.

`hypothetical_feedback_keeps_motion_qualification_without_recursive_search`
reproduces an inflated side-clearance ray which conservatively asks for braking.
With a private motion source, shared feedback qualifies full throttle; an actual
one-second production simulation confirms the clearance, unchanged damage and
matching position at 21/120 Hz. It checks that no nested predictive steering plan
is created. Other cars can advance the shared RNG and change presentation rocking;
this component test compares physical trajectory and clearance, not rendered lean.

The captured stall is resolved, but whole-race optimization remains open. In the
full Stage 7 opening Nimi's first-gate time is still 9.190 seconds at 21 Hz and
now 13.583 seconds at 120 Hz (v28: 12.233). Earlier decisions change that trajectory;
a fixed local-state improvement is not proof of a faster complete race. All eight
retained first-pass cases still require real collection and upright settling.

The clearance cache has separate exactness/work tests: successive forecasts are
compared with fresh production forecasts while their targets move, and changed
controls, displacement and RNG rebuild the proof. At 120 Hz, 60 successive
one-second queries use 179 physics steps instead of 7,200, preserving the full
horizon. A failed-prefix test retains the same future collision without repeating
its simulation. The ramp/solid-wall qualification matrix runs cached and uncached
queries, retaining its original physical expectations. These are deterministic
work/behavior contracts, not wall-time assertions or a frame-rate guarantee.

## AI v30: clearance forecasts traverse the path

The remaining Stage 7 opening stall was a forecast error, not insufficient power
or a need for a longer search. At a recorded slow point, a one-second query
steered through its nearby target, turned back toward it and predicted damage
against the opposite rail. That made obstacle feedback repeatedly brake a clear
approach. A local path point must advance onto its supplied outgoing leg instead
of becoming a permanent point destination.

`forecast_continues_past_a_path_corner_instead_of_inventing_a_u_turn` reproduces
the issue between two ordinary collision rails at 21/120 Hz. Fixed-point
feedback predicts a collision; path feedback advances down the corridor without
contact or damage. Successive cached queries match fresh queries exactly before
and after crossing the corner. Removing the outgoing leg also checks cache
invalidation when the initial input agrees but later steering changes.

The existing eight Stage 7 first-pass cases now additionally require no stall
recovery before collecting the gate. Their collection, upright settling and
per-tick rollback checks remain intact. Nimi's first gate improves from v29's
9.190/13.583 seconds at 21/120 Hz to 7.048/8.408 seconds. The separately captured
v28 landing state rejoins in 2.742 seconds (v29: 3.408). These are observations,
not new timing thresholds or proof of optimal whole-race pace. Other trajectories
also change; broader real-race and resource contracts retain their original
budgets. No car/stage exception, new tuning value or vehicle physics changed.

## AI v31: pinched pillar approaches and survival arbitration

NFM 2 campaign stage 7 is content track 17, The Garden of the King. Ordinary solo
Lead Oxide laps did not reproduce a permanent trap, so the investigation used
displaced/stationary approaches near both obstacle straights. One reproduced
approach starts at source `(-9700, 37139)`, heading 60 degrees toward gate 1.
Preferred inflated post volumes overlap even though the actual footprint fits.
Zero-distance momentum braking against that extra space prevents steering out.

`a_pinched_start_can_use_physical_clearance_when_preferred_space_has_no_exit`
isolates the geometry on a small two-pillar custom track at 21/120 Hz. Preferred
space has no exit; the footprint route exists and a second of real driving clears
it without wall contact or damage. `lead_oxide_leaves_displaced_pillar_approaches_without_damage`
checks six real-track 120 Hz starting poses, clearing the nearby section within
eight seconds with zero damage and exact per-tick rollback. Several formerly
stalled poses still need a reverse recovery; this is escape qualification, not
expert line-following.

The optional `report_lead_oxide_pillars` traces solo laps at 21/120 Hz.
`report_lead_oxide_pillar_approaches` covers 60 near-obstacle states at 120 Hz:
two sections, five offsets, two incoming speeds and three headings. Eight failed
to clear the local section within eight seconds before the changes; three fail
afterward. Six formerly failing states improve, and one previously passing
high-speed angled approach regresses. The remaining cases include a stationary
angled approach and two fast displaced approaches. These bounded reports expose
remaining weaknesses without relaxing the six retained regression cases.

`an_engaged_attacker_preserves_itself_during_repair_search_and_cooldown`
first engages a healthy aggressor, hunter or ambusher. It retains that AI memory,
injects 70% damage and exercises either an unreachable ring or an expired repair
attempt's retry cooldown at 21/120 Hz. Both previously allowed another attack.
The test requires a pending repair request, continued navigation, no combat or
ambush movement, exact rollback, and resumed attacking after healing. A separate
goal-order test preserves explicitly higher-priority combat and opportunistic
repair semantics. The fix uses existing repair thresholds and goals.

`alternating_direct_and_detour_queries_keep_independent_proofs` checks exact
cached/fresh endpoints and deterministic work counts for alternating requests.
Each one-second 120 Hz trace simulates its 120 steps once across three repeated
queries, retaining its full horizon. Detour qualification is skipped when no
braking limit is proposed, since its outcome cannot change the control then.

## AI v32: departure from already-violated preferred space

Extended the stationary remaining Garden case beyond the eight-second report
window: it eventually escaped in roughly nine seconds, rather than remaining
permanently trapped. Controller ablations separated this slow navigation from
collision damage. The trace exposed two structural problems: rebuilding a route
to the same corner repeatedly invalidated its short predictive-control phase,
and overlapping preferred-space envelopes kept restricting a physically usable
departure.

Control identity now follows the first detour corner. Static wall occupancy
selects physical clearance when the car already lacks the preferred planning
space; preferred spacing resumes outside that same envelope. Both changes use
existing geometry/timing rather than car-specific coefficients, a new timer or
track exceptions. Physics is unchanged.

The original 60-state near-pillar report now clears all cases within its unchanged
eight-second window (v31: three failed). This does not assert damage-free passage
from every fast displaced pose. The active real-track regression adds the slow
stationary case to its six existing poses: seven 120 Hz escapes require zero
damage and exact per-tick rollback. The formerly slow case clears in roughly two
seconds without reverse recovery.

Component contracts distinguish static occupancy from a directed ray, check
height and physical/preferred margins, and keep a moving origin from changing
detour identity while detecting an actual corner transition. The waypoint-capture
test now aims diagonally through a blocker, requiring a real corner. It still
reserves the selected physical/preferred clearance plus capture tolerance; a
straight physically clear gap does not require an artificial detour.


## AI v33: maintain power on the racing line

The full airborne stunt controller already aimed for 98 power, but ground
launch selection waited for a deficit below 85. Advanced combat/ambush priorities
also took precedence over power gathering. On-route ramps now use the existing
stunt power target; intentional detours keep the existing lower threshold and
strategic investment check. The geometric distinction uses footprint-inset ramp
lane bounds at the projected route's entry and exit, rather than a new lateral
allowance. Repair remains first in advanced presets, followed by feasible power
opportunities, then attacks. Custom goal ordering remains configurable.

New active scenarios run at 21/120 Hz. Starting grounded at 90 power, the racer
must choose the natural jump before dropping below 85, earn full power and
protection from real landing awards, and match rollback every tick. Separate
checks distinguish an off-line ramp at 90 versus 40 power, and confirm aggressors,
hunters and ambushers replenish before attacking but still engage when protected.
Existing resource fixtures retain their original checkpoint geometry. The custom
priority test locates combat by goal type instead of assuming a preset index.

The optional `report_power_maintenance` runs 45 seconds of solo advanced racing
on stages 1 and 17 at 120 Hz. Threshold fractions are relative to maximum power
98. These are observations, not required pace/power targets:

| Stage / car | Mean power before → after | Time below 90% before → after | Checkpoints before → after | Damage before → after |
|---|---|---|---|---|
| 1 / Tornado Shark | 92.19 → 91.61 | 29.7% → 29.6% | 4 → 4 | 0 → 0 |
| 1 / Lead Oxide | 83.64 → 94.82 | 67.4% → 15.5% | 4 → 5 | 81 → 0 |
| 17 / Tornado Shark | 92.79 → 89.32 | 23.2% → 43.1% | 5 → 5 | 193 → 114 |
| 17 / Lead Oxide | 85.48 → 90.83 | 52.7% → 35.7% | 5 → 6 | 1391 → 0 |

Lead Oxide improves in both samples; Tornado Shark remains mixed. Different
launch choices also alter subsequent navigation. This qualifies the decision
contract and exposes remaining skill gaps; it does not establish optimal stunt
frequency, pack behavior or full-race performance. The change adds no physics
rules, free resources or asynchronous AI scheduling.


## Exact duplicate forecast elimination

`duplicate_short_pulses_do_not_change_the_solver_selected_control` compares the
actual production solver scores/winner from all generated ground plans against
the stable distinct list at 21/120 Hz, left/neutral/right steering and short/normal
search periods. It counts rollout invocations: coincident one-tick pulses reduce
16 evaluations to 12, and two-tick phases reduce 16 to 14. No timing threshold or
approximate state match is used. Candidate ordering and first-occurrence ties are
preserved; plans with different fields are not merged.

`repeated_stunt_choices_keep_actual_motion_awards_and_rollback_identical` runs a
full approach, flight and full-power award from 90 power at 21/120 Hz. Repeated
repertoire entries preserve exact body, dynamics, integration, progress, RNG and
race rules, and
the repeated-profile run matches its own complete GGRS replay every tick. Profile
configuration itself differs, so whole snapshots between the two profiles are
not asserted equal. Existing checkpoint/landing-safety and real-track cases
remain required. No physics or AI agreement revision accompanies duplicate removal.


## AI v34: scoring the available jump, not demanding power without one

The Stage 17 Tornado Shark trace exposed an under-rewarded second-lap jump:
78.17 power became 93.11 after one roll. A captured physical takeoff is checked in
as `tornado-stage17-takeoff.toml` (v33 commit 0d687e1, frame 4845, 120 Hz).
The test supplies fresh AI/integration/RNG and lap 1/gate 0; it is an isolated
capability scenario, not a complete saved-race replay. The old default repertoire
reproduces the partial award. Front/back tabletop choices restore 98 and protection
with the existing coupled landing and checkpoint checks.

Advanced racers/attackers now include pitch tabletops; focused racers include
them after their existing ordered choices. No clock, damage allowance, landing
margin, physics reward or actuator strength changes. Navigation priority is
unchanged: removing its early preference did not improve the captured case.
Lateral tabletops are still custom-profile options. Their shorter estimated time
advances ground ramp admission in a Stage 7 Nimi case, producing a poorly aligned
launch and a missed first checkpoint. The original first-pass regression is
retained unchanged; it passes with the pitch-tabletop expansion.

`tornado_replenishes_a_recorded_partial_reward_jump_and_keeps_the_checkpoint`
uses that physical takeoff at 21/120 Hz. It requires an upright full-power award
with protection, the next checkpoint, the unchanged 2% damage limit, and exact
per-tick GGRS replay. `low_power_without_a_jump_keeps_racing_without_free_power`
checks that a 40-power car keeps making progress on a ramp-free track at both
rates, without inventing an award or stalling on a resource objective.

`report_tornado_jump_rewards` emits takeoff/settled-award boundaries, height,
rotation and stunt-controller time. Its nearby on-leg launch count is geometric
only: it does not certify maneuver feasibility or a safe run-up. Tiny hops and
jump-free stretches are not under-tricking failures. Judge actual landing rewards
against the safe options for that jump, rather than imposing an average-power
threshold across the whole track. `report_recorded_tornado_stunt_options` compares
ordinary repertoires at the fixed captured state.

Two older tests needed their assumptions made explicit. Full-power maintenance
now checks the actual protection renewal, not an arbitrary >135-degree rotation:
a smaller pitch movement can earn a valid source award. The separate lift-assisted
full-turn test retains its original three full-turn choices, since adding tabletop
choices changes the neutral-airtime budget it was designed to isolate. Existing
landing, rollback and reward bounds remain in place. Duplicate-repertoire testing
uses four choices repeated twice to stay within the public eight-entry limit.


The unchanged 45-second solo measurement at 120 Hz remains mixed in aggregate:

| Stage / car | Mean power v33 → v34 | Time below 90% v33 → v34 | Checkpoints v33 → v34 | Damage v33 → v34 |
|---|---|---|---|---|
| 1 / Tornado Shark | 91.61 → 92.71 | 29.6% → 21.7% | 4 → 5 | 0 → 0 |
| 1 / Lead Oxide | 94.82 → 94.82 | 15.5% → 15.5% | 5 → 5 | 0 → 0 |
| 17 / Tornado Shark | 89.32 → 88.98 | 43.1% → 38.7% | 5 → 4 | 114 → 0 |
| 17 / Lead Oxide | 90.83 → 94.88 | 35.7% → 17.5% | 6 → 6 | 1391 → 77 |

The fixed-jump capability is demonstrated, not optimal whole-race strategy.
Award timing, jump availability and changed trajectories affect whole-track means;
track-average power is not a pass target. Broader lap/pack tests retain their
existing budgets. Extra maneuver trials increase the bounded search repertoire;
these concurrently run diagnostics are not a controlled performance comparison.


The 60-second flight trace still includes partial awards: approximately 70 → 85
at 21 Hz and 68 → 83 at 120 Hz. Forking those takeoff states with pitch-tabletop-only
choices yielded less power and more damage, not a demonstrated safe full-power
alternative. These are remaining sequencing/admission investigation cases, not
justification for relaxing safety or demanding 98 after every hop. The recorded
78 → 93 case is different: its safe pitch-tabletop alternative is reproduced by
the active fixture contract.

Qualification: 412 simulation unit and 31 integration tests, 25 configuration
tests, five content resource/traffic/captured-jump contracts, seven navigation/replay
cases and 21 loading/real-race contracts pass. Optional diagnostics/rendering
reports remain opt-in. The unchanged race suite includes the 108-opponent Stage 1
pace evaluation. Strict all-target/all-feature simulation/content/config Clippy,
formatting and whitespace checks pass. These checks do not establish optimal
race tactics or a graphical frame-time guarantee.


## AI v35: full power means the protection countdown

The successful landing contracts require both 98 power and positive protection
(`xtpower`). Java starts/renews that clock only when the award exceeds the cap;
merely reaching 98 does not guarantee it. Ground on-route jump selection now
shares the airborne `needs_power` predicate, including missing/expiring protection.
Its deliberate-detour policy remains separate: zero reserve alone need not justify
leaving the route. The advanced attacker decision contract explicitly covers a full
bar with zero, expiring and healthy protection at 21/120 Hz. A healthy countdown
still permits attacking. No physics, clock duration or prediction score changes.


## AI v36: remaining partial-reward takeoffs

Two further Stage 17 Tornado takeoffs are recorded in
`tornado-stage17-partial-{21,120}.toml`. Provenance is v35 (`718781d`), physical
frames 463 and 5017. These fixtures preserve body/dynamics, not a complete race:
tests supply fresh AI, integration clocks and RNG, plus the recorded checkpoint
leg (21 Hz: lap 0/gate 2; 120 Hz: lap 1/gate 0). Each compares policies from the
same physical state. These are capability contracts, not exact replays of the
race that discovered them.

The prior repertoire/250 ms policy settles at roughly 85 power at 21 Hz and 81
at 120 Hz. Increasing the maneuver count or commitment ceiling alone does not
fix them. The new planner searches longer preparation holds within its existing
commitment budget and allows lateral tabletops. Reward-based racing/power search
no longer automatically accepts a navigation roll before comparing other safe
awards. Ordered/cycling preferences and explicit repair/combat navigation remain.
No source physics, rewards, safety allowance or new configuration is involved.

Controlled ablations retain the other changes: restoring the short-only holds
leaves the 21 Hz fixture at 88.06 without protection; restoring navigation's old
early priority leaves the 120 Hz fixture at 94.93 without protection. Combined,
both reach 98 with protection 100 and keep their next checkpoint. The isolated
21 Hz case takes 103 additional damage; the 120 Hz case takes zero. Both remain
inside the unchanged 2% damage ceiling. Success requires the actual first settled
award, an upright landing and checkpoint progress, with exact per-tick GGRS replay.
The earlier captured takeoff remains an independent active contract.

Enabling lateral tabletops also exposed the earlier Nimi run-up problem. A
separate Stage 7 first-gate regression covers the full eight-maneuver repertoire
at 21/120 Hz: it must collect the gate without crossing its plane outside the
opening. Preserving an already suitable authored racing path fixes this even
with the previous airborne planner. A bare checkpoint target still uses explicit
alignment; the existing isolated power/repair run-up contracts are preserved.
Geometry tests cover lane edges, incomplete paths, reverse approaches, rotated
ramps and passing the crest.

`report_partial_jump_limits` remains an optional same-state repertoire diagnostic.
The finite search grows from four preparation options per maneuver to at most
thirteen for the advanced 2200 ms budget. Longer trials stop when that maneuver
meets its resource target; safety checks reject failed trials early. This work
does not demonstrate a frame-time improvement, optimal race strategy, or that
every jump can restore full power. Jump-free road still has no power target.

Two older assertions now follow their actual contracts rather than a particular
movement style: emergency repair admission checks the Repair objective (which can
own a power-building racing flight), and the low-power forecast comparison checks
its real landing power advantage and upright landing rather than demanding 270°
of rotation. A longer preparation can itself earn a 40-point tabletop reward.
The closed-loop repair completion and checkpoint/damage budgets are unchanged.

Validation: 414 simulation unit + 31 integration tests, 25 configuration tests,
seven active AI diagnostic contracts, seven navigation/replay cases and 21
loading/real-race contracts pass. This includes the unchanged mixed-pack and
108-opponent pace budgets. Strict all-target/all-feature simulation/content/config
Clippy, rustfmt and diff whitespace checks pass. Optional reports remain opt-in.


## AI v37: execution and adaptive racing threats

`power::execution::checked_partial_jumps_execute_the_forecast_until_the_actual_award`
checks both native 21/120 Hz takeoffs against their retained command sequences:
every pose, power, countdown and damage sample must match the production motion
forecast, and every tick must match GGRS replay. The inactive human is above the
track to avoid unrelated contact/RNG activity. Keeping it on the ground can consume
shared random draws and change the later stochastic damage outcome even without
car-to-car contact; that is a forecast limitation, not evidence of different
controller inputs. The displacement contract separately perturbs an active plan
and verifies replay after invalidation. The existing command-precondition unit
test rejects a displaced command before consuming it.

Run the optional real-race trace with:

```sh
cargo test -p nfm-content --test ai_diagnostics report_checked_flight_execution -- --ignored --nocapture
```

It reports substantial flights (over 300 cm), actual power/countdown after awards,
checked-plan availability, first forecast deviations, whether the same plan was
consumed or replaced, and time unprotected after a partial award. The damage
counter identifies deviations coinciding with new damage; it does not attribute
every deviation to a collision. A flight with no checked sequence may use feedback
control or need no power trick. Time on road without a jump is not a failure.
The wall-clock mean/worst tick cost excludes the diagnostic's own forward replay,
but concurrent tests/builds and the host CPU make it unsuitable as a game FPS
benchmark. Search remains bounded by simulation/configuration, not elapsed CPU time.

The tactical contracts cover a normal on-line attack, rejection of off-line and
behind targets, switching to pursuit when only an ahead rival survives, abandoning
a pursuit after passing that rival, leader preference over a closer trailing
threat, and exact 21/120 Hz rollback. The same ordinary goal/controller memory is
retained across those decisions. Content tests preserve authored hunter/ambusher
slots and verify the shared default racer majority; menu tests retain compatible
car weighting and stable finalized assignments. Direct race files with explicit
profiles retain those profiles.

The behavior fingerprint is v37 and the network protocol is 136 because the new
`race_threat` target is shared configuration. No old protocol compatibility is
added. The movement model and physics options are unchanged.


A fixed-seed, 60-second Stage 17 Tornado comparison (isolated driver, actual solver)
observed the following whole-run outcomes. Different choices change subsequent
trajectories and jump counts, so the rows are not matched individual flights:

| Policy | 21 Hz substantial flights / partial awards | 120 Hz substantial flights / partial awards |
| --- | --- | --- |
| Previous feedback fallback | 5 / 0 | 6 / 2 |
| Retain checked landing prefixes | 6 / 0 | 7 / 1 |
| Also stop at a damage-free resource goal | 5 / 0 | 7 / 0 |

The final trace spent zero time unprotected after a partial award in either run;
the previous 120 Hz trace spent 10.45 seconds. This does not qualify other seeds,
cars, traffic or stages. Interrupted sequences and deviations still occur in the
live shared world; the isolated contracts demonstrate exact execution when those
external effects are removed. Slow individual planning ticks remain in the
wall-clock report, even after goal-satisfied stopping. Reusing common preparation
forecasts is a remaining optimization candidate; no FPS guarantee is made.


`report_racing_threat_pack` compares the same Stage 1 seed/grid/car slots over
30 seconds at 120 Hz, with the same four racing/two attacking roles. Its baseline
uses the previous unrestricted aggression/resource settings; the alternative uses
race-threat admission and the new health/power requirements. Attacking intent
falls from 14.03/12.45 seconds to 1.87/3.62 seconds for the two attackers. Total
pack damage falls from 10587 to 5306, but lap finishers fall from six to five.
These are paired whole-run observations, not universal performance claims.

The new Canyenaro sample ends fully powered and undamaged, in Race/Driving,
awaiting gate 1 at physical x=-6694, z=-6986 with speed 85.4. It spent only 1.87
seconds attacking. This identifies a follow-up checkpoint-approach/recovery case;
it does not establish that less aggression always improves pace, nor whether
traffic initially displaced that car. Keep the strategic policy justified by its
decision contracts and investigate this movement case separately rather than tune
attack thresholds to force one pack outcome. The report includes final positions,
controllers and goals for reproducing that investigation.

Validation: 417 simulation unit + 31 integration, 25 configuration, 17 content
unit, nine active AI diagnostic, seven navigation/replay, 21 loading/real-race,
three menu opponent-selection and 86 networking tests pass. The real-race suite
keeps its mixed-pack and 108-opponent pace budgets unchanged. Strict all-target/
all-feature Clippy for simulation/content/config/game/network, rustfmt and diff
whitespace checks pass. Optional execution/pack reports are observational; no
universal pace, tactical-optimality or frame-time guarantee is asserted.


## AI v38: reverse landing steering and search-work reuse

The Stage 1 Canyenaro sample is a legitimate backwards touchdown: both raw roll
and pitch are 180° (wheels down), and the projected driving speed is negative.
The AI observed that heading correctly but its ordinary steering correction still
assumed forward motion. The source solver reverses yaw response when speed is
negative, so feedback could steer away from the requested heading while throttle
was braking. The short real-solver reproduction increases error from 16° to 39°
before the fix. Afterward it reduces heading error for both turn directions,
both equivalent upright poses and 21/120 Hz. This is an AI input defect; physics
and its bug-fix/scaling options are unchanged.

`canyenaro-stage1-reverse-landing.toml` records physical pose/dynamics from
06443c4 frame 2966 (120 Hz), with lap 0/gate 1 supplied by the scenario. It uses
fresh AI, integration and RNG, and moves other cars away. It is a short capability
scenario, not a complete replay of the original pack. Its actual gate-collection
times are:

| Controller | 21 Hz | 120 Hz |
| --- | ---: | ---: |
| Previous forward-only correction | 5.952 s | 5.842 s |
| Reverse-aware correction | 4.762 s | 4.917 s |

The active contract requires collection within its eight-second budget and exact
per-tick GGRS replay. The optional `report_final_gate_approach` reproduces the
original mixed-role seed and a preserved-state isolated continuation. The new
whole-pack run completes Canyenaro's first lap at 28.975 s; the previous trace
still had it awaiting the final gate after 31 s. Changes elsewhere in the pack can
also change traffic, so the short component/fixture tests isolate the mechanism.

Preparation-cache tests compare independent and reused rollouts across all seven
advanced maneuvers, 21/120 Hz, and nearby/far checkpoint planes. They compare full
prepared body/dynamics/integration/RNG, progress, commands, controller state and
subsequent gate decisions. They exercise successful and rejected preparations and
check that score rejection does not poison a valid shared prefix. The matrix
avoids 5,040 repeated preparation steps, in addition to failed-prefix reuse.

A before/after 60-second Stage 17 source comparison retains identical full-state
sequence hashes at both rates (21: ae72a3a30f9be62a; 120: 0b84f2e908a70e49),
not just matching final awards. The optional execution report hashes every
snapshot digest using `DefaultHasher`; this is a same-toolchain diagnostic,
not a network hash or a cross-version/platform golden fixture.

One same-host timing sample, excluding diagnostic forward replay/hash work:

| Search implementation | 21 Hz mean tick | 120 Hz mean tick |
| --- | ---: | ---: |
| Independent preparations / late score rejection | 0.867 ms | 2.635 ms |
| Shared preparations | 0.730 ms | 2.606 ms |
| Shared preparations / early score rejection | 0.700 ms | 2.517 ms |

That is roughly 19% and 4% respectively in this workload. Costly individual
searches remain (about 247 ms for the worst 120 Hz tick in that sample), and
concurrent builds/tests change wall-clock results substantially. These changes
remove repeated or already-uncompetitive work; they do not establish a stable
120 FPS budget or justify weakening forecast checks. No time cutoff, new setting
or background-worker scheduling policy is introduced. AI agreement advances to
v38 for the steering behavior; wire protocol remains 136.

Validation: 419 simulation unit + 31 integration, 25 configuration, 17 content
unit, ten active AI diagnostic, seven navigation/replay and 21 loading/real-race
tests pass. Mixed-pack and 108-opponent pace budgets remain unchanged. The local
UDP mesh/relay replay smoke test passes. Strict all-target/all-feature Clippy for
simulation/content/config/game, rustfmt and diff whitespace checks pass. The
cache comparison also checks complete state-sequence hashes at both rates.


### Single-pass route proposals and validation

Route prediction uses cheap control proposals, followed by one actual physics
step for each proposed input. It does not run an obstacle-clearance physics
forecast inside every predicted route tick. Proposals reuse the existing car
steering, corner, slip and traffic feedback rather than inventing an approximate
second vehicle model. They observe the predicted pose as it evolves: this is a
closed-loop control policy, not a claim that a whole input sequence can be known
without predicting the car's response.

The first proposal follows the navigation goal directly. If it encounters unsafe
motion or bypasses the required gate, a second proposal uses the geometric
obstacle detour planner. That planner uses geometry, stopping-distance and
momentum estimates without nested physics. Each proposal advances the real
solver at most once per horizon tick. A failed detour cannot turn a failed
validation into an accepted command sequence. Horizon exhaustion remains
inconclusive, and retains the previous behavior. The checkpoint passage, real
wall-contact, destruction, damage, upright landing and award checks are unchanged.
Live driving still physically qualifies conservative obstacle probes; only the
already-simulated route has this different responsibility. The obsolete
candidate-local rolling clearance cache and its implementation-only tests are
removed. Airborne pulse and scoring-maneuver searches remain bounded by their
existing configured repertoire and tick horizon.

Run `cargo test -p nfm-content --test ai_diagnostics report_worst_flight_search -- --ignored --nocapture`
for the optional 60-second Stage 17 isolated advanced Tornado Shark profile at
21/120 Hz, seed zero, fifteen laps, inactive human grid x=100000. The report
selects the slowest tick overall and the slowest tick ending without an active
checked flight plan. The latter does not itself mean a search failed: inspect
the root `kind`, `accepted` and `reason` fields. Each capture replays the complete
pre-tick snapshot with tracing, comparing its complete state to the untraced
result. Logs stay in temporary files whose paths are printed.

The original capture used 120 Hz frames 2716, 2752 and 6115 from that recipe.
The active `an_unfinished_airborne_route_retains_full_validation_without_nested_physics`
test now uses a controlled straight airborne approach: subsequent cadence changes
legitimately move or remove natural search admissions. It checks that navigation
still validates all 648 route ticks, does not nest clearance physics and replays
exactly. Before the refactor, frames 2716/2752 added 14,882 nested clearance steps;
frame 6115 added 7,359. The respective totals drop from 15,530/8,007 solver steps
to 648, about 96%/92% fewer for these particular route validations. This is a
work-count comparison, not a rendering frame-rate or universal CPU speedup claim.

One subsequent uncontended execution-report sample measures mean/worst tick cost
at 0.681/80.265 ms (21 Hz) and 2.270/130.984 ms (120 Hz). The earlier implementation
sample was 0.700/78.247 ms and 2.517/246.872 ms respectively. These are separate
same-host observations, not a stable timing guarantee: the worst 120 Hz tick is
now a scoring search, and those still cause substantial spikes.

The complete 60-second state-sequence hashes remain ae72a3a30f9be62a (21 Hz) and
0b84f2e908a70e49 (120 Hz) on the comparison toolchain. Other candidate decisions
can change: the AI agreement advances to v39, while wire protocol remains 136.
The synthetic route test accepts and exactly replays an open airborne approach
through its required checkpoint and settled touchdown, and rejects an impassable
wall at both rates. Side-ray tests distinguish a safe direct proposal from a
conservative detour and retain live driving's physical qualification. Existing
pillar, checkpoint-post, Stretch-wall, displaced-landing, power-award and rollback
contracts retain their original expectations.

Trace target `nfm_sim::ai::search` is disabled at ordinary log levels. Preparation,
maneuver, landing validation, continuation, navigation baseline, ground feedback
and clearance spans report actual forecast-step work. Timings are inclusive;
do not add nested times to their parents. Clock measurements never enter a
simulation decision or rollback state. Remaining expensive scoring searches are
not removed by this change. No physics, time cutoff or async worker is added.


### Whole-search cadence

Routine checks use a deterministic phase derived from the immutable bot roster,
check type and configured interval. Humans are excluded; eliminated bots keep
their reserved slots so a wasted car cannot reschedule all surviving drivers.
The first bot retains its previous driving phase. For six bots, three check types
and an 18-tick interval, the phase arithmetic fills all 18 ticks rather than
clustering the six driving checks at the start. Different configured intervals,
readiness and urgent events mean this is not a hard cap on work per tick.

Scoring admission on a new takeoff remains immediate. Unsuccessful scoring retries
retain the landing-margin cooldown and additionally wait for their power phase;
subsequent airborne navigation checks align to their navigation phase. A completed
power search prevents an independent navigation search on the same driver/tick,
including when no scoring plan was accepted. Cheap attitude/landing feedback
still runs. Searches remain complete synchronous operations on one snapshot.

A moving pursuit point on the same anchored segment is not an invalidation: keep
executing the already checked steering sequence until routine replanning. Actual
segment changes, obstacle detour transitions and literal resource run-up changes
still replan immediately. Detour identity takes precedence over an advisory race
approach; the advisory anchor must not hide a physical obstacle waypoint. An
interrupted command sequence is discarded instead of continuing stale steering.

Pure scheduling tests cover balanced phases across short/long intervals and large
rosters, humans and eliminations. The steering component compares advisory,
segment and resource changes at 21/120 Hz. Existing pillar and Stage 7 first-pass
contracts caught overly broad deferral; their original expectations are retained.
The real-race `whole_search_checks_do_not_stack_and_route_validation_does_not_nest_physics`
test observes actual admissions instead of requiring obsolete fixed search frames.
Use trace target `nfm_sim::ai::checks` to inspect check kind, player and simulation
tick. It is disabled by default and has no influence on decisions. No new runtime
settings or rollback job state are introduced. AI agreement is v40; protocol 136.
Individual search cost still needs separate qualification: staggering routine work
does not make a slow single search fit within a frame.


Cadence qualification uses the same Stage 17 scenario, but deliberately changes
input timing and trajectories. Compare rollback within the new version; the old
state-sequence hash is not an equality requirement across AI revisions. The
execution report now records 3d674b055f31ca4e (21 Hz) and acb28b06b7e510c2 (120 Hz).
The 21 Hz sample has six substantial awards (one partial) and 0.38 seconds without
protection after the partial award; 120 Hz has seven substantial awards, none
partial. Navigation, repair, power, collision and whole-pack pace contracts retain
their original limits.

One uncontended mean/worst sample is 0.725/115.507 ms at 21 Hz and 0.509/365.268 ms
at 120 Hz, versus the prior 0.681/80.265 and 2.270/130.984 ms. The better 120 Hz
average does not imply an acceptable maximum. A second capture reproduces the
large 120 Hz tick at frame 2980, before digest d5031e77960bb152: 63 maneuver trials
advance 22,756 steps, 12 preparations advance 1,059, and two continuations add
167. The roughly 350 ms search accepts a partial reward without meeting the power
goal. At 21 Hz, frame 1162 (675852d620166df6) instead rejects a 5,980-step search.
These are concrete next cases for improving candidate selection and avoiding
unnecessary exhaustive comparison, not evidence that searches must be split
across ticks. Routine scheduling is improved; the worst-case hitch remains open.


### Separate navigation admission from power optimization

The v40 expensive frame-2980 scene was a navigation request: the car already had
98 power and 84 authored updates of protection (about four seconds), above its
two-second replenishment threshold. The admission function was misleadingly
traced as `power` regardless of its actual purpose. It tried the suggested roll,
then explored unrelated scoring styles and all preparation holds to improve the
future resource score, even after a safe steering correction existed.

Navigation-only admission now considers only its suggested maneuver, trying
preparations in their existing order until the first safe route is found.
Resource deficits and explicit `Power` tasks keep their scoring search. All real
landing, damage, corridor, gate and continuation checks remain unchanged. This is
a purpose correction, not a trial budget, a new prediction model or a physics
change. Traces now use kind `maneuver` and a separate `purpose` (`power` or
`navigation`); the scheduling check is named `maneuver` as well. The phase and
cooldown arithmetic is unchanged. AI agreement advances to v41; protocol 136.

`tornado-stage17-expensive-120.toml` records the physical car state from commit
441632d, frame 2980. Like other vehicle samples, it supplies fresh AI, integration
clocks and RNG rather than serializing an entire historical race. The inactive
human is isolated from ground RNG draws. `report_expensive_stunt_scene` compares
this controlled scene; `protected_navigation_stops_after_its_first_safe_maneuver_and_replays`
checks that one safe steering maneuver needs one maneuver proof, then executes
its checked inputs through the actual simulation and exact GGRS replay, landing
upright with 98 power, remaining protection and no additional damage.

In the controlled comparison, work falls from 63 maneuver trials (22,756 steps),
twelve preparation prefixes (1,059) and two continuations (167), to one maneuver
(542) and one continuation (106): 23,982 to 648 steps. One same-host timing sample
falls from about 359 to 11 ms. This fixes the captured unnecessary work; it does
not establish a per-frame budget for every search.

A fresh 60-second execution report records 0.746/120.588 ms mean/worst at 21 Hz
and 0.440/389.745 ms at 120 Hz. The 21 Hz sequence remains 3d674b055f31ca4e; the
changed 120 Hz sequence is 06e55320366ae077. The 120 Hz run has six substantial
awards, one partial, and 5.81 seconds without protection after that award. These
whole-race observations use different resulting inputs, not a fixed-outcome
optimization target; original navigation and pace contracts still pass.

The next worst case is genuinely for power: Stage 17 / 120 Hz frame 5726, before
digest aab5a1d96fd97cde, 84 maneuver trials, twelve preparation prefixes and sixteen
continuations (15,768 + 1,270 + 3,400 solver steps). It accepts a partial reward
without meeting the resource target. A separate navigation-pulse search at frame
4846 tests 146 routes (8,401 steps). Both remain open; removing the purpose bug
has not solved the general worst-case hitch problem. The optional worst-search
report captures them for further candidate-selection investigation.


## AI v42: default feedback instead of full-flight searches

The protected-navigation capture (`tornado-stage17-expensive-120.toml`) and the
new genuine low-power capture (`tornado-stage17-resource-120.toml`, source
`ba77fca`, frame 5726) keep physical state and provenance. Both scenarios start
with fresh AI, clocks and RNG; their results are controlled comparisons, not an
exact resumption of the original whole-race history.

Default advanced drivers now use the one-axis actuator estimate, ballistic lift
window and actual pending stunt award. They prefer complete maneuvers. A partial
rotation is a fallback only when no complete maneuver fits and its estimated
reward meets the configured resource target. Pending reward can stop further
tricks but cannot satisfy a power prerequisite before landing. Opposite loops
must not cancel an already earned award. Lift remains balanced during a roll;
pitch correction resumes during landing. Small banking corrections handle an
advisory landing-line error without requiring an entire opposite roll.

`default_flight_decisions_replay_without_full_vehicle_searches` checks both
captures: no full-flight/route search at the decision, exact GGRS replay through
landing, an actual award, upright landing and unchanged damage. The protected
case retains full power and protection. The low-power case still gives a partial
award; removing expensive computation does not establish optimal stunt choice.
Existing full-power, short-jump, repair, checkpoint and pack-pace requirements
remain active with the default profile. Explicit checked-command/search tests
use `oracle_profile()`, enabling `predict_maneuvers` deliberately.

To compare the same captured decisions, run:

```sh
cargo test -p nfm-content --test ai_diagnostics report_heuristic_decision_cost -- --ignored --nocapture --test-threads=1
```

The report times five fresh-state decisions per mode and then reports the first
actual settled landing (tick, power, protection, added damage, capsized, next
gate). Timing excludes restoring the capture and loading content. It includes
the actual simulation tick and rollback adapter. Timings are observations on the
current machine, never assertions or AI decision budgets. Avoid concurrent tests
when recording them. The full-physics reference remains opt-in; default ground
steering and blocked-route feasibility still use production forecasts.

The first lightweight implementation let a partial scoring threshold outbid a
complete return. That regressed the existing Stage 1 pack test at 21 Hz, seed 1
(three instead of four lap finishers within 35 seconds). Preferring complete
maneuvers and requiring a worthwhile resource outcome before risking a partial
fallback restores the existing threshold, without changing the test's bound.


An isolated optimized-test-profile run in the cloud workspace measured:

| Captured 120 Hz decision | Default median | Reference median | Default first-landing power / added damage |
| --- | ---: | ---: | ---: |
| Protected navigation | 0.0574 ms | 8.4353 ms | 98 / 0 |
| Low-power scoring | 0.0551 ms | 369.4063 ms | 83.67 / 0 |

The first cold default samples were 2.16 and 1.94 ms; the medians include five
samples. The low-power capture starts at 53.67; reference mode lands at 94.31.
Both modes land upright, but neither reaches full power in that capture. This
is a documented selection opportunity, not a claim of equivalent trick quality.

Validation: 421 simulation unit tests, 31 simulation integration tests, 14 AI
diagnostics, seven AI navigation tests and 21 content/loading tests pass. Strict
Clippy passes for the affected crates, and game/server applications compile.
Physics movement is unchanged; source award arithmetic was extracted intact
into the read-only `StuntProgress` calculation used by both AI and physics.


The 60-second Stage 17 sweep still finds separate expensive ticks: roughly
10 ms at 21 Hz and 8 ms at 120 Hz in a subsequent isolated run. Repeating the
same saved states five times confirms that this is not just a single wall-clock
outlier. Added `goal_selection`, `controller_selection` and `ground_steering`
trace spans identify the remaining work. In the saved replays, goal selection
accounts for approximately 6–12 ms; another frame's ground steering costs about
5 ms. Those are separate route/resource queries and ground-control forecasts,
not the removed exhaustive airborne scoring search. The sweep now reports
`replay_median_ms` and `replay_max_ms` alongside its original worst tick. Further
profiling should isolate goal/query work before changing its scheduling or
replacing ground control.


## Exact goal-query work reuse

Detailed phase tracing found that the 21 Hz frame-1010 spike is a power scan
building 30 ground routes and ultimately finding no eligible ramp. Ranking
nearby candidates alone cannot prune that failed scan. Most work was eager
visibility evaluation between graph nodes, repeated for different ramp goals.

`GroundRoutes` now memoizes exact directed visibility results within one launch
query at one fixed track and clearance. `EdgeFiltered` lets petgraph A* request
visibility on demand; edge distances are computed only when traversed. Failed
searches retain the original exhaustive blocker-discovery ordering. Source
physics, AI policy, ramp eligibility, route limits and scheduling are unchanged.

Component tests compare lazy A* with the previous eager graph, including its
path/tie result and a reduction in visibility requests. Grouped region queries
match fresh queries at different heights, directions, goal widths and footprint
margins, including escape rays from inside a wall. Repeating the group adds no
new exact visibility evaluations. The 60-second Stage 17 trajectory digests stay
`9ff465aff421daaf` at 21 Hz and `9ab768ae3788aee9` at 120 Hz, matching `0e5047b`.
These observations qualify this optimization; they are not permanent hashes
that future intentional AI improvements must preserve.

Reproduce fixed states rather than comparing whichever tick happened to be
slowest in different runs:

```sh
cargo test -p nfm-content --test ai_diagnostics report_known_goal_queries -- --ignored --nocapture --test-threads=1
```

The report advances the ordinary Stage 17 driver to the original v42 states,
replays each complete snapshot five times, checks exact state equality and
writes phase traces. Run without concurrent tests for timing observations.

| Fixed state | Earlier whole-tick median | Optimized whole-tick median |
| --- | ---: | ---: |
| 21 Hz, frame 1010 | about 10.5 ms | 4.76 ms |
| 21 Hz, frame 1212 | about 6.7 ms with visibility memoization alone | 3.83 ms |
| 120 Hz, frame 1758 | about 8.0 ms | 4.54 ms |
| 120 Hz, frame 7183 | about 7.6 ms | 7.23 ms |

The frame-1010 trace contains 24,990 visibility requests but only 6,159 distinct
exact evaluations; cached answers satisfy the rest. The frame-1758 launch scan
uses 3,800 distinct evaluations for 13,855 requests. Its traced goal phase is
about 2.9 ms, with roughly 1.5 ms more in controller clearance. Frame 7183 is
predominantly ground steering and remains a separate optimization target.
Timings are machine observations, never decision budgets or test thresholds.


Validation after this change: 423 simulation unit tests, 31 simulation integration
tests, 14 AI diagnostics, seven AI navigation tests and 21 content/loading tests
pass (496 active tests). The expanded mixed-height cache test also passes. Strict
Clippy and game/server compilation checks pass. The final sweep reproduces both
unchanged full trajectories, with approximately 4.7 ms median for frame 1010 and
7.4 ms for the remaining ground-steering frame 7183.

## Full-grid tick distributions

Measure the entire `Simulation::step`, not an individual bot, in release:

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_full_grid_tick_distribution -- --ignored --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics report_reference_grid_tick_distribution -- --ignored --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics report_tornado_grid_tick_distribution -- --ignored --nocapture --test-threads=1
```

Each report runs 60 seconds at 120 Hz on stages 1, 7, 17 and 26 with six advanced
bots, physical collisions and a parked human. Report p50/p95/p99/max and fraction
above 1 ms. Snapshotting and content loading are outside timed steps. A separate
instrumented replay checks exact final state and splits goals, controls, physics,
steering, contact qualification and launch queries; instrumentation is excluded
from primary tick measurements. Run on an idle machine without concurrent builds.
These are observations, never hardware-dependent pass/fail thresholds.

Report minimum surviving bots, bot-seconds and the distribution while every bot
is active as well: wasted bots must not silently make the workload look cheaper.
Comparisons between controllers can follow different trajectories and encounter
different contacts; they are not same-state microbenchmarks. Existing pace,
checkpoint, repair, power and rollback contracts remain separate requirements.

The engineering target is approximately 1 ms p99 for the **whole full-grid tick**
on the intended machine. Physics is already a small fraction in these scenarios;
remaining contact-dependent AI validation is the next cost to address.

### 2026-11-04 release measurements

This cloud host reports five Xeon Platinum 8573C virtual CPUs. These measurements
are not a guarantee for the player's laptop. Each controller follows its own
trajectory, so these are workload comparisons rather than fixed-state speedups.
[Raw distributions](measurements/ai-grid-timing-2026-11-04.csv) include the
separate instrumented phases.

| Stage | Previous mixed-grid p99 | Planar mixed-grid p99 | Six Tornado Sharks, all-active p99 |
| --- | ---: | ---: | ---: |
| 1 | 2.29 ms | 0.57 ms | 0.51 ms |
| 7 | 5.01 ms | 2.02 ms | 1.70 ms |
| 17 | 6.96 ms | 2.58 ms | 2.52 ms |
| 26 | 9.31 ms | 3.21 ms | 3.14 ms |

The mixed roster loses Crab after about 1.1 seconds on all four tracks. Its
all-active samples cover only the opening. The additional stock Tornado grid
keeps all six bots active for the entire 60 seconds on stages 1/7/26; stage 17
loses one after about 36.6 seconds. Its table column includes only all-active
ticks. These qualified workloads still exceed the 1 ms target. Maxima matter too:
the mixed run records a 50.43 ms outlier, and the Tornado run reaches 10.63 ms.
These are observed wall times; this test alone cannot distinguish host scheduling
from unusually expensive simulation work. Averages cannot establish rollback
headroom. Contact qualification dominates the instrumented p99 tail; repeated
ramp-clearance checks are the next investigation. Physics and gameplay acceptance
bounds are unchanged.

## Contact-validation work contracts

```sh
cargo test -p nfm-content --test ai_diagnostics clearance::
cargo test --release -p nfm-content --test ai_diagnostics report_clearance_work -- --ignored --nocapture --test-threads=1
```

The active contracts require no new contact rollout when a checked command is
reused, zero contact forecasts for an ordinary unobstructed drive, and at most
the original approach plus one detour per blocked-path decision. Each proof may
use its configured one-second horizon. They count actual solver steps rather than
elapsed time. A traced scenario must exactly match its untraced replay. Separate
spatial tests compare directed sweep results bit for bit against the full scan,
including margins, heights, escapes, ties, multi-cell/giant colliders and long
query fallback. A local query among 1,003 synthetic walls must test at most six
candidates.

The ignored report attributes forecast calls/steps to their trigger, separates
safe/unsafe outcomes and reports both plans for the expensive decisions. It
compares six stock Tornado Sharks on stages 7/17/26 for 60 seconds at 120 Hz.
[Saved work counts](measurements/ai-clearance-work-2026-11-04.json) preserve the
identical final state hashes and full-solver work counts after
wall indexing. Candidate wall tests fall from 28.04M to 1.29M on stage 7,
33.55M to 1.12M on stage 17, and 44.90M to 0.27M on stage 26 (95–99% fewer).

Most two-forecast ticks test different approach/detour geometry, so they cannot
be merged simply because they start at the same car state. At stage 26, changed
live motion triggers 184 forecasts / 22,026 steps; missing reusable commands
triggers 189 / 16,737. Scheduled replanning accounts for only 49 / 5,874. This is
not evidence that staggering scheduled checks alone would remove the tail.

The [release timing comparison](measurements/ai-grid-wall-index-2026-11-04.csv)
uses the same cloud host and workloads described above. All-active p99 moves
from 0.51/1.70/2.52/3.14 ms to 0.43/1.57/2.29/2.89 ms on stages 1/7/17/26.
This is a modest timing improvement: wall queries are cheaper but actual contact
simulation still performs the same work. The 1 ms target remains open, and these
measurements do not establish performance on the player's laptop. No AI or physics
behavior, prediction horizon, safety rule or agreement version changed.


## Garden playtest follow-up: driver v44

The focused cases in `ai_diagnostics/lines.rs` cover mixed and identical six-bot
starts at 21/120 Hz, the three-model final bend at 120 Hz, choosing the near
qualified repair run-up, and actually healing after the central ramp with Crab
and Tornado. The start requires every bot to survive with more than half its
health; preserving only the center car hid failures in the identical-car grid.
The real pack test exposed a disagreement between traffic path refinement and
predictive steering. The forecast now sees the same lane/detour as the controller;
a stable traffic identity prevents a moving aim from becoming a fresh static
detour every tick. Close parallel leaders also constrain ordinary following speed.

Small simulation tests separately check pending steering release, the static
wall on a launch's descent, clear-path interception, unrelated hops during a
committed approach, near-surface trick admission, and oncoming avoidance taking
priority over parallel lane keeping. Existing gate-first, pillar-clearance,
checked-execution, mixed-pack pace and rollback contracts remain active.

Two reports retain the unsolved broader cases without converting a successful
selection into a claimed outcome:

```sh
cargo test -p nfm-content --test ai_diagnostics report_garden_navigation_quality -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_garden_repair_efficiency -- --ignored --nocapture
cargo test -p nfm-game report_garden_landing_lift -- --ignored --nocapture
```

The broader damaged from-grid approaches remain unreliable despite the
successful aligned-ramp repairs. That is a navigation/execution limitation,
not permission to count the planner's chosen ring as a successful repair.
The landing report distinguishes physical contacts/velocity from display offsets
with neutral, sustained balanced trick and three released-roll input scripts.
These do not reproduce the latest reported unexplained delayed upward kick.
No restitution change or extra landing cooldown was introduced for that report.


Final driver-v44 release measurement on this cloud host, the same seed-0,
60-second/120-Hz workloads above (7,200 primary samples each):

| Stage | Mixed-grid whole-tick p99 / max | Six Tornados whole-tick p99 / max |
| --- | --- | --- |
| 1 | 0.73 / 1.49 ms | 0.49 / 2.13 ms |
| 7 | 1.21 / 2.58 ms | 1.55 / 3.03 ms |
| 17 | 2.78 / 5.68 ms | 2.32 / 4.70 ms |
| 26 | 3.22 / 7.27 ms | 3.75 / 10.18 ms |

All six stock Tornados remain active for the complete minute on every stage.
The mixed grid still loses cars during the longer races; these are whole-window
figures, not six-active-only comparisons. Timing and separately instrumented
replay end in identical full snapshots. These are observations on this host,
not hardware-independent deadlines or proof that the 1 ms p99 target is met.
Repair selection now gathers flight opportunities/run-up destinations without
searching a detour for every candidate; actual navigation owns the chosen route.
Tests require zero visibility-edge searches during candidate selection and check
indexed visibility/point overlap against exhaustive geometry. Search radius
remains explicit and bounded; attempt timeout does not enlarge it.

The final damaged-from-grid Garden report still misses the repair in its four
adversarial starts. Its successful aligned-ramp tests establish flight execution
and real healing, not reliable navigation into the run-up from arbitrary states.
This remains a useful next isolated navigation investigation.


## Shared run-up preview: driver v45

Resource run-ups formerly omitted the corner preview already used for obstacle
detours. A focused controller test now requires an approaching car to start
aligning with the outgoing run-up before crossing its entry point. The same
geometry retains direct aiming for a required race gate or a point destination.

The recorded Garden Crab start (120 Hz, 85% damage, power 40, neutral human moved
off the grid) now enters the real repair and restores health after about 26
seconds. Removing only the shared-preview call makes its new one-minute
end-to-end test fail; restoring it passes, including full-state GGRS rollback
comparison. The other three adversarial starts remain unresolved in the report;
this qualifies one missing controller step rather than general repair reliability.


The same mixed-grid release workload has whole-tick p99 of
0.74/1.22/2.83/3.02 ms on stages 1/7/17/26 on this host, compared with the v44
0.73/1.21/2.78/3.22 ms observations above. This does not establish a statistically
significant speed change or meet the open 1 ms target. Instrumented replay
preserves the complete final state. The change reuses geometric preview and
adds no physics-search candidates or simulation-rate adjustments.

## Planning-clock tests

AI planning sources and application ticks are canonical snapshot state. Normal
rollback preserves them. A diagnostic fixture that teleports cars or rebases
`Snapshot::frame` should call `snapshot.planning.reset()` before loading it;
otherwise its pending source still describes the unedited scenario.

`ai::clock::tests` checks shared cadence, physics/control progress while a planner
is held, early/late completion equivalence, and rollback onto both identical and
divergent input histories. Search-cost tests that inspect a single invocation use
`with_ai_planning_interval(Some(1))` so asynchronous diagnostics from a neighboring
batch cannot be attributed to that tick. Integrated race tests retain the default
planning cadence.

Live path and control demand are checked every physics tick. The controller
reuses its bounded steering program until its demand/path changes, contact or
skipped ticks invalidate it, or its configured horizon expires. A slow planning
proposal may replace it only at the matching application pose. Component tests
check immediate corrections, refusal of mismatched programs, and consumption of
the first command of an accepted program. Full physics qualification and route
search stay slow; exact terrain-command proofs remain motion-validated.

Behavior qualification remains incomplete. The current diagnostic suite passes,
but the following assertions remain failing and have not been weakened:

- `race::ai_repair_tests::garden_racers_complete_selected_repair_approaches_and_replay`:
  the Crab can abandon its first narrow repair approach.
- `race::ai_repair_tests::aligned_repair_handoffs_complete_their_admitted_flights`:
  the recorded alignment handoff is not reached for one start.

The Stage 7 first-checkpoint, recorded low-power Garden repair, urgent alignment,
missed-gate recovery, pillar clearance and recorded Nimi landing tests pass. Clock and rollback
correctness do not establish navigation quality. Input acceptance, application
ticks and scenario assertions remain unchanged. Job readiness does not select
canonical behavior, and delayed updates preserve live controller state.

## Planning and steering performance

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_planning_and_control_distribution -- --ignored --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics report_realtime_planning_headroom -- --ignored --nocapture --test-threads=1
```

The first report runs four 60-second races with six AI cars at 120 Hz. It times
individual fast-control calls, background per-car jobs, snapshot capture,
application waits and physics phases. Background completion is not charged to
whichever tick happens to drain a shared counter. A regular work-contract test
requires zero route searches and zero full-physics forks inside fast control,
while exercising actual steering and background jobs on stages 7 and 17.

The second report runs stages 7, 17 and 26 for eight seconds each, paced at
120 Hz. Sleeping between ticks lets planners use their actual 50 ms lead.
Application waits from an unpaced throughput test are not representative of that
headroom. Timings include tracing/worker contention and never control pass/fail
or deterministic decisions. Do not run other builds or benchmarks concurrently.
These are headless CPU measurements, not rendering or laptop FPS measurements.
For uninstrumented tick times and active-bot counts, retain
`report_full_grid_tick_distribution` alongside these per-phase reports.

`report_late_race_planning_headroom` extends the paced Garden sample to 60
seconds. Phase reports also include Linux thread CPU time (via Rustix), the
three longest invocations, and source tick/player identifiers for planning jobs.
CPU time is omitted if a span closes on a different thread. It measures CPU
charged to that thread during the span, including nested work on that thread;
it excludes work on parallel workers and is not exclusive per-job CPU cost.
Application waits may therefore have high wall time and little thread CPU time.
These diagnostic clocks never participate in simulation decisions. Reports
include active-bot time and a separate all-six-active tick distribution, so
losing opponents cannot silently make a later sample look faster.

### 2026-11-10 release measurements: driver v49

[Measurements](measurements/ai-steering-clocks-2026-11-10.csv) and
[environment/check metadata](measurements/ai-steering-clocks-2026-11-10.json)
record this run on a Xeon Platinum 8573C cloud worker with five visible logical
CPUs and a four-CPU quota. Six advanced racers use the first seven stock models,
seed 0, 120 Hz physics and six ticks between planning updates. The human car is
parked away from traffic. Builds and other test suites were stopped for timing.

Short paced runs (eight simulated seconds per stage, with tracing):

| Stage | Whole tick p99, ms | Fast control p99, ms | Planning application p99, ms |
| --- | ---: | ---: | ---: |
| 7 | 1.439 | 1.251 | 0.062 |
| 17 | 1.213 | 0.893 | 0.068 |
| 26 | 1.244 | 0.964 | 0.407 |

The largest measured whole tick in that short sample was 6.406 ms. Invocation
statistics include warm-up callbacks; whole-tick distributions exclude one
warm-up tick. These runs do not establish a hard deadline or performance after
the opening eight seconds. Every measured fast-control phase had zero full
physics forks and zero route searches.

Longer unpaced runs (60 simulated seconds per stage, uninstrumented tick times):

| Stage | Before, v48 p99, ms | Current p99, ms | Current maximum, ms |
| --- | ---: | ---: | ---: |
| 1 | 1.287 | 1.271 | 5.879 |
| 7 | 2.312 | 3.536 | 70.363 |
| 17 | 3.058 | 2.943 | 67.430 |
| 26 | 4.811 | 2.955 | 7.586 |

These are complete workload observations; changed steering changes trajectories
and damage. The current stage 7/17 grids eventually lose two/one opponents;
stages 1/26 retain all six. The CSV also reports the all-six-active samples.
This is not a matched-state microbenchmark or evidence of universally faster AI.

The separate unpaced phase report observed long planning joins (up to 72.747 ms)
and isolated wall-time spikes in both control and physics. That run also recorded
three cgroup throttling events, totaling 142,060 microseconds of throttled time;
no throttling was recorded in the short paced or uninstrumented grid runs.
Background planning, host scheduling and quota effects must be distinguished
before interpreting these maxima as intrinsic algorithm costs. Tail latency is
not qualified by the short paced result. Rendering and the player's laptop were
not measured.

Validation: 518 simulation unit tests pass, with the two Garden repair failures
listed above; all seven navigation and all 25 diagnostic tests pass. The final serial workspace run passes 1105 tests, with only those two
repair failures. Strict workspace Clippy passes. The menu restart test that
timed out during the earlier parallel attempt passes in the serial suite. The steering component tests
cover changed guidance and acceptance/rejection of delayed programs.

### 2026-11-11: route ownership across planning updates, driver v50

The remaining Garden failures isolated a conflict between the clocks. A slow
planner could select a narrow run-up, then conservative fast side-ray avoidance
steered away from that corridor. Fast feedback now follows retained detours and
brakes for an obstruction until the planner selects another route. An already
overlapping footprint retains immediate escape steering. Removing that escape
would trap a displaced Lead Oxide at a pillar; the seven-pose pillar regression
continues to require actual clearance with zero damage.

The change adds no forecasts, searches, controller thresholds or physics rules.
Both previously failing active repair tests pass, including GGRS replay. A small
barrier fixture checks that fast safety feedback can brake without replacing the
planned corridor at 21 and 120 Hz.

[Paired repair observations](measurements/ai-repair-clocks-2026-11-11.csv) use the
same damaged-from-grid stage 17 scenarios, seed 0, 120 Hz, parked human and
advanced racer profile. The six-tick planning interval is the default:

| Car / starting power | v49 actual repair, s | v50 actual repair, s |
| --- | ---: | ---: |
| La Vita Crab / 40 | Not within 12 s | 6.66 |
| La Vita Crab / 98 | Not within 12 s | 5.42 |
| Tornado Shark / 40 | 6.93 | 7.14 |
| Tornado Shark / 98 | Not within 12 s | 5.90 |

Every-tick planning succeeds in all four control cases before and after this
change. These observations measure actual health restoration, not merely repair
goal selection. The low-power Tornado's existing ignored first-attempt test still
detects a brief objective handoff before the award, despite the eventual repair;
it remains an explicit target. Do not equate four observed repairs with general
repair reliability or a faster lap time. Behavior observations are deterministic;
the v49/v50 repair reports used release/dev builds respectively, not wall-time
benchmarks.

The [release timing report](measurements/ai-route-following-2026-11-11.csv) and
[environment/outlier records](measurements/ai-route-following-2026-11-11.json)
include a quiet 60-second paced Garden run. All six opponents remain active:

| Phase | p99, ms | Maximum, ms |
| --- | ---: | ---: |
| Whole simulation tick | 2.146 | 23.040 |
| Fast control, all opponents | 1.807 | 22.812 |
| Background plan, per car | 5.925 | 18.570 |
| Planning application wait | 0.105 | 0.762 |

The background maximum fits within the 50 ms planning lead in this sample.
The rare fast-control outlier still exceeds the 8.33 ms physics interval. Its
steering span recorded 22.75 ms wall time and 22.74 ms charged thread CPU time.
No cgroup throttling was recorded. This rules out attributing the whole result
to a blocking planning join, but does not identify its instruction-level cause.

The historical scene report (superseded by `report_recorded_tail_scenes` below)
reconstructed the reported Garden tick identifiers
(1665, 1907, 6937) and repeats each loaded snapshot nine times through the GGRS
request path, requiring identical resulting snapshots. The reconstructed 6937
case takes 0.48 ms median / 0.74 ms maximum per-car steering; the 1907 case still
takes about 1.86 ms median whole fast control. Original outlier snapshots were
not captured, so these repeated states do not prove that the original 23 ms
invocation had identical inputs. Capture original state and work counts before
changing the algorithm to address that outlier.

Uninstrumented 60-second whole-tick p99 values are 1.65, 2.15, 2.95 and 3.34 ms
on stages 1, 7, 17 and 26. Rare maxima remain, including 67.74 ms on stage 1;
that uninstrumented maximum has no thread-CPU attribution. Stage 7 loses two
opponents and stage 26 one, while stages 1/17 retain all six. Changed paths and
survival change the workload, so this is not a universal before/after speedup.
Keep fast-loop tail cost as the next performance target rather than increasing
search horizons everywhere to consume the planning headroom.

Final-source verification passes 521 simulation unit tests, all seven navigation
and all 25 AI diagnostic tests, plus the repeated-scene report and strict
workspace Clippy. Other workspace targets passed in the broader serial run;
the changed simulation/navigation/diagnostic suites were rerun after correcting
the intermediate braking-only pillar regression. The original low-power
Tornado first-attempt target remains ignored, as noted above.

### Ramp-edge repair handoff and original-state capture, driver v51

The low-power Tornado's remaining handoff failure was geometric. Ramp planning
stores an eroded lane for car centers, requiring the whole footprint to fit.
Departure reconstructed the ramp bounds but still required the center to be
inside them. The actual car could launch with some wheels supported while its
center was just outside that edge, so fast control briefly fell back to racing.

Departure now intersects the car's footprint with the reconstructed ramp span.
It still requires a committed run-up, the crest position and crest height.
Planning admission, checkpoints, collision geometry and physics are unchanged.
The previously ignored full repair/GGRS replay test is active and passes; the
small lane test covers partial overlap and a footprint entirely beyond the edge.
The Tornado now retains its repair goal through the actual award. Its observed
award moves from tick 856 to 860 at the six-tick planning interval; the test
requires continuity and repair, not a tuned completion time.

Two reports capture the original states instead of reconstructing tick IDs:

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_original_control_outliers -- --ignored --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics report_uninstrumented_outliers -- --ignored --nocapture --test-threads=1
```

Each samples 60 seconds of the Garden with six advanced racers at 120 Hz,
retaining the actual before/after snapshots for two maxima. Pending planning
sources and randomness remain in those snapshots. The first records whole-tick
and fast-control maxima; the second uses no tracing during sampling and records
whole-tick and thread-CPU maxima. The retained states each replay nine times
through GGRS requests, requiring the original complete resulting snapshot.
The full snapshots live in memory until the report exits; this introduces no
new persisted snapshot format.

The detailed tracing collector grows sample buffers during a run, so its own
allocations can affect enclosing timings. Original-state sampling instead uses
a single scoped control timer with no history or background-planner contention.
It measures entry/exit rather than span lifetime; a regular test retains the
span after exit and requires the timing to be available immediately. Detailed
phase histories are collected on the later replays. The uninstrumented sampling
mode is the control for remaining tracing overhead.

Snapshot cloning is outside the timed tick and reported separately. It still
consumes CPU and retains shared geometry, so capture reports are diagnostic
workloads rather than an overhead-free substitute for the normal benchmarks.
Restoring a snapshot recreates disposable planning tasks; job readiness, caches
and scheduling costs can differ on replay even when every resulting state agrees.

[Captured-state measurements](measurements/ai-original-outliers-2026-11-11.csv)
and [state digests/environment](measurements/ai-original-outliers-2026-11-11.json)
record the two quiet release runs on the same four-core-quota cloud worker:

| Sampling mode | Largest captured tick, ms | Largest captured control interval, ms |
| --- | ---: | ---: |
| Scoped control timer | 4.59 | 3.57 |
| No tracing | 85.72 | Not measured |

All captured states replay exactly. The no-tracing outlier at frame 3319 has
before-state digest `a8685b43b41d8970`. A later reconstruction explicitly matches
that digest, and nine complete tick replays take 1.33 ms median / 6.30 ms maximum.
This is stronger evidence than replaying only an approximate tick identifier.
It still does not identify the transient cost in the original execution.
No cgroup throttling was recorded in either run, and tracing alone cannot explain
the uninstrumented spike.

The scoped timer also captures repeatable fast work: frame 1943 spends 3.57 ms
in control, and its nine original-state replays take about 3.42 ms median in
control. Three cars rebuild local steering estimates in that tick. That is a
concrete future optimization case, separate from the rare unexplained pauses.
No new steering heuristics, search budgets or physics changes were made to
force either timing result. Final checks pass 522 simulation tests, seven
navigation tests, 26 AI diagnostic tests and strict workspace Clippy.

## Exact query acceleration and the remaining tails, driver v51

The repeatable Garden frame 1943 (`3e35d5ed65d7519f`) spends its time evaluating
short wheel sweeps against the much larger steering-horizon wall window.
Nine replays evaluate 351 live candidates and 15,930 model steps: the old inner
loop could invoke about 285,000 wall narrow-phase checks per tick. Environment
construction is only about 0.005 ms; rebuilding that window is not the main cost.

Prepared wall bounds now reject disjoint short sweeps before the existing slab
query. The material lookup stops at the last authored match. These preserve
query results, input candidates, horizons, scoring and source physics. Tests
cover exact hit-distance bits, tracker ties, inside escape, negative/nonfinite
query fallbacks, material overlaps and boundaries. The driver version remains 51.

| Same captured frame, nine release replays | Fast control median, ms |
| --- | ---: |
| Before acceleration | 3.4534 |
| Prepared wall rejection | 1.0868 |
| Wall rejection and last-material lookup | 1.0175 |

The five scene digests still match, and all complete resulting snapshots match
on GGRS replay. See [paired query measurements](measurements/ai-query-acceleration-2026-11-11.csv).
This is a local improvement, not a whole-game 1 ms p99 claim.

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_recorded_tail_scenes -- --ignored --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics report_tail_inventory -- --ignored --nocapture --test-threads=1
```

The inventory samples a paced minute each of stages 7, 17 and 26. It retains the
top three whole-tick and thread-CPU states per stage, sharing duplicate snapshots.
Seven fixed scoped timers measure original perception, goals, control, driving,
car collisions, planning application and source capture. Detailed per-car and
candidate histories run only on the nine later GGRS replays. Optional Linux
task counters bracket the tick outside its timer; their user/kernel counters
have 10 ms resolution on this worker. Snapshot/probe overhead is reported
separately. The no-tracing report remains the overhead control.

Two inventories distinguish several cases rather than one universal spike:

- The untraced stage-7 frame 6666 takes 242.52 ms wall / 94.18 ms thread CPU,
  but replays at 1.21 ms median. Frame 6528 takes 116.02 ms wall / 5.26 ms CPU.
  Both record a voluntary context switch. Their original stage is unknown;
  replay planning waits cannot retrospectively establish it.
- Original scoped timings put stage-7 frame 5096's 35.83 ms almost entirely in
  perception (35.60 ms). Its complete tick replays at 0.124 ms median. Stage-17
  frame 5775 spends 7.97 ms in driving and replays at 0.101 ms whole-tick median.
  Stage-7 frame 3458 has about 17 ms outside the seven measured stages.
- Other original tails occur in control: stage-26 frame 3830 takes 13.55 ms in
  control, yet its complete tick replays at 0.359 ms median. These are transient
  costs, distinct from the repeatable frame-1943 query workload.
- Restoring a captured tick recreates planning tasks without the original lead
  time. Stage-17 frame 3186 waits only 0.007 ms for planning originally but about
  4.51 ms median on replay. That replay wait must not be attributed to the
  original control spike or treated as a steady-state planning requirement.

The paired inventory runs end with identical state digests on every stage.
Neither inventory nor the separate grid report records cgroup CPU throttling.
Retained ticks report no page faults; their task counters still do not identify
retired instructions, allocator internals or hypervisor interference. Large
charged CPU time is not sufficient evidence to blame a particular algorithm.
The rare transient cause remains open rather than being hidden by a gameplay
budget or a changed simulation cadence.

A separate paced control runs 16,384 dependent integer operations with no game,
allocation or syscall inside the arithmetic loop. Its 7,200 samples take 0.033 ms
median / 0.140 ms p99 / 2.260 ms maximum; the largest sample also charges 2.262 ms
thread CPU. This demonstrates variability outside game logic on this worker,
but does not establish the cause of the much larger game outliers. The archived
inventory includes the control's source, method and results.

The separate unpaced grid report's whole-tick p99 is 1.27 / 1.90 / 4.89 / 3.73 ms
on stages 1 / 7 / 17 / 26. Its phase tracing has greater overhead, and active bot
counts fall to four on stage 7 and five on stage 26; six remain active on stages
1 and 17. These cloud headless results are not a laptop FPS measurement.
See [tail records, stage clocks, counters and grid results](measurements/ai-tail-inventory-2026-11-11.json).

Validation: 524 simulation tests, 27 AI diagnostic tests, seven navigation tests,
the five scene reports and both three-stage inventories pass. Every retained
state is checked against its complete original result on nine GGRS replays.

For instruction attribution on the affected Linux laptop, retain release
optimization while adding symbols, then sample the real process and its workers:

```sh
CARGO_PROFILE_RELEASE_DEBUG=1 cargo build --release -p nfm-game
perf record -F 499 --call-graph dwarf -- target/release/nfm-game
perf report --stdio --sort comm,symbol
```

Use the same track, roster and settings and reproduce the slowdown before
stopping the recording. Sampling adds overhead; compare an ordinary run too.
CPU samples locate executing instructions, not GPU work or off-CPU waits.
The cloud worker has no `perf` installed and is not the player's laptop, so no
laptop instruction-level diagnosis is claimed by the headless reports.

## Original planning-batch completion

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_original_planning_batches -- --ignored --nocapture --test-threads=1
```

This report runs a paced minute each of stages 7, 17 and 26 at 120 Hz with six
advanced racers and a six-tick planning interval. Each traced run must produce
the complete final snapshot of an independent untraced run. Bootstrap has no
lead time and is reported separately from the 1,200 later applications per stage.
The pending batch at the end of a run is not an applied sample.

`planning_batch` identifies its source/application ticks and frozen source key.
The collector measures creation to first coordinator poll, creation to explicit
completion, readiness immediately before application, and the application scope.
The application scope includes both awaiting the task and result bookkeeping:
a large value with `ready=true` is not an unfinished-planner wait.
Per-car spans separate the short lead forecast from the final planning decision,
with inclusive steering, clearance, launch and route-query totals. Parallel car
durations and nested query totals must not be summed into batch wall time.
Wall/owner-thread CPU clock pairs are read before observer bookkeeping; they are
sequential reads, not an atomic clock sample.

The collector keeps source records rather than registry span IDs, which may be
reused. Synchronous timings count only the original owner's outermost entry;
workers inheriting that span as context do not create extra invocations. Span
extensions and the collector mutex are never held together. A regular test covers
ID reuse, nested and cross-thread context, completion ordering, application and
cancellation. An initial probe violating those rules was discarded.

The original scoped coordinator's stage-7 source 2652 gives a concrete queue
case: application starts after 49.28 ms, waits 162.17 ms, and the batch completes
at 211.43 ms. Its first coordinator poll is at 209.59 ms; all six car plans finish
between 209.79 and 211.37 ms. This is not a 211 ms AI algorithm. Other captured
cases have long lead-forecast/decision spans, or only a few milliseconds of
available lead during catch-up. Neither alone justifies reducing search quality
or changing the agreed planning clock.

The coordinator now spawns all owned car tasks, then awaits their handles rather
than blocking inside a nested `TaskPool::scope`. This lets a waiting coordinator
yield its worker and lets canceled batches drop remaining owned task handles.
The same bounded pool, per-car work, ID ordering, inputs and application ticks
are preserved. The physical reference model's independent candidate scopes are
unchanged. See [planning and control clocks](ai-prediction.md#planning-and-control-clocks).

Timing results remain observations on a shared cloud worker, not hard latency
bounds. In particular, a ready task can have a transient application cost, and
batch creation can precede its first poll by a long interval. No universal cause
for those scheduler/observer/host transients is established by these reports.

Quiet release measurements on the same four-core-quota worker:

| Stage | Scoped batch median, ms | Async batch median, ms | Async batch p99, ms | Async application p99, ms |
| --- | ---: | ---: | ---: | ---: |
| 7 | 1.9479 | 1.6528 | 5.1115 | 0.0806 |
| 17 | 2.1130 | 1.9488 | 6.2338 | 0.0507 |
| 26 | 2.2081 | 1.9327 | 7.9271 | 0.0369 |

In the final async run, 3,599 of 3,600 nonbootstrap applications find their task
already complete. The remaining stage-7 source 492 has only 3.69 ms available,
finishes in 11.10 ms and waits 7.46 ms. Six physics ticks do not guarantee six
ticks' nominal wall time while the simulation catches up. Stage-26 source 744
has an 18.10 ms application scope despite its task being ready and completing
after just 1.09 ms; it must not be counted as a slow AI plan.

An additional async control run still records a 56.54 ms application wait on
stage 17, source 414. It combines a 16.68 ms queue delay, a long lead-forecast
span for player 4, and a delayed coordinator return. That outlier is retained
alongside the better final run. These samples support the simpler orchestration
and lower typical costs, not a claim that async awaiting eliminates rare stalls.
Neither paired run records cgroup CPU throttling, and all three final state
digests match across both coordinators and their independent untraced controls.

See [summary distributions](measurements/ai-planning-batches-summary-2026-11-11.csv),
[selected batch tails](measurements/ai-planning-batches-tails-2026-11-11.csv) and
[per-car attribution and methodology](measurements/ai-planning-batches-2026-11-11.json).
Baseline CPU fields are omitted from the archive because its CPU-end probe
included observer bookkeeping; only wall metrics are compared across variants.

Validation passes 524 simulation tests (including planning readiness and rollback),
28 AI diagnostic tests, seven navigation tests and strict workspace Clippy.


## Contact-proof spike attribution (behavior-preserving optimizations)

Use the original-state tail inventory before interpreting a whole-grid maximum:

```sh
cargo test --release -p nfm-content --test ai_diagnostics \
  performance::scheduling::capture::report_tail_inventory -- --ignored --exact --nocapture
```

It captures the three largest whole-tick and thread-CPU samples on each of stages
7/17/26 during paced one-minute runs, then replays each retained before/after
snapshot nine times. A slow original tick that replays quickly is different from
a consistently expensive decision. The sampled Stage 26 frame 4476 spent about
14 ms waiting for a planning batch while using only 0.03 ms of simulation-thread
CPU in that wait; it was not 14 ms of synchronous steering computation.

The new component diagnostic separately measures contact-proof physics steps and
post-step safety queries. It compares all 7,200 tick-state digests to an untraced
reference on each of those three stages, and prints a BLAKE3 hash of the complete
sequence for comparisons across builds:

```sh
cargo test --release -p nfm-content --test ai_diagnostics \
  performance::scheduling::report_contact_clearance_components -- --ignored --exact --nocapture
```

The diagnostic rebuilds tracing callsite interest before the observed replay and
requires samples from every component; initial untraced registration must not
silently omit a component. Background work can still be in flight at the final
tick, so component totals are an attribution sample, not an exact end-of-batch
work-count contract. Per-step tracing overhead is included in this diagnostic;
use the untraced full-grid distribution for performance claims.

Baseline contact-proof CPU is mostly vehicle integration (approximately 75–87%
in these samples), rather than the final swept-wall queries. Whole-grid 1 ms
clock sampling with the available GNU profiler also identifies substantial work
in planar wall scans and corridor distance scoring. Profiling requires no game
settings or dependencies:

```sh
gprofng collect app -p 1 -j off -o /tmp/nfm-ai.er \
  target/release/deps/ai_diagnostics-<build hash> \
  performance::report_full_grid_tick_distribution --ignored --exact --nocapture
gprofng display text -limit 30 -functions /tmp/nfm-ai.er
```

The same-state optimizations are deliberately narrow: source material lookup
searches backward for the last containing tracker, sharing that rule with planar
prediction; contact proofs reuse the previous step's ending anchors; the planar
model computes timestep retention and fixed pitch projection once per candidate.
There is no new approximation, physics coefficient, proof horizon, cache lifetime,
planning cadence or rollback state. Future local-wall and corridor-score changes
need separate equivalence checks. The existing 1 ms p99 goal remains open.


The [paired component sample](measurements/ai-contact-components-2026-11-12.csv)
retains identical complete sequence hashes on all three tracks. Parent proof CPU
changes from 515/961/1,111 ms to 499/902/1,088 ms across those runs; the sample
is too small and noisy to establish a general speedup. See
[metadata and sequence hashes](measurements/ai-spike-investigation-2026-11-12.json).
The [sampled CPU table](measurements/ai-cpu-sample-2026-11-12.txt) predates the
planar constant hoist; it puts about 27% exclusive CPU in vehicle movement,
14% in planar wall-window scans and 8% inclusive in corridor distance evaluation.

The final [untraced full-grid sample](measurements/ai-full-grid-2026-11-12.csv)
records p99 of 1.00/1.89/2.09/3.70 ms on stages 1/7/17/26, with a largest single
tick of 59.66 ms. This does not demonstrate that intermittent spikes are solved.
All 543 simulation unit tests, 34 active AI scenarios, 18 urgent repairs, eight
unchanged zero-below-80% controls and strict simulation/content Clippy pass.


## Batched wall queries and prepared corridor scores

The planar predictor only needs to know whether any wheel's step is obstructed;
it does not use a nearest-hit distance or tracker identity. `GroundSweep` now
rejects a wall against the four-wheel envelope once, then against each ray's
closed box before the unchanged directed narrow phase. A hit in the envelope
alone never establishes obstruction. Negative margins/nonfinite coordinates
retain full-query fallback. Batched results are checked against independent
per-wheel full scans, including distinct wheel paths, heights and boundaries.

Each candidate also prepares the two corridor segments once. Dynamic projections
preserve the original f32 subtraction before widening, strict leg selection and
separate `sqrt(length²)`/`hypot` computations. An uncleared gate still forbids
using the outgoing leg. A component test compares both score values bit-for-bit
against the previous unprepared arithmetic across 65,610 positions/gate states,
including zero-length segments.

All 21,600 tick-state digests on stages 7/17/26 remain identical to the previous
build; see [sequence hashes and context](measurements/ai-batched-prediction-2026-11-12.json).
The 544 simulation unit tests, 34 active AI scenarios, 18 urgent repairs, unchanged
eight power-control rows and strict simulation/content Clippy pass. No physics,
input decision, horizon, cadence, rollback field or compatibility version changes.

The [untraced full-grid sample](measurements/ai-full-grid-batched-2026-11-12.csv)
has p99 0.98/1.72/2.10/3.19 ms on stages 1/7/17/26, versus the prior sample's
1.00/1.89/2.09/3.70 ms. This is a small, noisy same-host comparison, not a universal
speedup or completion of the 1 ms goal. A follow-up
[CPU sample](measurements/ai-cpu-sample-batched-2026-11-12.txt) records 0.91 CPU
seconds in batched wall scans versus 2.32 seconds in the older individual scans
on the same workload. The older CPU profile also predates the previous planar
constant hoist, so total-process CPU differences cannot be attributed only to
this change. Production vehicle integration remains the largest sampled function;
worker/host scheduling outliers remain separate from repeatable query costs.


## Planning readiness and original spike follow-up, 2026-11-13

The [original/replay records](measurements/ai-nearby-tail-inventory-2026-11-13.csv)
contain three paced one-minute captures, three retained wall/CPU cases per stage
and nine replays per case. A separate one-minute Stage 17 capture disables
per-system tracing. These final captures did not overlap game tests or builds.
The cloud has a four-CPU cgroup quota across five visible CPUs; these measurements
are investigation data, not a target-device frame-time guarantee.

Original stage clocks now retain the existing `ready` attribute. Ready-result
collection is reported separately from waits. Source preparation has nested
snapshot-copy, state-digest and observation-copy intervals; nested times must not
be summed with their inclusive parent. Only diagnostics changed, not planning
cadence, decisions, inputs, physics or snapshot contents.

Findings:

- The largest traced ticks were 22.11/12.58/19.58 ms on stages 7/17/26. Stage 7's
  slow physics interval replayed at 0.052 ms median and 0.107 ms maximum. The slow
  instruction path is not established merely by naming the original interval.
- Two source-preparation spikes concentrate in hashing: 3.66/3.98 ms, versus
  snapshot copies around 0.007/0.009 ms. Digest replay medians are 0.064/0.068 ms;
  one replay still reaches 1.84 ms. This is not evidence of a consistently costly
  frozen state, nor proof that all tails are tracing overhead.
- Stage 26's largest original tick spends less than 1 ms in all measured top-level
  intervals combined. Its plan was ready; collection took 0.009 ms. Cover dispatch
  and ECS/cleanup gaps before attributing that tick to planner waiting.
- Without internal tracing, the worst Stage 17 tick is 10.97 ms. Its replay median
  is 3.28 ms and maximum 5.34 ms. Snapshot replay preserves results, but does not
  recreate the original executor, allocator and scheduling history.

All original/replay state checks pass. Final stage digests remain
`4e13abddf331ca2e` / `f898fb9bc0cfdee9` / `f5045100c96039a6`, matching the earlier
runs. The two new readiness-label tests and existing scheduling diagnostics pass.
No speculative runtime tuning was added to hide these tails.

Separately, a four-thread game test run overloaded simulation input queues in
four multi-client race/spectator fixtures. The full serial run passes all 303
active game tests. This is a scheduling/load-sensitivity lead, not evidence that
LAN discovery causes the same failure in a single running client. Preserve the
bounded-queue failure and investigate contention before changing queue capacity.


## Asset executor starvation and planning dispatch, 2026-11-13

The client simulation actor previously shared Bevy's `AsyncComputeTaskPool` with
asset work. A fresh-process test occupies its single worker, submits a neutral
simulation tick, and requires the result within 500 ms. Before the change the
simulation remained at frame zero; after moving the actor to the existing
`nfm-runtime` executor it advances immediately. Its mailbox, simulation cadence,
AI application ticks and rollback state are unchanged. Run the ignored probe
alone because it deliberately blocks the process-global asset pool:

```sh
cargo test -p nfm-game race::worker::tests::simulation_advances_while_the_single_asset_worker_is_busy -- --ignored --exact
```

The worker's ordinary state/restart/cancellation/panic tests also pass. This
reproduces one scheduling failure, not every frame-time spike. The final game
suite passes 304 active tests with four concurrent test workers. Two real-time
network cases failed when the default concurrent suite competed with compilation;
both pass alone and in the clean four-worker run. Do not benchmark alongside builds.

A clean three-minute [paced capture](measurements/ai-planning-dispatch-tail-2026-11-13.csv)
adds the synchronous `planning_dispatch` interval around profile collection,
task creation and job replacement. The retained batch span is created first so
background children cannot extend this interval. See [capture context and final
state digests](measurements/ai-planning-dispatch-tail-2026-11-13.json).

- Stage 26, frame 2490: 5.06 ms wall time, 0.56 ms thread CPU, 4.50 ms run-queue
  delay. Dispatch spans 4.52 ms wall but only 0.019 ms CPU. Its pending result was
  already ready. The newly covered gap is CPU scheduling in this case.
- Stage 7, frame 3780: 17.04 ms wall, 0.65 ms CPU; the planner was not ready and
  applying its deterministic result waited 16.38 ms. Dispatch itself uses 0.012 ms CPU.
- Stage 7, frame 4202: 72.94 ms wall/thread CPU, without recorded page faults or
  run-queue delay. Measured control is 0.22 ms and driving 6.56 ms; most remains
  outside those phases. Nine exact-state replays have median 0.25 ms and maximum
  3.51 ms. This does not identify the original cost or establish that it is fixed.

All captured after-states match their nine replays. Cold replay can recreate
planning work already ready in the paced run, so replay wall times are not a
substitute for original-run attribution. The next diagnostic step for the large
unassigned cases is finer timing of the remaining race-rule/schedule work and
an instruction profile on target hardware. No AI/physics tuning follows from
these noisy tails, and the approximately 1 ms p99 target remains open.

## Complete synchronous phases and fixed-work control, 2026-11-13

The next capture adds the remaining race-rule phases and the inclusive
`simulation_step`, `planning_complete` and `planning_launch` spans. This covers
planning collection/launch outside their narrower preparation/application spans.
The optional Linux probe also records cgroup-wide `nr_throttled` and
`throttled_usec`; these counters describe the whole group, not this thread.
Instrumentation changes no simulation decisions, inputs or snapshots. Parent
and child intervals overlap and must not be added together.

A separate [fixed-work control](measurements/fixed-work-clock-control-2026-11-13.json)
runs exactly the same 100,000 integer iterations from seed 42 on each of 7,200
paced samples. It has no simulation, ECS, AI, background tasks or internal tracing.
Wall times are 0.167 ms median, 0.512 ms p99 and 2.138 ms maximum. Its five retained
wall outliers show no task run-queue delay, page faults or cgroup throttling.
This establishes substantial timing variation outside game algorithms; it does
not identify its hardware/host cause or explain the historical 72.94 ms game tick.
Thread CPU measurements enclose the wall window and include clock-call overhead.

Hardware instruction profiling was attempted with `gprofng collect app -h cycles`;
this environment reports that hardware counter profiling is unsupported. Target
hardware instruction sampling is still needed to distinguish instruction count,
CPU frequency/cache behavior and host scheduling effects. Avoid inventing AI or
physics changes from a noisy duration alone.

Run these probes alone, without compilation or other tests:

```sh
cargo test --release -p nfm-content --test ai_diagnostics performance::scheduling::capture::report_fixed_work_clock_control -- --ignored --exact --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics performance::scheduling::capture::report_tail_inventory -- --ignored --exact --nocapture --test-threads=1
```

The clean [21-phase three-stage capture](measurements/ai-complete-phases-tail-2026-11-13.csv)
and [context](measurements/ai-complete-phases-tail-2026-11-13.json) retain the
three worst wall and thread-CPU cases per stage, with nine exact-state replays
of each. All replays pass; final state digests match the preceding captures.

- Stage 17, frame 7200: 20.36 ms wall / 0.61 ms CPU, including a 19.77 ms
  application wait with `ready=false`. This is a real late planning batch.
- Stage 7, frame 712: 17.03 ms wall/CPU, including 16.86 ms in steering control.
  Exact-state replay median is 0.30 ms for the complete tick, maximum 2.61 ms.
- Stage 26, frame 5310: 27.58 ms wall / 27.55 ms CPU; preparing the next planning
  source includes 14.95 ms in hashing, while the snapshot copy is 0.013 ms.
  Whole-tick replay median is 3.38 ms. This does not establish that hashing that
  state normally costs 15 ms.
- Stage 26, frame 6261: 10.24 ms wall/CPU, mostly between the measured system
  intervals. Covering rule and launch phases has not eliminated every gap.
- All 18 retained rows show zero cgroup throttling. Some cases show scheduler
  delays, but neither those nor the fixed-work control explain every spike.

The historical 72.94 ms case was not reproduced or fixed. The current evidence
supports separate investigation of late batches, control/hash computation and
schedule/instrumentation gaps on target hardware, rather than one speculative
runtime adjustment. The approximate 1 ms p99 goal remains unqualified here.


## Windowed sampling and virtual-CPU contention, 2026-11-13

Seven additional one-minute Stage 7 captures record 50,400 simulation ticks,
retaining the three worst wall/CPU cases from each. See the [case table](measurements/ai-stage7-windowed-2026-11-13.csv),
[run context](measurements/ai-stage7-windowed-2026-11-13.json) and
[windowed CPU samples](measurements/ai-stage7-windowed-stacks-2026-11-13.txt).
All exact-state replays pass; every final digest remains `4e13abddf331ca2e`.
Wall/CPU lists overlap, so retained rows are not independent samples.

The environment identifies itself as KVM. The optional Linux probe now reads
VM-wide and per-vCPU steal accounting from `/proc/stat`, the thread's processor
from `/proc/thread-self/stat`, and `se.nr_migrations` from its scheduler counters.
Per-vCPU deltas are omitted when the CPU changed or any migration was reported;
missing data is not treated as zero. Counter parsing/migration rejection is tested.

Two useful reproduced cases:

| Run / frame | Tick wall / thread CPU | Steal counter on simulation vCPU | Whole-tick replay median |
| --- | --- | --- | --- |
| repeat 1 / 4651 | 17.41 / 17.41 ms | +2 ticks on vCPU 1 | 0.281 ms |
| repeat 2 / 1504 | 29.74 / 29.73 ms | +3 ticks on vCPU 0 | 0.215 ms |

Both retain the same vCPU with no migrations and zero cgroup throttling. The
first records no guest run-queue wait; the second records only 0.016 ms. The slow
interval is driving in one case and steering in the other. These are strong
host-contention leads rather than evidence for one consistently expensive state.
An earlier control's 28.85 ms maximum also coincides with +2 VM-wide steal ticks,
but it predates per-vCPU attribution. Other clean runs peak around 3–6 ms.

`USER_HZ` is 100 here: one steal tick is nominally 10 ms, but these are coarse
accounting counters. Probe intervals include reads around the timed step;
aggregate and per-vCPU rounding/update boundaries differ. Do not subtract these
counters from spans or call them exact lost milliseconds. A thread-CPU duration
alone does not establish how much useful game work ran in this virtual machine.

The diagnostic's `PROFILE_WINDOW` records `CLOCK_MONOTONIC_RAW` endpoints, the
clock used by GNU's collector. Subtract the collector's `log.xml` run-event
`tstamp` (in nanoseconds) to form `TSTAMP` filters. `Instant`/`CLOCK_MONOTONIC`
have a different epoch here and cannot be used directly. The saved stack table
includes all threads inside each time window, not an assumed OS-TID mapping.
The profiled run has sparse samples: one catches `__vdso_clock_gettime` inside
the tracing collector's exit callback; others catch ordinary ECS/libc work.
They do not establish a large instruction loop or account for an entire tick.

```sh
cargo test --release -p nfm-content --test ai_diagnostics --no-run
gprofng collect app -p 1 -j off -o /tmp/nfm-stage7.er \
  target/release/deps/ai_diagnostics-<build hash> \
  performance::scheduling::capture::report_stage7_profile_windows --ignored --exact --nocapture --test-threads=1
# Use the captured raw endpoints minus the collector origin:
gprofng display text -filters '(TSTAMP >= START_NS) && (TSTAMP <= END_NS)' -functions /tmp/nfm-stage7.er
```

The historical 72.94 ms event itself was not recaptured, so its cause remains
unproven. The newer cases support host contention as one source of the tails;
remaining application costs still need target-hardware evidence. No simulation,
AI cadence, physics or rollback behavior was changed to chase these measurements.

## Releasing an unused power runway (AI v102)

The current eight-case 45-second power-maintenance matrix isolated one failure:
Lead Oxide on the Garden at 120 Hz. The other seven cases already passed; the
older low-rate Tornado failure did not reproduce on this checkout. Trace actual
flights before assuming the earlier failure attribution still applies.

The Garden car selected its next on-route runway while the preceding jump's
landing award was still pending. Banking that award satisfied the power goal,
so the next planning update discarded the approach. Its ramp ID nevertheless
remained in `attempted` for the entire checkpoint leg. Once protection began
expiring, the planner could not select that unused jump again. Driving treated
the unclaimed ramp as an obstacle and went around it. This was a reservation
lifetime error, not insufficient stunt reward or a physics-rate conversion.

When satisfaction cancels an active reservation, remove only that ramp's
attempt marker. Keep markers for completed, passed or timed-out attempts and
unrelated ramps. No search cadence, resource threshold, stunt input, award,
controller gain, physics rule or default changes.

Observed 120 Hz Garden/Lead results with the unchanged 45-second horizon:

| Measurement | Before | After |
| --- | ---: | ---: |
| Seconds below 80% power | 3.56 | 0 |
| Seconds below 90% power | 11.05 | 4.85 |
| Mean power (maximum 98) | 93.61 | 96.19 |
| Time protected by Power to the Max | 67.1% | 77.3% |
| Checkpoints passed | 6 | 6 |
| Accumulated damage | 1101 | 1101 |

The reused ramp produces an actual full roll and a new max-power award before
that checkpoint leg ends. All eight matrix cases retain zero time below 80%.
This is bounded solo qualification, not a guarantee for every track or traffic
configuration; existing Garden damage and displaced-pillar weaknesses remain.

The focused unit regression failed before the fix. It checks that a canceled
reservation becomes eligible while completed/failed attempts remain consumed.
The real-race regression discovers the preceding award by events, follows the
same checkpoint leg through takeoff and the next actual award, rejects additional
damage, and compares complete snapshots against GGRS rollback on every tick.
Start that replay at race frame zero: injecting a later snapshot into a fresh
GGRS session misaligns its frame sequence and is not a valid replay test.

`report_power_flights` now reports both 21 and 120 Hz, including takeoffs, source
stunt counters, actual awards and low-power intervals. Run it with
`cargo test -p nfm-content --test ai_diagnostics report_power_flights -- --ignored --nocapture`.
Race agreement advances to v102 for shared AI behavior; wire protocol remains 146.

## Compound pillars and footprint discovery (AI v103)

The old Garden displaced-approach fixture placed Lead Oxide at x=-9700,
offset=-400, yaw=60. A front wheel already lies inside the first pillar's finite
wall volume. The immediate backward displacement is contact projection; its
later 59 damage does not establish a failed damage-free approach. Preserve that
state as an overlapping-start escape/replay test. The damage-free matrix starts
at x=-9000, explicitly verifies all four wheel probes are outside wall volumes,
and now covers the seven offsets/headings at both 21 and 120 Hz.

A clear start exposed a separate navigation failure at offset=-100, yaw=120:
the car repeatedly braked and reversed before the pillar row. Its route search
returned `SearchBudget` at both preferred and physical clearance. One physical
pillar consists of several overlapping directed collider faces; treating each
face as a separate budget unit exhausted the eight-obstacle search.

The immutable navigation index now groups wall faces with a **shared nonempty
interior**. Each group supplies exterior bounding corners. Shared interior is
maintained as faces are joined: transitive chains cannot collapse a whole track
boundary into a single enclosing box. Membership comes from geometry, not car,
stage or source-object IDs. Spatial cells limit pair discovery at track load.

A* retains its existing eight-obstacle budget and four candidate corners per
obstacle. Every edge still tests the original finite, one-sided collider faces;
group bounds are candidate geometry, never replacement collision volumes.
The synthetic staggered row contains twelve pillars/48 faces. The previous
search reproduces `SearchBudget`; grouped search finds a route whose every edge
also passes the exhaustive original-face clearance check. A separate component
check preserves disjoint objects and a connected wall chain without a common
interior.

Discovery also sweeps the four current wheel-footprint points toward the desired
corridor, instead of treating half-width as a circle enclosing the whole car.
An angled front corner can reach a pillar while the center/width ray stays clear.
The focused geometry test demonstrates both queries on that case. Existing
steering/support qualification still decides whether the requested motion can
pass, and route width still permits narrow corridors. No enclosing-circle
assumption is added to route admission. There are four bounded wall probes;
there is no additional vehicle rollout or new per-tick graph construction.

The formerly stalled clear 120 Hz case exits in 1.725 seconds with the combined
changes; all fourteen clear starts exit without damage and replay exactly. The
original overlapping start has a distinct escape contract rather than an
impossible no-contact guarantee. These are short approach tests, not a claim
that all Garden racing, repair or stunt decisions are optimal.

Race agreement advances to v103; wire protocol remains 146. Physics, input
semantics, steering gains, power awards and the selected stretch default are
unchanged.

The standard six-bot profiling replay also passes with exactly matching
instrumented/uninstrumented snapshots. One before/after run used 7,200 measured
ticks per stage (60 seconds at 120 Hz), after one warmup tick, in the optimized
test profile on this cloud machine:

| Stage | Median before / after (ms) | p99 before / after (ms) |
| --- | ---: | ---: |
| 1 | 0.153 / 0.151 | 1.084 / 0.834 |
| 7 | 0.300 / 0.289 | 2.739 / 1.654 |
| 17 | 0.365 / 0.315 | 3.214 / 3.550 |
| 26 | 0.499 / 0.506 | 3.716 / 3.936 |

This does not show a broad median-cost increase from footprint discovery. It is
not an isolated microbenchmark or proof of a speedup: trajectories change and
VM scheduling varies. Garden/stage-26 tails still exceed the aspirational 1 ms
p99 target; this navigation correction does not close performance qualification.

## Rejecting unrelated terrain work without changing motion

Following the pillar work, distinguish the unpaced throughput/rollback workload
from ordinary 120 Hz play. An eight-second paced release sample had only one
initial planning wait below 0.8 ms on Garden and none on stage 26. That does not
prove later races cannot miss planning deadlines. Unpaced captures expose real
forecast costs, but their application waits are not automatically in-game stalls.

`report_unpaced_tail_inventory` retains original whole-tick and thread-CPU tail
states for Garden/stage 26, with phase attribution and nine exact GGRS replays.
Existing paced inventories retain their original timing policy. Capture reports
label their pace and exclude snapshot/probe setup from the timed simulation step.
The five selected contact-heavy source/result digest pairs now live in
`report_recorded_tail_scenes`; the old guessed-frame scene report is replaced.
It verifies those original digests before attributing any replay measurements.

Two stage-26 states reproduced roughly 15–20 ms loaded-tick medians before this
change, dominated by full-physics clearance forecasts rather than live steering.
Other original spikes, including frame 5890, replay much faster; no code cause is
claimed for those non-reproducing spikes. A GNU sampling profile charged about
57% exclusive CPU to `VehicleDynamics::advance_motion`. Sampled assembly placed
most of that work in the terrain loop, including slope/trigonometric setup for
trackers which no wheel could contact.

The port now rejects a tracker only when **none of its four current wheel probes
passes the original strict contact-box test**. It reads live probes at each
tracker, after earlier trackers may have moved them. The source's per-wheel
conditions, tracker order, projection, damage, random consumption and final
reconstruction remain in place. This is an exact early rejection, not a new
collision shape, truncated forecast, timing budget or physics adaptation. No
option or race-agreement change is needed: race agreement remains v103 and wire
protocol 146.

Before/after release qualification on stages 7, 17 and 26 hashes every complete
snapshot digest over 7,200 ticks per stage. All **21,600 tick sequences** match:

| Stage | Unchanged sequence hash |
| --- | --- |
| 7 | `a6a8c63d7f13323eb525027db6c3e80c5d7d6e4bd93b2a7a502c377cc854c204` |
| 17 | `c83d460ab54eedc4f161ba029317ebde4005943b8b08f3c24550fc7b51b76e20` |
| 26 | `2543a833533afd5dbf5d45817bbd6134318c8a2edf971da0ee91fbd9deb83cef` |

The identical instrumented replay checks every resulting snapshot against its
uninstrumented run. Measured forecast-physics thread CPU per step decreases from
20.13 to 6.22 microseconds (stage 7), 34.76 to 9.38 (Garden), and 53.03 to 14.53
(stage 26). Speculative worker cancellation can slightly change how many extra
forecasts finish; it does not change any published state or input. These are
local sampled costs, not portable hardware limits.

An isolated rerun of the original captured ticks preserves both source/result
digests and all nine resulting replay snapshots. Whole loaded-tick median costs
change from 9.77 to 3.28 ms (Garden frame 2106), 5.17 to 2.62 ms (Garden 5910),
20.52 to 7.53 ms (stage 26 frame 114), and 16.04 to 6.27 ms (stage 26 frame 126).
Restoring a tick recreates its pending planning work, so these loaded-tick times
are deliberately different from normal paced play with a planning lead.

The same unpaced capture's tick p99 changes from **3.006 to 1.225 ms** on Garden
and **4.921 to 1.470 ms** on stage 26. The 1 ms p99 aspiration remains unmet.
Rare maxima and remaining live-steering costs still require qualification;
optimizing these forecasts does not establish consistent display frame times.

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_contact_clearance_components -- --ignored --nocapture
cargo test --release -p nfm-content --test ai_diagnostics report_unpaced_tail_inventory -- --ignored --nocapture
cargo test --release -p nfm-content --test ai_diagnostics report_recorded_tail_scenes -- --ignored --nocapture
```

Validation also passes all 609 all-feature simulation unit tests and 36 simulation
integration tests, 100 freshly verified pinned-Java fixture groups, 39 active
content AI diagnostics, eight active navigation tests, formatting and strict
sim/content/tools Clippy. No fixture or gameplay threshold was weakened.

## Reusing steering geometry in recurring ticks

`report_recurring_tail_inventory` samples the same Garden/stage-26 workload but
retains source states only from the half-open 1–2 ms wall-time band. The full
run's timing distribution is still reported. Larger outliers cannot displace
these examples; the unrestricted and paced inventories remain available. In one
initial 7,200-tick run per stage, 233 Garden ticks and 157 stage-26 ticks fell in
this band. These counts describe that instrumented run, not a portable frequency.

Most retained wall-time cases were deterministic planning-application waits.
Examples include Garden frames 2412/2538/7062 and stage 26 frames
1404/1434/1740. Replaying their exact states reproduces background-plan cost;
reloading also recreates pending plans, removing their normal head start. Some
retained live-control CPU spikes instead replayed in about 0.2–0.3 ms. Do not
attribute those isolated original costs to an expensive algorithm without
further evidence.

The planar candidate loop repeated two pure calculations: it rebuilt a sweep's
start from the preceding endpoint, and recomputed heading sine/cosine after the
motion step had just used the same values for velocity. It now carries forward
the endpoint and shares the freshly computed heading pair. For a complete
84-step candidate, footprint construction drops from 168 to 85 evaluations and
heading sine/cosine pairs from 252 to 85. The feedback-only endpoint estimate
also uses the shared heading pair.

Reuse stays inside the temporary motion model for one decision. There is no
cross-tick plan cache, new search policy, reduced horizon, changed score or
physics adaptation. Only the constructor and `Motion::step` set heading; the
actuator test now checks the reused rotation bit-for-bit against direct
calculation initially and during left/right steering and release at
21/120/240 Hz. The existing actual-vehicle steering comparison remains intact.
All 21,600 per-tick reference sequences on stages 7/17/26 match the hashes listed
in the preceding terrain-rejection qualification, including every published AI,
physics and random-state result. Race agreement stays v103; wire protocol 146.

Initial timing runs overlapped compilation or other diagnostics and are excluded
from the following comparison. A clean sequential before/after pass compiled
and measured each implementation separately, with no other task workload:

| Candidate median thread CPU | Before (µs) | After (µs) |
| --- | ---: | ---: |
| Garden background | 15.7 | 14.3 |
| Garden live steering | 11.6 | 10.3 |
| Stage 26 background | 13.1 | 11.8 |
| Stage 26 live steering | 10.1 | 8.9 |

This is about 9–12% lower median candidate cost. Separate uninstrumented
7,200-tick whole-grid passes gave Garden p99 **1.512 → 1.448 ms**, and stage 26
**2.176 → 2.439 ms**. Those mixed results do not demonstrate that the remaining
whole-tick tails are solved. The latter run also had a 171 ms isolated maximum;
its cause was not captured and is not automatically attributed to the VM.
The 1 ms p99 aspiration remains open despite fewer repeated calculations.

```sh
cargo test --release -p nfm-content --test ai_diagnostics report_recurring_tail_inventory -- --ignored --nocapture
cargo test --release -p nfm-content --test ai_diagnostics report_planning_and_control_distribution -- --ignored --nocapture
cargo test --release -p nfm-content --test ai_diagnostics performance::report_full_grid_tick_distribution -- --ignored --exact --nocapture
```

Validation passes all 609 all-feature simulation unit tests and 36 integration
tests, 39 active AI diagnostics, eight active navigation tests, the three full
reference sequences, and strict sim/content/tools Clippy. No gameplay threshold
or candidate-scoring rule was changed.

## Mixed-traffic repair departures

The Garden report starts six advanced racers in their normal grid positions,
with the human parked outside the field. Only one selected subject begins
with damage: Crab, Nimi or Lead Oxide, at power 40 / damage 70%, or power 98 /
damage 85%. Seed is zero, rates are 21 and 120 Hz, and each episode stops on
its first repair, elimination or 75 seconds. This is a diagnostic matrix, not
an assertion that every damaged start must succeed.

Run it with:

```sh
cargo test -p nfm-content --test ai_diagnostics report_mixed_garden_repairs -- --ignored --nocapture
```

It writes `nfm-garden-repair-{hz}-{subject}-{damage}-seed{seed}.csv` and a matching
`-states.txt` in the system temporary directory. Phase counts distinguish racing,
waiting under a repair objective, power preparation, grounded repair movement and
airborne repair movement. The state trace includes approach/preparation memory;
request and commitment times distinguish noticing damage from acting on it.

The parallel-lane guard previously applied only to checkpoint racing. Resource
movement could steer across an adjacent car while departing for a repair or
power runway. Both now use the same guard, using the observed road tangent to
identify parallel traffic rather than the diagonal direction to the resource.
Racing thresholds, speed policy, combat and physics are unchanged. A component
test reproduces the missing guard, and a live-physics test at both rates verifies
forward progress without crossing a parallel car, unchanged damage and exact
rollback replay.

| Subject / starting power, damage | Before, 120 Hz | After, 120 Hz | After, 21 Hz |
| --- | ---: | ---: | ---: |
| Crab / 40, 70% | repaired 12.37 s | repaired 8.71 s | repaired 11.67 s |
| Crab / 98, 85% | repaired 5.53 s | repaired 5.53 s | repaired 5.19 s |
| Nimi / 40, 70% | repaired 31.09 s | repaired 24.58 s | repaired 15.95 s |
| Nimi / 98, 85% | repaired 5.70 s | repaired 5.70 s | repaired 12.81 s |
| Lead Oxide / 40, 70% | repaired 32.88 s | repaired 32.88 s | repaired 21.48 s |
| Lead Oxide / 98, 85% | wasted 1.31 s | wasted 1.31 s | wasted 1.52 s |

The five successes at each rate do not establish general repair quality. The
21 Hz column is qualification of the candidate, not a paired improvement claim.
All subjects request repair at tick zero. None of these twelve episodes uses an
explicit power prerequisite; some low-power subjects still reach the repair
successfully. At 120 Hz the low-power subjects remain below 80% power throughout
the episode. Their long repair times remain worth investigating.

The urgent Lead commits at tick 13 (120 Hz), steers across the rear quarter of
Nimi, takes its first additional damage at tick 94 and is eliminated at tick
157. Existing forward traffic checks reject a peer behind the diagonal desired
path, and the narrow parallel guard does not cover the whole turning maneuver.
A larger longitudinal window kept this Lead alive but caused other cars to miss
repair runways or abandon approaches; stopping also worsened outcomes. Those
experiments were removed. A subsequent fix needs to evaluate the departure
maneuver against traffic motion, not fit a bigger clearance to this one seed.

Validation: 611 all-feature simulation unit tests and 36 integration tests pass,
as do 39 active content AI diagnostics and eight navigation tests. The isolated
live departure fails against the original traffic code and passes with the shared
guard at both rates, including rollback. Strict sim/content/tools Clippy,
formatting and whitespace checks pass. Race agreement is v104; wire remains 146.

## Resource departures follow predicted steering motion (AI v105)

The initial parallel-lane correction did not cover a car approaching from behind
once the damaged driver had started turning. The urgent Garden trace at 120 Hz
shows why the existing passing-path screen is insufficient here:

| Tick | Lead speed | Speed projected along the target chord | Lead yaw | Actual separation from Nimi | Projected closest separation |
| --- | ---: | ---: | ---: | ---: | ---: |
| 13 | 13.2 | 289 | 0.0° | 514 cm | 486 cm |
| 48 | 50.3 | 289 | 18.3° | 489 cm | 441 cm |
| 72 | 79.2 | 289 | 47.6° | 398 cm | 387 cm |
| 84 | 94.7 | 289 | 61.8° | 321 cm | 321 cm |

These are observations immediately before the corresponding tick, using a
one-second traffic horizon and the configured 356 cm combined preferred gap.
The chord projection assumes instantaneous travel at the planned speed. It
predicts that Lead crosses ahead of Nimi while the real car is still accelerating
and turning. The static parallel guard stops applying beyond 45° yaw, before the
conflict enters that envelope. Source physics then causes contact and damage;
this is an AI forecast limitation, not a physics defect.

The retained correction screens the steering trajectories already being scored
for resource movement. Its own motion includes the existing acceleration,
steering actuator and grip model. Other cars keep their observed velocity.
Each step checks relative swept motion, including peers behind the intended
target chord. A separating initial overlap remains allowed. It uses existing
traffic clearance and bounds its horizon by both the steering forecast and the
configured traffic horizon. No new search, search cadence, safety distance,
physics rule or per-car/stage condition is introduced.

Terrain and traffic remain separate hazards. An early candidate rejected some
21 Hz Crab run-ups because its flat estimate could not model the launch.
Traffic screening now also runs inside the existing full-physics terrain
qualification, using the actual forecast's height. Flying above another car
must not be rejected as an unavoidable ground collision. The explicit physics
steering model shares the screen as well.

This is enabled through the configured Traffic policy for Repair/Power movement.
Ordinary racing retains its previous traffic policy. Intentional attack targets
and favorable exchanges retain their existing exemptions. The screen is derived
from the tick's immutable observations; no wall-clock result or new asynchronous
state enters rollback.

The paired matrix uses seeds 0–4, six healthy-or-damaged bot slots, three subjects,
two starting conditions and two rates: 60 episodes per version. Only the subject
begins damaged. Before is e678e15; after includes trajectory screening and terrain
qualification. The [complete paired rows](measurements/ai-repair-traffic-2026-11-15.csv)
include failures as well as successes:

| Rate | Repairs before | Repairs after |
| --- | ---: | ---: |
| 21 Hz | 25/30 | 30/30 |
| 120 Hz | 23/30 | 29/30 |

Urgent Lead changes from wasted in all five seeds at both rates to repaired in
all five. Median repair time is 5.86 s at 21 Hz and 18.93 s at 120 Hz. Low-power
Nimi at 120 Hz changes from four successes (27.36 s median among successes) to
five (11.03 s median). These figures describe this matrix, not general success
probabilities or a requirement for identical trajectories between rates.

The tradeoffs remain visible. Crab's urgent repair is slower (21 Hz median
5.19 → 9.29 s; 120 Hz 5.44 → 6.35 s). Low-power Lead at 120 Hz still repairs in
four of five seeds, but the failed seed changes: seed 0 now abandons its first
approach after two seconds without entry-distance progress and is later wasted;
seed 2 now succeeds. A repair can still suffer contact and need another approach.
Do not interpret surviving the opening as a collision-free departure or a complete
solution to repair strategy.

Reproduction commands:

```sh
cargo test -p nfm-content --test ai_diagnostics report_urgent_departure_traffic -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_mixed_garden_repair_seeds -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics urgent_garden_departure_survives
```

The active urgent-departure regression fails against the original traffic code
at 21 Hz tick 32. It requires survival through an actual repair at both rates
and restores/replays the opening second against the complete snapshot. Component
coverage includes crossing motion behind the static window, segment interiors,
vertical separation and separating versus deepening an initial overlap.

Race agreement advances to v105; wire protocol remains 146. Physics is unchanged.

Release timing uses the existing four-stage, six-bot, 60-second-per-stage report,
run sequentially before and after. It collects 7,200 uninstrumented ticks per
stage and separately checks that instrumented replay has exactly the same final
state. These versions choose different inputs, so this is an aggregate cost
check, not an identical-work microbenchmark or a portable frame budget.

| Stage | Median before → after | p99 before → after |
| --- | ---: | ---: |
| 1 | 0.060 → 0.067 ms | 0.874 → 0.808 ms |
| 7 | 0.185 → 0.200 ms | 1.151 → 1.182 ms |
| 17 | 0.198 → 0.191 ms | 1.364 → 1.519 ms |
| 26 | 0.220 → 0.197 ms | 1.797 → 1.885 ms |

The [timing rows](measurements/ai-repair-traffic-performance-2026-11-15.csv)
retain every phase, including maxima. Medians and tails are mixed; this change
is not a performance optimization. Stage 1 retains about 304 active-bot seconds
in both versions; the other stages retain all 360. The candidate run contains
an isolated 49 ms maximum on stage 17, versus 25 ms before. This report alone
cannot attribute an individual outlier to AI computation or host scheduling.

```sh
cargo test --release -p nfm-content --test ai_diagnostics performance::report_full_grid_tick_distribution -- --ignored --exact --nocapture --test-threads=1
```

A second run of the same compiled release binary reproduces each final state,
but not the 49 ms stage-17 maximum: that stage's p99/max are 1.229/22.157 ms.
A 40.590 ms maximum appears on stage 26 instead. The repeat's p99 values across
stages 1/7/17/26 are 0.705/0.969/1.229/1.592 ms. Those observations remain in the
CSV as `after_repeat`; they do not establish a cause for scheduling tails.

Validation: 614 all-feature simulation unit tests, 36 integration tests, 40 active
content AI diagnostics and eight navigation tests pass. The release report's
instrumented replays match every final car/RNG state. Strict sim/content/tools
Clippy, rustfmt and whitespace checks pass. The sixty final repair episodes
include the configured-horizon and vertical-motion checks.

## Repair progress follows the selected obstacle route (AI v106)

The remaining low-power Lead failure in the five-seed Garden matrix was a
progress-measurement error. At 120 Hz it committed to repair on tick 841,
selected corners around a wall, and abandoned the approach on tick 1081. The
no-progress guard measured direct distance to the runway entry, which initially
increases while driving toward those corners.

A counterfactual changed only that subject's `no_progress_ms` from 2,000 to
10,000 in a diagnostic profile. It continued the same route and repaired on
tick 2151 (17.925 s), without changing physics, power or navigation. The retained
fix reaches that same repair with the original 2,000 ms setting.

Driving now supplies a read-only estimate of the remaining selected route:
current position → first obstacle corner → second corner → approach destination.
With no obstacle detour it uses the direct ground distance. It reads existing
waypoint memory and performs no path search. Only the current goal owner may
consume its driving progress; stale goal/leg ownership produces no estimate.
Temporary traffic steering aims do not replace the underlying static route.

Alignment initializes its best-distance score from the first owned route,
instead of initializing it from the shorter chord before navigation has run.
A brief unsupported interval cannot mix direct distance into the routed score.
The stall clock still advances without a route, and replanning or circling
without beating the best distance still expires. The existing half-radius
progress threshold, two-second no-progress setting and run-up/flight execution
window are unchanged. No new rollback state or configuration setting is added.

The active Garden regression fails against c7a2b0e when Lead is wasted at tick
2242. It now repairs at both 21 and 120 Hz and exactly replays snapshots across
the obstacle detour. Component tests separately cover increasing chord distance
while routed distance decreases, stale navigation ownership, brief missing
routes, permanently missing routes, and looping estimates that never improve.

| Qualification | Before | After |
| --- | ---: | ---: |
| Mixed Garden, 21 Hz, five seeds | 30/30 repairs | 30/30 repairs |
| Mixed Garden, 120 Hz, five seeds | 29/30 repairs | 30/30 repairs |
| Solo urgent repairs, stock stages 3/7/17, 120 Hz | 24/24 repairs | 24/24 repairs |

The broader cases use Tornado, Crab, Nimi and Lead, starting power 40/98 and
85% damage. All except low-power Nimi on stage 3 retain their previous repair
times; that case improves from 50.608 s to 28.833 s. These are capability samples,
not a qualification of every lineup or strategic decision. Complete paired
[Garden rows](measurements/ai-repair-progress-2026-11-16.csv) and
[broader-track rows](measurements/ai-repair-progress-tracks-2026-11-16.csv) retain
outcomes and durations. Garden episodes allow 75 seconds; the broader solo
report allows 60 seconds.

```sh
cargo test -p nfm-content --test ai_diagnostics low_power_garden_repair_completes
cargo test -p nfm-content --test ai_diagnostics report_low_power_repair_alignment -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_mixed_garden_repair_seeds -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_urgent_repair_capability -- --ignored --nocapture
```

The timeout counterfactual writes `nfm-repair-alignment-{window}.csv` and matching
`-states.txt` files in the system temporary directory. It records canonical
attitude, actual support/motion, controls and the repair/obstacle memory around
the problematic alignment. The larger timeout is confined to that report.

Race agreement is v106; wire protocol remains 146. Physics and AI cadence are
unchanged.

Validation: 616 all-feature simulation unit tests, 36 integration tests, 41 active
AI diagnostics and eight navigation tests pass, with strict sim/content/tools
Clippy, rustfmt and whitespace checks. The sixty-case Garden matrix was repeated
after the goal-ownership check and attempt-initialization refactor; every outcome
and duration is unchanged.

Concurrent tests exposed a separate instrumentation issue: scoped tracing capture
could observe hundreds of checked-command reuse events without collecting any
forecast spans. Isolated execution captured those spans. The active
instrumentation assertions now run in fresh instances of the same test binary,
filtered to the exact test. The harness verifies both child success and an entry
marker so a zero-test invocation cannot pass silently. Existing count limits,
coverage checks and full-state replay assertions remain unchanged. Two further
concurrent diagnostic-suite runs passed. This isolation is confined to tests;
normal simulation tests and runtime AI workers remain concurrent. Run ignored
profiling reports individually by full test name with `--exact --test-threads=1`.
