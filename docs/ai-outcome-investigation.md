# AI outcome investigation after contact history

Driver v59 separates broad race observations from behavioral acceptance tests.
The v58 results below are historical qualification data; pack health, finisher
quotas and lap-power exposure now live in comparative reports. See the current
[testing policy](ai-testing.md#what-should-pass-or-fail) and
[tactical opportunity work](ai-tactical-opportunities.md).

## AI driver v58 follow-up

The runtime now keeps a captured power runway's movement corridor through the
crest. An unspecified onward point continues along the runway tangent; ordinary
racing resumes on departure. This prevents both controller-owner oscillation
and treating the crest as a stopping point or an early turn toward a later bend.

Two additional staging errors were isolated:

- Being beyond the crest's infinite plane does not mean a launch was missed
  while still routing to its entry. Passing ends an already captured run-up;
  alignment cannot capture the runway from beyond its crest.
- A nearby ramp can have a distant usable entry, particularly for a fast
  turnaround. Repair admission now rejects entries whose approach-distance
  lower bound already exceeds the configured search range.

Stunt selection uses the actuator estimate's existing signed input duration to
estimate lateral displacement. Landing-line error breaks ties between equally
useful, equally costly candidates. It does not override reward sufficiency,
navigation requests or effort, and starts no additional physics rollouts.

### Updated test contracts

- Refill release starts from a recorded run-up with a deliberately pending award
  and runway reservation. It verifies a real banked award and release through
  rollback. The component test verifies that cancellation leaves the runway
  reusable; the recorded run-up test separately verifies physical execution.
- The urgent and low-power repair episodes share one replay matrix. It requires
  real health restoration, no elimination, and real prerequisite awards where
  needed. It allows a heuristic launch to fail and be retried. The bound covers
  ground alignment as well as the separately timed run-up/flight.
- Default low-power pack admission and committed static detour execution are
  separate tests. The latter explicitly requests urgent survival repair and
  parks other cars away, while retaining their deterministic simulation. The
  existing urgent mixed-pack test still covers repair with live traffic. The
  general pack report retains the default strategy and its survival weaknesses.
- Power maintenance requires an actual completed lap with **zero ticks below
  80% power** in all eight Stage 1/Garden car/rate cases. A bounded completion
  guard replaces the unrelated requirement for four checkpoints at exactly
  45 seconds. The fixed 45-second pace/damage/exposure report remains available.

New component tests cover staging beyond the crest plane, distant entry
admission, stable runway ownership/continuation, and mirrored roll selection.
The AI agreement domain is v58; physics, race-format v108 and wire 147 are
unchanged. This prevents mixed AI implementations from agreeing on a bot race.

See [the fixed-window measurements](measurements/ai-power-maintenance-v58.csv).
All eight rows have zero observed exposure below 80%. These observations do not
qualify expert pace or promise that damaged cars in arbitrary traffic survive.

Verification: all simulation/content targets pass: **763 passed, zero failed,
224 ignored**. The active AI diagnostics have 41 passing cases; simulation has
590 passing unit tests. Strict all-target/all-feature Clippy passes for both
crates. The strengthened staging-entry reproduction also passes independently.

## Starting point: AI driver v57

The v108 follow-up starts from five active AI failures. One repair ownership bug
is fixed. Four content outcome tests remained active and failing; their rollback
comparisons do not report divergent state. Physics and acceptance thresholds
were not changed in this investigation.

At that point, 586 simulation unit tests passed (148 ignored). The content AI
diagnostics suite had 37 passing, four failing and 65 ignored tests. Strict
Clippy passes for simulation/content, including all their targets.

## Fixed: a captured repair was deferred again

`RepairMemory::plan` recomputed strategic waiting from distance to the runway
entry on every grounded planning update. Once the entry was behind the car,
that distance could exceed the opportunity radius. The car was already driving
up the ramp, but repair yielded to ordinary racing and could discard its target.

Waiting now applies only before runway capture. The standstill/moving repair
matrix passes at 21 and 120 Hz across its eight power/speed combinations, with
rollback. A smaller regression requires repair to keep control until the actual
ring award. The former code yielded at tick 307 in its 120 Hz standing case.

## Remaining failures

### Urgent Garden repair: optimistic launch admission

Nimi at 40 power and 85% damage keeps its repair target through the run-up.
It misses the ring vertically, then records a flight shortfall at 120 Hz tick
906. Extending the attempt timeout would not repair that trajectory.

The ideal tangent forecast uses current-power terminal speed of about 193 and
predicts launch velocity `[0, 96.6, -167.2]`. The executed 120 Hz flight has
velocity approximately `[-8.3, 37.1, -105.8]` just after launch, at scalar speed
113. Its apex is about 832 simulation units; the ring center is at 1,250.
The 21 Hz run launches faster and actually repairs. The next useful split is
ground alignment/acceleration versus ramp traversal, before changing flight
interception. Why execution loses that speed remains unqualified.

`report_garden_launch_admission` compares ideal candidates with actual flight.
Its closest-point distance is diagnostic, **not** the production ring-envelope
admission test.

### Power maintenance: a selected runway is missed

The unchanged-controller matrix has one failing case: Garden Tornado Shark at
120 Hz spends 967 of 5,400 ticks below 80% power. The other seven Stage 1/Garden
car/rate cases meet that exposure goal.

Tornado selects ramp 258 on the fourth checkpoint leg, but its movement task
alternates between the explicit runway and ordinary racing. Those goals can
install different obstacle routes and reset the driving controller's ownership.
The car eventually passes the crest without taking off. It exhausts protection
before the next usable jump; it is not merely choosing too small a trick on
the missed ramp.

Two diagnostic counterfactuals retained explicit runway control after capture.
Both removed the 120 Hz Tornado exposure. The first also treated the crest as
an endpoint; preserving a forward race target improved its continuation. Neither
was retained: other low-rate cases still lost power or progress. This supports
testing runway capture, obstacle-route continuity and crest continuation
separately, rather than adding a car/track-specific steering parameter.

### Low-power Garden pack: death before repair admission

The damaged subject is Lead Oxide, starting at 40 power and 70% damage. In the
current trace it never commits to a repair detour: it follows the racing/power
route and is wasted on its first landing. This occurs at tick 133 at 21 Hz and
tick 742 at 120 Hz. Large damage increments begin at that touchdown.

The existing test fails before its intended obstacle-detour/replay phase.
Next isolate that first landing's damage source, and exercise repair admission
and power preparation separately. A longer detour no-progress timeout does not
address the observed failure.

### Banked refill: the setup no longer occurs

The test searches for an actual banked reward on checkpoint leg three while
the next power runway is already reserved. With current trajectories, Lead
Oxide banks on that leg at tick 3445 with ordinary racing as its objective.
The required overlap never occurs, so the test fails before testing reservation
cancellation or reuse. This does not demonstrate that cancellation is broken.

The focused `a_refill_cancels_a_reservation_without_consuming_the_jump` test
passes. The end-to-end check needs a controlled starting state that establishes
both a pending award and a selected runway, rather than relying on an incidental
overlap during a long race. Its existing assertion remains active.

## Reproduction

```sh
cargo test -p nfm-sim --lib
cargo test -p nfm-content --test ai_diagnostics
cargo test -p nfm-sim --lib report_moving_low_power_repair -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_garden_launch_admission -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_earned_refill_timeline -- --ignored
cargo test -p nfm-content --test ai_diagnostics report_mixed_garden_repairs -- --ignored --nocapture
```

Timeline reports write CSV and detailed decision states to the temporary
directory. Refill artifact names include stage, model and simulation rate, so
affected cases can be compared without overwriting each other.
