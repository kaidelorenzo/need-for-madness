# Repair phase investigation

## Airborne plan handoff and checkpoint corrections, driver v57

Installing a background stunt decision previously copied its maneuver but omitted
its lift requirement and selected control duration. The fast controller could
therefore start a rotation without the airtime used by the planner's estimate,
or retain a different timeout. Installation now preserves both. The live
controller still recomputes the target from the application pose and performs
normal feedback; no physics or artificial flight impulse changes.

Brief airborne navigation corrections now check the required checkpoint opening
as well as wall clearance and landing progress. The fixed-pose trajectory is
linear horizontally before and after input release, so crossings are analytic.
They use the gate's actual X/Z plane and the same lateral/vertical opening as
production checkpoint collection. Authored route direction remains advisory;
a diagonal approach does not rotate the collection plane. A valid collection
is not invalidated by a later return across that plane. Other circuit legs and
repair/combat objectives retain their existing behavior.

Component tests cover input release, reversed horizontal travel, overflying a
gate, lateral misses, useful forward-only correction and a diagonal authored
approach. Controller regressions check actual installed lift inputs and selected
duration, and show that an otherwise attractive boost is rejected when it misses
a required gate. Both controller regressions fail with their runtime fixes
removed. Existing real-track award, repair and GGRS replay controls remain the
behavioral checks; an analytic path is not a full-physics safety certificate.

### Real-track checks

All eight 45-second Stage 1/Garden power controls at 21/120 Hz retain zero time
below 80%. The release urgent-repair matrix completes 18/18 repairs (initial
85% damage, 40 or 98 power, three cars on stages 3/7/17). The active 34-scenario
AI suite includes real awards, repairs and GGRS replay; 543 simulation unit tests
and strict Clippy also pass.

The 120 Hz Garden Tornado sample changes from 1,739 to 1,308 damage, but retains
four checkpoint collections and reduces protected-time fraction from 77.7% to
51.5%. Its mean power drops from 95.49 to 92.88. Other seven power rows retain
their previous trajectory outcomes to the reported precision. Preserve this
tradeoff: the handoff correction establishes a valid control contract, not a
claim that every resulting racing line is better.

See [power rows](measurements/ai-power-maintenance-v57.csv) and
[repair rows](measurements/ai-urgent-repairs-v57.csv) and
[measurement context](measurements/ai-airborne-control-v57.json).

A separate [release full-grid sample](measurements/ai-full-grid-v57.csv) runs
7,200 unpaced ticks on each of stages 1/7/17/26, followed by a separately traced
same-state replay. Whole-tick p99 ranges from 1.27 to 3.36 ms; individual maxima
reach 22.41 ms. It does not establish a 1 ms tail target or compare identical
pre/post race paths. Garden loses one bot, so its all-bots-active distribution
and active counts are recorded alongside whole-run timings. In the traced
replay, ground-clearance work remains a visible tail source. No measurement
influences deterministic planning, and these are simulation timings, not FPS.

### Broader corridor experiment, not shipped

A streaming model composed one-axis stunt control intervals, timed lift and
neutral/lifted landing arcs without full vehicle rollouts. Some Garden runs
avoided every sampled impact, but one 120 Hz Tornado run missed checkpoint 2 and
circled before returning, spending 18.9% of its 45 seconds below 80% power.
A clear touchdown alone did not preserve the subsequent gate approach. Adding
unsteered run-out qualification or increasing protection-renewal aggressiveness
moved the failures to other jumps/cars rather than establishing a reliable policy.

That larger model, its timed-lift state and its profile changes are not in the
runtime. These results are not grounds for weakening the power contract. The
next useful case is a short landing-to-gate reproduction that includes lateral
momentum and the fast grounded steering controller. Keep collision avoidance,
reward completion and checkpoint passage as separately observable outcomes.

## Finite-wall and forecast-control qualification, driver v56

The captured v55 Garden run-up starts at frame 586, with Lead Oxide near
(-22010, 10323), heading about -59 degrees. The desired lane lies at z=10150.
A flat, comfort-inflated ray first reports side tracker 261. The full movement
forecast approaches safely but its extra body-center radius sweep rejects a
later segment near tracker 263. That sweep hits the enclosing volume even
though each source contact anchor either stays in front of the finite face or
is already behind it. This is an AI query mismatch, not a new Java physics bug.

### Changes and boundaries

- Flat and full clearance qualification now sweep the source contact anchors.
  Full forecasts reuse the existing rigid-anchor constructor through a read-only
  accessor. They continue rejecting actual wall contact, added damage,
  destruction and capsizing. The anchor sweeps still detect a thin wall crossed
  between observations; no tracker is exempted and ramps are not made permeable.
