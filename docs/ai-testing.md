# Testing AI with the real game simulation

AI quality needs three kinds of evidence. Use small tests to understand a
specific decision, complete scenarios to prove the decision can accomplish its
goal, and repeated races to measure the consequences. These run the production
`Simulation` and ordinary inputs, without graphics, networking or mock physics.
Bevy menu/schedule tests remain separate UI coverage.

## Capability contracts

Keep fast Rust tests beside the capability they exercise. Examples include:

- Comparing a car-specific roll-duration forecast against actual rotation at
  21/120/240 Hz and different handling strengths.
- Keeping the immobilized-car reverse controller out of moving-path and wide-turn
  navigation, even when the steering target recedes.
- Releasing a Recovery direction latch, then growing rotation in the actual
  solver without accidentally applying the drivetrain brake.
- Checking conservative wall-query filtering against the complete collider list.

Use exact assertions for discrete gates and deterministic state. Use physical
bounds for geometric/continuous behavior. A faster cruise setting must increase
pace on an empty straight; it need not improve lap time through bends and jumps.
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
