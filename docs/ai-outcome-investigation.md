# AI outcome investigation after contact history

The v108 follow-up starts from five active AI failures. One repair ownership bug
is fixed. Four content outcome tests remain active and failing; their rollback
comparisons do not report divergent state. Physics and acceptance thresholds
were not changed in this investigation.

Verification: 586 simulation unit tests pass (148 ignored). The content AI
diagnostics suite has 37 passing, four failing and 65 ignored tests. Strict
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