- Flat feedback refreshes the predicted steering actuator and horizontal velocity
  along with position, heading and speed. Previously the latter two observations
  stayed at their initial values while the private motion model advanced.
- Checked commands pursue the current anchored segment rather than weakly aiming
  at a distant endpoint. The transient driving plan retains its existing goal
  kind so the forecast can distinguish race guidance from a resource approach.
  Race previews still have to collect the actual checkpoint, using the existing
  passage/rules query in both models. Repair detours are not rejected merely for
  crossing a checkpoint's infinite plane. Resource commands reach their current
  launch/destination before switching to the onward segment.

The live staging policy is unchanged. An attempted change to its fixed preview
point affected Nimi's repair takeoff; the baseline comparison showed that the
point intentionally stays anchored while the lane is being captured. Only the
forecast's segment pursuit is changed. Broad always-on checkpoint rejection was
also inappropriate for repair detours; qualification now retains intent rather
than inferring it from a path's shape. No steering coefficients, reward values,
physics timing, networking policy, or per-car/stage exceptions are introduced.

### Evidence

Component cases cover a false enclosing-radius contact, a real thin-wall
crossing, matching flat/full back-side clearance, cross-track correction before
a distant destination, reaching a crest before turning to repair, continuing
past a path corner, and role-aware checkpoint passage. The original physical
Garden run-up is stored in `crates/nfm-content/tests/fixtures/lead-garden-runup-21.toml`; its
regression uses fresh AI and clocks, records source provenance, and verifies
actual takeoff and a banked full-power award through repeated GGRS rollback.

The eight 45-second normal-racing samples now all record exactly zero ticks
below 80% of authored maximum power. This includes the previously unresolved
21 Hz Garden Lead case. Higher power does not imply every other outcome improves:
Garden pace, protection time and damage still vary, and those rows are retained
rather than used to tune contact geometry back toward a previous trajectory.

| Garden control | Below 80%, v55 → v56 | Checkpoints | Damage at 45 s |
| --- | --- | --- | --- |
| Tornado, 21 Hz | 0% → 0% | 5 → 4 | 982 → 1025 |
| Lead Oxide, 21 Hz | 12.9% → 0% | 5 → 5 | 3618 → 3998 |
| Tornado, 120 Hz | 0% → 0% | 4 → 4 | 1487 → 1739 |
| Lead Oxide, 120 Hz | 0% → 0% | 6 → 5 | 782 → 2333 |

Stage 1's power, checkpoint and damage rows are unchanged. The original first-repair
controls remain green at both rates, and the release urgent matrix completes
18/18 actual repairs within 60 seconds. See [power rows](measurements/ai-power-maintenance-v56-2026-11-12.csv),
[repair rows](measurements/ai-urgent-repairs-v56-2026-11-12.csv) and
[measurement context](measurements/ai-repair-power-v56-2026-11-12.json).

The component footprint and pursuit regressions fail when their old behavior is
restored. The captured Garden award/replay regression also fails with the old
clearance implementation. Restoring stale flat-model observations makes the
normal-run contract fail on Garden Lead at 21 Hz (148 low-power ticks). None of
these checks depends on matching an old race's exact trajectory.

A brief [release cost sample](measurements/ai-goal-query-cost-v56-2026-11-12.csv)
replays four post-change states five times each, comparing complete resulting
snapshots. Medians range from 0.026 to 0.686 ms, with individual maxima up to
3.625 ms. Builds were finished before measurement. The samples are too small
for a tail-latency claim and do not compare identical pre/post trajectories.
No wall-clock value influences a decision.


## Partial navigation-loop qualification, driver v55

The 21 Hz Stage 1 Lead Oxide failure is a trick-selection bug, not an unavoidable
jump gap. The second jump starts at tick 251 with 91.43 power. Its first roll
returns upright near tick 278, already covering the full-power objective.
The navigation layer then requests another roll. No complete maneuver fits,
but the partial-scoring fallback accepts it because the resource goal is
already satisfied. That fallback estimates time to cross a scoring threshold;
the live controller still attempts a full rotation. The car reaches the landing
margin mid-roll, lands overturned, and loses its award. The observed maximum
absolute source roll travel is approximately 1,029 degrees.

The fix requires a **missing resource reward** before admitting an incomplete
scoring maneuver. Partial tricks remain available when they close a real power
or protection deficit. Complete qualified navigation loops remain available.
No airtime, rotation speed, reward, physics coefficient or per-car rule changes.
The same jump now records about 365 degrees of roll travel, lands without
additional damage and receives an actual 98-power/protection award at tick 315.

Two regressions distinguish these contracts: a component test rejects the
unneeded partial candidate while retaining complete navigation and useful
partial rewards; a real Stage 1 jump banks the award and compares complete
states through GGRS rollback. Both fail with the old qualification restored.
The normal-racing contract now covers seven known jump-equipped scenarios at
21/120 Hz, requiring exactly zero ticks below 80% and retained checkpoint progress.

| Control | Below 80%, v54 → v55 | Checkpoints | Damage at 45 s |
| --- | --- | --- | --- |
| Stage 1 Tornado, 21 Hz | 11.5% → 0% | 4 → 5 | 182 → 0 |
| Stage 1 Lead Oxide, 21 Hz | 29.8% → 0% | 4 → 5 | 0 → 0 |
| Garden Tornado, 21 Hz | 0% → 0% | 4 → 5 | 2258 → 982 |
| Garden Lead Oxide, 21 Hz | 12.9% → 12.9% | 5 → 5 | 3618 → 3618 |

See [power measurements](measurements/ai-power-maintenance-v55-2026-11-11.csv)
and [measurement context](measurements/ai-repair-power-v55-2026-11-11.json).
The release urgent-repair matrix retains [18/18 actual repairs](measurements/ai-urgent-repairs-v55-2026-11-11.csv).

All four 120 Hz controls retain zero time below 80%. Stage 1 Tornado additionally
improves from four to five checkpoints. These are short deterministic samples,
not a guarantee for other seeds, traffic or arbitrary tracks.

### Remaining Garden approach

Lead Oxide's 21 Hz short ramp is selected at tick 556, with entry near
(-25016, 10150) and exit near (-16935, 10150). Its lane is captured near tick 588,
but the car later moves to z≈11304 while passing the ramp. An obstacle detour
through z≈11341 appears during the approach; the trace does **not** establish
that the obstacle is false. This case needs a short ground-route/clearance
reproduction that identifies the blocking geometry and steering transitions.
It is not classified as a long gap between usable jumps.

Broader experiments that suppressed all additional navigation rolls also
removed useful maneuvers. A bank-limit experiment did not change the failing
jump. Keeping the explicit ramp goal throughout a captured lane changed approach
and obstacle behavior without isolating this miss. Those changes are not shipped;
the candidate-qualification error above is the demonstrated runtime correction.


## Power maintenance, driver v54

The objective is zero **avoidable** time below 80% of authored maximum power
(78.4 of 98). Long gaps between usable jumps are a legitimate exception. A
missed ramp or an undersized trick is not such an exception. The four fixed
45-second 120 Hz racing controls now stay above the threshold throughout.

Three shared decisions changed; physics and source rewards did not:

- Reward estimation uses the controller's existing 15-degree completion band.
  A roll completed at 345 degrees pays 14.375, not the ideal full roll's 15.
  At 83.4 power that distinction determines whether the strict overflow needed
  for protection actually occurs. Future roll/pitch promises also exclude
  uncontrolled yaw, which can unwind before landing; real yaw awards remain.
- On-route opportunities can be selected before a low-power deficit develops,
  while a selected power task aims to renew the normal source protection
  countdown. Reserve-disabled configurations remain respected. An already
  extended protection countdown does not make protected attackers abandon combat.
- Launch alignment follows the intended racing line, rather than projecting a
  displaced car's sideways position onto the ramp. Previously that projection
  could produce an edge flight rejected for an obstacle even while the racing
  lane was usable. The same visible-runup, footprint, checkpoint, climb-length
  and flight-clearance checks remain. No extra path or vehicle search is added.

The first reward correction alone removes Garden Lead Oxide's low-power
exposure. The alignment correction resolves the remaining normal-run Tornado
case while improving checkpoint progress and damage in these controls.

| 120 Hz Garden control | Below 80%, v53 → v54 | Protected time | Checkpoints | Damage |
| --- | --- | --- | --- | --- |
| Tornado Shark | 6.8% → 0% | 45.2% → 77.7% | 3 → 4 | 1775 → 1487 |
| Lead Oxide | 12.5% → 0% | 47.0% → 76.4% | 5 → 6 | 2229 → 782 |

Stage 1 remains at zero below 80% for both cars, with unchanged progress and
zero damage. The [measurements](measurements/ai-power-maintenance-v54-2026-11-11.csv)
also retain 21 Hz results: Stage 1 Tornado/Lead spend 11.5%/29.8% below 80%;
Garden Tornado/Lead spend 0%/12.9%. Those cases remain open, rather than being
classified as unavoidable without a phase trace.

The [v53 same-harness baseline](measurements/ai-power-maintenance-v53-both-rates-2026-11-11.csv)
confirms mixed 21 Hz behavior: Stage 1 Tornado's below-80 fraction goes from
8.9% to 11.5%, Lead stays at 29.8%, Garden Tornado improves from 11.0% to 0%,
and Garden Lead worsens from 9.5% to 12.9%. Garden checkpoint counts change
5→4 and 6→5; damage changes 672→2258 and 1023→3618 respectively. These are
retained tradeoffs requiring further investigation, not a reason to infer
that the shared alignment/reward mechanisms are incorrect.

The release urgent-repair matrix remains 18/18 within 60 seconds. See the
[v54 repair rows](measurements/ai-urgent-repairs-v54-2026-11-11.csv) and
[measurement context](measurements/ai-repair-power-v54-2026-11-11.json).

A lift-aware admission experiment did not change that result. Routed fallback
queries admitted different flights and did not consistently improve both cars;
they are not shipped. Neither the roll controller nor the physics engine is
replaced by this change.

Active coverage includes completion-band/yaw reward sizing, the four ordinary
racing controls, and a flat jump-free stretch that really loses power below
80% at both 21 and 120 Hz. Existing actual-award, first-repair and GGRS replay
checks remain in place. These deterministic samples do not establish a universal
power-maintenance guarantee under traffic or across seeds.

## Repair capability and power follow-up, driver v53

The two remaining v52 cases now repair through ordinary inputs: low-power Nimi
on stage 3 in 30.4 seconds, and initially full-power Tornado on stage 7 in
20.9 seconds in the final runs. The same
18-case release matrix completes all eighteen repairs within its 60-second
observation window. The new regression restores each original grid state at
21 and 120 Hz and compares complete state through repeated GGRS rollback.
The existing first-attempt Garden and stage-7 Crab controls remain active.
See the [v53 measurements](measurements/ai-repair-power-v53-2026-11-11.json).

### What changed

- Alignment now limits speed by distance to the runway entry and the existing
  steering-response estimate. The limit ends when the launch lane is captured.
  The source steering denominator determines the minimum-radius turning speed;
  no car ID, track ID, tuned entry radius or longer rollout is involved. This
  fixes Tornado's stage-7 overshoot without globally changing corner preview.
- Repair prediction uses the real body-center ring envelope, including its thin
  horizontal slab and source integer-cell radial test. Car radius never expands
  the trigger. A bounded search inside the analytically intersected slab avoids
  rejecting a valid crossing just because the closest point to its center lies
  outside the slab. The race rule itself is unchanged.
- A low flight moving away below the repair's vertical envelope is recorded as
  a capability shortfall. Checkpoint progress alone does not clear it; a real
  power gain can. Repair preparation retains its full-power task after a partial
  award, but may resume a newly feasible ring without requiring full power.
- The stunt estimate already includes both opposing actuator channels. Requiring
  nearly zero angular rate before allowing that estimate excluded moving
  takeoffs. Attitude, maneuver-time and landing-margin checks remain.
- Rising takeoffs may prepare lift below the minimum maneuver clearance. A
  qualified maneuver waiting for that clearance holds its intended lift or
  attitude correction, rather than starting unrelated lateral landing guidance.
  The minimum height for actually starting the maneuver remains unchanged.
- The shared tangent launch estimate requires a supported climb at least as long
  as the authored axle span, measured along the three-dimensional support path.
  A 58 cm sloped prop was previously admitted for a 264 cm wheelbase. Short
  kickers remain physical objects; this restricts an unreliable AI estimate,
  not collision or takeoff behavior.

Nimi's first low-power stage-3 launch is real, but below the repair. Its measured
upward speed was about 73 authored units per update against an ideal tangent
estimate around 111. This is why blindly repeating the same admission did not
help. No coefficient was fitted to that discrepancy. Actual failed-flight
feedback and power-building inputs handle it instead. An attempted cancellation
based solely on a takeoff estimate also rejected flights that really repair;
it is not shipped. Global preview/alignment changes likewise did not provide a
consistent navigation improvement; the narrower alignment-speed policy is used.

### Ordinary power maintenance

Urgent repair success is separate from normal racing. Fixed 45-second runs use
one advanced racer, seed 0, 120 Hz and no injected damage. Fractions below 80%
of maximum power (98) and checkpoint counts are:

| Stage / car | v52 below 80% | v53 below 80% | Checkpoints v52 → v53 |
| --- | ---: | ---: | ---: |
| 1 / Tornado | 8.9% | 0.0% | 5 → 4 |
| 1 / Lead Oxide | 0.0% | 0.0% | 5 → 5 |
| 17 / Tornado | 26.5% | 6.8% | 5 → 3 |
| 17 / Lead Oxide | 24.5% | 12.5% | 5 → 5 |

The data retains mean power, below-90% exposure, protection time and damage too.
This is a power-exposure improvement, not a universal racing improvement.
Tornado's checkpoint counts are worse. Stage-1 Tornado's mean power is almost
unchanged and its protected fraction falls from 58.7% to 43.2%. Longer powered
flights and their return to checkpoint collection need further investigation.
Garden Lead Oxide's damage is 2,229 against 2,188 previously; Garden Tornado's
is 1,775 against 1,450. These are isolated deterministic examples, not population
performance or hardware timing claims.

The detailed power trace distinguishes three cases:

1. Landing can renew protection while power stays at 98. Award observations must
   include reserve increases, not just increases in the power number.
2. Some small jumps cannot fit a completed maneuver plus the configured landing
   margin. The component trace of Lead Oxide's late second takeoff found a
   1.12-second neutral window; a full roll takes about 1.19 seconds before its
   margin. Available partial rewards do not meet the resource goal. This remains
   an honest opportunity limit, not a reason to grant power or force an unsafe
   incomplete rotation.
3. Other small jumps lose their lift opportunity before the old low-clearance
   guard lets them act. The Garden short-ramp regression now requires the award
   from that specific flight, not a later unrelated jump: actual power 98 and
   renewed protection, with full-state rollback. Both the low-clearance component
   test and that real-flight test fail with the old takeoff controller and pass
   with the new one.

All decisions use existing bounded geometry/motion estimates and live feedback.
No new full-vehicle search, background work, physics change, damage/power bonus or
staggering is added. AI agreement advances to driver v53. Validation passes 530 simulation tests,
31 AI diagnostic tests, seven navigation tests, formatting and strict workspace
Clippy. One captured landing
now incurs 80 hit units (about 1% of that car's health); its regression uses the
profile's existing 2% landing-damage budget instead of the previous incidental
zero-hit pose, while retaining upright landing, actual reward and exact replay.

```sh
cargo test -p nfm-sim rising_takeoff_can_prepare_lift
cargo test -p nfm-sim failed_flight_needs_new_capability
cargo test -p nfm-content --test ai_diagnostics failed_launches_can_build_power
cargo test -p nfm-content --test ai_diagnostics a_short_power_launch
cargo test --release -p nfm-content --test ai_diagnostics report_urgent_repair_capability -- --ignored --nocapture
cargo test --release -p nfm-content --test ai_diagnostics report_power_maintenance -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_power_maintenance_decisions -- --ignored --nocapture
```


## Launch staging, driver v52

An 18-case urgent-repair study separates earlier strategic waiting from execution.
It uses stages 3, 7 and 17, Tornado Shark/La Vita Crab/Nimi, starting power 40/98,
85% damage, 120 Hz and the ordinary six-tick planning interval. There is one
advanced racer, a parked human away from the grid, seed 0 and 15 laps. Observation
ends at the first real repair, elimination or 60 seconds. It supplies no abilities,
health or power beyond the declared initial conditions.

These are asset IDs: 3 is Do The Snake Dance, 7 is When In Danger Just Chill Out,
and 17 is The Garden of the King (NFM 2 campaign stage 7).

All six Stage 7 cases originally selected repairs but failed to heal within the
minute. The Crab trace isolates a ground-entry problem: at tick 1164 it is still
465 cm beside the ramp center, travelling diagonally across it. It enters the
usable lane near the crest at tick 1176, at ground height, having missed the
climb. This is not a failure to recognize damage or choose a repair objective.

The launch query used a speed-derived nominal turning radius, without accounting
for the current heading or tyre motion. It also allowed the closest join anywhere
between that nominal entry and the slope base. The nominal run-up could be too
short for the required turn, and the join could shorten it further. The shared
query now reserves a staging estimate
from the existing wheel/yaw turn time and component-wise grip alignment time,
converted to distance at the car's travel speed. The query can still choose a
different lateral join when the nominal point is blocked. A fully reserved run-up
is represented as a line segment, not a degenerate four-point polygon.

The existing nominal turning-radius floor remains. No new tuned distance,
prediction horizon, simulation search, per-car/stage policy, physics change or
blanket full-power requirement is introduced. These estimates assume available
grip and steady travel; they do not certify successful driving. Both repair and
power launch queries share the correction. AI agreement advances to driver v52.

Repairs within the observation window improve from **11/18 to 16/18**:

| Stage / car / starting power | v51 actual repair, s | v52 actual repair, s |
| --- | ---: | ---: |
| 7 / Tornado / 40 | Not within 60 | 14.92 |
| 7 / Crab / 40 | Not within 60 | 13.23 |
| 7 / Crab / 98 | Not within 60 | 11.17 |
| 7 / Nimi / 40 | Not within 60 | 15.15 |
| 7 / Nimi / 98 | Not within 60 | 12.09 |
| 17 / Nimi / 40 | 31.65 | 7.19 |
| 17 / Nimi / 98 | 20.09 | 5.55 |

Low-power Nimi on stage 3 and initially full-power Tornado on stage 7 remain
unresolved. Nimi's stage-3 time below 80/90% power gets worse in this bounded
study; the staging correction is not sufficient for that approach. A high-power
start does not mean the Tornado still has full power when it chooses its repair.
These need their own admission/entry/flight traces, not a global demand to refill
power before every repair. The already working Garden Crab/Tornado fixtures
continue to heal, and all previously successful matrix cases remain successful.

Normal racing power maintenance is **mixed**, measured separately over a fixed
45 seconds without injected damage. Below-80% active-time fractions are:

| Stage / car | v51 | v52 |
| --- | ---: | ---: |
| 1 / Tornado | 0.000 | 0.089 |
| 1 / Lead Oxide | 0.000 | 0.000 |
| 17 / Tornado | 0.516 | 0.265 |
| 17 / Lead Oxide | 0.120 | 0.245 |

All four retain the same checkpoint count at the observation endpoint. This
does not establish equal trajectories, universal power maintenance or traffic
reliability. The repair study's power-exposure durations end earlier when a car
repairs earlier; compare those as time spent waiting for a repair, not as a
fixed-duration racing power benchmark.

A small geometry test reproduces the discarded staging distance with opposing
heading and separately with opposite tyre motion despite an aligned chassis.
It also verifies a blocked center can use the rest of the staging line. Two
real-track scenarios require the first committed approach to restore health,
with full-state GGRS replay throughout at both 21 and 120 Hz. Validation passes
525 simulation tests, 29 AI diagnostic tests, seven navigation tests and strict
workspace Clippy.
Restoring the previous launch query makes the new first-attempt regression fail
before the repair award; restoring the correction makes it pass again.

```sh
cargo test -p nfm-sim an_opposing_approach_cannot
cargo test -p nfm-content --test ai_diagnostics urgent_repair_runups
cargo test --release -p nfm-content --test ai_diagnostics report_urgent_repair_capability -- --ignored --nocapture --test-threads=1
cargo test --release -p nfm-content --test ai_diagnostics report_stage_seven_repair_runup -- --ignored --nocapture --test-threads=1
```

See [all repair/power-exposure records](measurements/ai-urgent-repairs-2026-11-11.csv),
[fixed-duration power controls](measurements/ai-repair-power-control-2026-11-11.csv)
and [methodology](measurements/ai-repair-staging-2026-11-11.json).

## Earlier approach and handoff investigations

Drivers v46–v47 break the Garden failures into approach commitment, ground alignment,
launch handoff and ring interception. Tests use real stage 17 geometry, normal
inputs, 85% starting damage and starting power 40 or 98. The human car is moved
off the grid. No physics, health or power bonuses are supplied.

## Reproduced decision bugs

- **Urgent repair oscillation.** A feasible repair could select optional power
  preparation, then the next tick's urgent override selected repair again. The
  repeated replacement moved its entry/origin and reset its timer. Urgent,
  already-admitted repairs now skip optional preparation, consistently with the
  existing override. A two-second regression requires an anchored repair task
  and exact full-state rollback replay; it fails before this change.
- **Attempt clock owned the wrong phase.** The six-second execution window was
  spent travelling to the entry. Alignment now uses its existing monotonically
  improving-distance/no-progress guard; the bounded window starts on committed
  run-up/flight execution. Its duration is unchanged.
- **Crest crossing mistaken for a missed launch.** The missed-runway test ran
  before launch completion, and completion required an unsupported tick. Final
  wheel/settling support can remain latched at the crest, discarding a valid
  repair just before takeoff. Spatial completion (selected crest, actual surface
  span and sufficient height) now runs before missed-runway classification.
  Unrelated hops and passes below/outside the crest still do not qualify.

The aligned low-power Tornado case still failed after the clock change alone;
the launch-handoff correction was also necessary. With both, all four aligned
handoffs restore health through the actual ring rule.

## Ground path following

The driving trace shows chassis heading improving while sideways tyre velocity
still carries the car outside the launch lane. A distant crest target makes the
return to the centerline too shallow. Resource paths now use a local pursuit
point on their anchored incoming/outgoing segments, with the existing preview
distance and wall visibility check. The actual arrival corner remains unchanged
for planning identity and prediction. Required race gates retain their separate
navigation. There is no larger prediction search or new per-car/track rule.

Driver v47 makes three further changes:

- Resource steering evaluates the same refined pursuit point as the follower.
  The old predictor penalized leaving the original incoming segment even when
  rounding that advisory corner was the requested maneuver. Real race gates
  keep their separate arrival/crossing rules.
- Before a bend, preview reserves the existing source wheel/yaw response time
  plus component-wise tyre-velocity alignment time. After the bend it returns
  to local segment pursuit. Chassis heading alone does not establish alignment.
  The tyre estimate is checked against real flat-asphalt settling. There is no
  longer simulation horizon, extra candidate grid or per-model rule.
- Material observations now match the solver: bare ground is class 1 (75%
  grip), not asphalt. Material is chosen by horizontal tracker coverage and
  authored order, independently of supporting height. Predictions update it
  along their motion rather than freezing the starting material. A static
  material index and a bounded query window reuse the existing cell utility;
  per-step queries do not rescan the whole track. Boundary and overlapping
  local/giant-patch tests compare it against the source lookup. The source
  lookup was extracted without changing its logic.

A valid crest handoff also distinguishes the radius-eroded planning lane from
its underlying ramp span. Removing the same geometric erosion for the handoff
allows a real launch near an edge; it does not authorize launching from outside
the actual surface. Unit cases retain those boundaries.

An attempted residual-drift terminal cost did not consistently fix alignment
and is not shipped. Extending run-up length alone was also insufficient.

## Historical qualification (driver v47)

| Start | Original grid, actual repair | First attempt |
| --- | --- | --- |
| Crab, power 40 | About 6.3 seconds | Completes |
| Crab, power 98 | About 5.1 seconds | Completes |
| Tornado, power 40 | About 21.8 seconds | Still misses the narrow ramp sideways |
| Tornado, power 98 | About 5.6 seconds | Completes |

Driver v46 recorded about 49/52 seconds for the two low-power cases and no repair
within a minute for either high-power case. Correcting material prediction
exposed a low-power Tornado miss that an earlier, less accurate four-case run
had hidden; that earlier first-attempt result is not the current qualification.

The counterfactual preserves recorded power, speed, damage and AI memory. It
centers the car at the selected entry and aligns heading, steering and horizontal
velocity with that runway. It is a test fixture, not game behavior. All four then
heal about 1–1.3 seconds after handoff. This isolates navigation from flight capability.
All four full-grid scenarios now require actual health restoration within the
original minute and compare complete state against GGRS replay on every tick.
Three also require completing the first committed approach without abandoning
it. The fourth first-attempt test is explicitly ignored as a known regression
target, not weakened to accept a retry.

Low-power Tornado departs through the ramp's side before its top. The planner
currently sees ground beside the ramp as safe but does not receive a required
launch passage/width constraint. That is the next navigation gap; forcing a
crest handoff after missing the surface would hide it. Some nearby launches also
need better late-flight correction. No tested success establishes general repair
reliability on arbitrary tracks, seeds or damage/traffic conditions.

```sh
cargo test -p nfm-sim garden_racers_complete_selected_repair
cargo test -p nfm-sim urgent_feasible_repair
cargo test -p nfm-sim aligned_repair_handoffs
cargo test -p nfm-content navigates_to_the_garden_repair
cargo test -p nfm-sim report_garden_repair_entry -- --ignored --nocapture
cargo test -p nfm-sim report_aligned_garden_repair_handoff -- --ignored --nocapture
cargo test -p nfm-content report_garden_repair_efficiency -- --ignored --nocapture
```

The short CSV records the planner's pre-physics state and actual issued controls
per tick. The separate bounded log records task/memory every 100 ms. Comparing a
post-physics position to the previous planning observation would shift the cause
by a tick. Reports live under the system temporary directory.


Release mixed-pack profiling (same host, seed 0, six bots, 120 Hz, 60 seconds per
stage) records whole-tick p99 of 0.82/1.56/3.02/3.34 ms on stages 1/7/17/26.
Instrumented replay preserves exact state. Minimum active bots are 6/5/3/5;
these are not all-survivor timing comparisons. The 1 ms performance goal remains
open. Clearance qualification dominates the slowest cases, not material lookup.


## Garden wall-contact attribution, 2026-11-12

The next investigation separates obstacle clearance from power maintenance.
`report_garden_damage_phases` repeats the same driver-v56, seed-0, 45-second
Garden scenarios with one parked human and one advanced racer. It reports each
positive damage increment with the completed tick's wall-contact flag, physical
pose, actuator rates, velocity and preceding AI objective/controller. The support
latches distinguish reporting phases only: an unset support latch is not proof
that the car did not touch terrain.

| Rate | Car | Total damage | Increments coinciding with wall contact |
| --- | --- | --- | --- |
| 21 Hz | Tornado Shark | 1,025 | 1,025 |
| 21 Hz | Lead Oxide | 3,998 | 3,998 |
| 120 Hz | Tornado Shark | 1,739 | 1,739 |
| 120 Hz | Lead Oxide | 2,333 | 2,333 |

The nearby source geometry includes raised side walls and overhead structures on
jump approaches. This supports investigating the airborne clearance corridor;
it does not establish a physics defect, nor prove the same cause for other tracks
or traffic. Inspect completed physics through `Simulation::forecast` without
advancing it. The cached `ai_observations()` after `step` still represents the
observation used at that tick's start and must not be labeled as post-contact
state.

An unshipped candidate composed balanced Up+Down lift with ongoing roll commands,
rather than canceling the scoring maneuver when requesting clearance. At 21 Hz,
Lead's damage decreased from 3,998 to 835, but Tornado's power/progress worsened
(7.2% below 80%, three checkpoints instead of four). The four 120 Hz outcomes
were unchanged because the candidate did not intervene in those states. These
results are evidence about the candidate's scope, not grounds to tune a damage
score or assume it is fundamentally incorrect. Production remains driver v56.

Next, reduce individual impacts to short flight scenarios, identify the first
unsafe control, and require the same prospective path to satisfy both obstacle
clearance and the real next checkpoint opening. A fixed-pose translation estimate
must not be treated as a complete roll/pitch forecast. Do not add another broad
full-physics search grid to compensate for missing corridor constraints. Retain
actual landing rewards, repairs and rollback tests when evaluating a replacement.

```sh
cargo test -p nfm-content --test ai_diagnostics report_garden_damage_phases -- --ignored --nocapture
```


## Exact-input Garden impact attribution

The follow-up `report_garden_wall_causes` captures the actual applied bot input,
complete pre-impact physical state and RNG. It then replaces AI with those
explicit inputs and replays one production tick. Every unmodified replay must
match both the original body and vehicle dynamics exactly before any geometry
counterfactual is accepted. Removing one candidate tracker at a time isolates
the solid face, without allowing changed geometry to change the AI command.
The diagnostic also resolves each face back to its placed source model.

In all eleven positive-damage events from the four 45-second runs, removing one
identified tracker reduced that tick's damage to zero:

| Rate | Car | Zero-based step | Damage | Source obstacle |
| --- | --- | --- | --- | --- |
| 21 | Tornado Shark | 414 | 459 | Rail at z=12000, side upright |
| 21 | Tornado Shark | 442 | 467 | Rail at z=14000, side upright |
| 21 | Tornado Shark | 566 | 99 | Checkpoint at z=-8400, support |
| 21 | Lead Oxide | 222 | 1155 | Spikes on the first obstacle straight |
| 21 | Lead Oxide | 229 | 1058 | Spikes on the first obstacle straight |
| 21 | Lead Oxide | 419 | 1049 | Rail at z=14000, side upright |
| 21 | Lead Oxide | 917 | 736 | Spikes on the first obstacle straight |
| 120 | Tornado Shark | 642 | 781 | `slide10` ramp, vertical front face |
| 120 | Tornado Shark | 2605 | 958 | Rail at z=10000, side upright |
| 120 | Lead Oxide | 1230 | 1087 | Spikes on the first obstacle straight |
| 120 | Lead Oxide | 2757 | 1246 | Rail at z=12000, elevated crosspiece |

Positions in this table use authored stage coordinates. At 120 Hz Tornado reaches
the ramp's front too low; it is issuing neutral input on the impact tick. Lead's
spike impacts occur while pursuing the Power(38) objective. The raised-rail
impacts occur during racing, not a combat/wasting objective. The spike and rail
faces have the authored damage multiplier 3. These are identifiable physical
obstacles, not evidence of phantom landing damage or intentional attacks.

The controller has a capability gap: heuristic obstacle lift is checked only
near a stable pose, and a fixed-pose ballistic estimate does not represent the
entire ongoing roll/pitch maneuver. Planning a power trick and separately
correcting the landing is insufficient to guarantee clearance between them.
The appropriate next work is a shared takeoff-to-landing corridor constraint
that also preserves required checkpoint collection. Do not reduce wall damage,
add track-specific immunity, or interpret these counterfactual removals as a
proposal to remove the authored obstacles. Runtime AI and physics remain unchanged.

```sh
cargo test -p nfm-content --test ai_diagnostics report_garden_wall_causes -- --ignored --nocapture
```

`Simulation::last_inputs` is a read-only diagnostic view of the last executed
controls, including bots. It adds no snapshot state. After loading a snapshot,
execute the next tick before reading that view; it is not an input recording
stored inside the snapshot.
