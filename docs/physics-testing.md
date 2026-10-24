# Physics development and playtesting

Use this page for the current workflow. Investigation notes record historical
experiments; their endpoint tables are not acceptance targets. This process does
not change the physics baseline or require matching trajectories across rates.

## What each check establishes

| Check | Purpose | What a failure means |
| --- | --- | --- |
| Java source fixtures | Compare extracted Java routines with the Rust source-update path. | Investigate a port discrepancy, fixture provenance, or an explicitly documented adaptation. |
| Configured-rate regressions | Exercise concrete rules: contact, collisions, timers, recovery, support and finite motion. | A specified rule or previously identified gameplay problem regressed. |
| Replay and rollback | Repeat the same simulation and inputs at the same configured rate. | A determinism or state-restoration problem. Keep these assertions strict. |
| Optional rate reports | Observe driving, wall damage and airborne motion at different rates. | A failed setup or invalid simulation result needs investigation; different measurements alone are not failures. |
| Playtesting | Judge handling, bounce style, responsiveness and undesirable edge cases. | A reproducible problem supplies the reason for the next physics investigation. |

The Java fixtures advance one original update. Java's authored timing is
`1100 / 53` updates per second (about 20.75 Hz); a configured 21 Hz game uses the
adapted production path. **21 Hz is our practical Java gameplay comparison**, not
an assertion that this path already matches every Java update or complete race.
Do not relabel Rust replay hashes as Java parity.

## Routine commands

```sh
just physics-check
```

This runs all simulation features, including the checked-in Java fixtures, plus
real-content loading/simulation regressions. The ordinary `just test-sim` also
includes configured-rate rule tests; those tests no longer depend on enabling
the source-oracle feature. Neither command needs graphics or Java installed.

When reviewing a source-port change, also independently regenerate and compare
the Java results:

```sh
just oracle
```

The clean pinned checkout and Java requirements are described in
[the reference documentation](physics.md#source). Fixture writing remains an
explicit separate operation; never regenerate fixtures just to clear a failure.

For observations during an investigation:

```sh
just physics-report
just physics-report jump_tests::contacts::report_short_landing_rates
just physics-report rough_diagnostics::cycle::report_asymmetric_rough_cycle
```

The default report prints driving/handbrake, wall, shared-launch trick flight and
pitched-flight measurements. It includes 21 Hz and representative supported
rates through 240 Hz. It does not grade percentage agreement or pitch/distance
closeness. Shared-launch flight isolates airborne behavior; it does not establish
that ramps produce the same takeoff at every rate.

Other ignored reports include temporary causal exclusions and diagnostic-only
rates above 240 Hz. Run them by exact name only when their question is relevant;
list names with `cargo test -p nfm-sim --all-features --lib -- --list --ignored`.
A successful report establishes execution, not equivalent feel. Existing finite
state checks and scenario completion checks still apply.

## Playtesting loop

1. Play the current baseline. Compare 21 Hz with Java when useful, then play the
   higher rate you actually want to use. Keep car, stage and launch conditions
   comparable, without requiring the complete trajectory to line up.
2. Record a concrete problem: stage and location, car, tick rate, power/speed,
   input sequence, and what looked wrong. Include a seed/config and recording
   when available. For landings, record orientation and whether trick mode was
   held. State whether the problem also occurs in Java or at 21 Hz.
3. Reproduce the shortest interaction that shows the problem. Use a report if
   measurements help explain it. Avoid making a whole-race endpoint its oracle.
4. Identify the responsible rule and its purpose: rate, event impulse, geometric
   constraint, threshold or discrete transition. Explain why running it more
   frequently causes the observed problem before changing its scaling.
5. Add a focused regression for the concrete failure, change that rule, run the
   relevant checks, and play the scenario again. Include nearby orientations or
   contact phases when they challenge the explanation.

A change needs a reason grounded in the rule and a meaningful gameplay problem.
"Closer jump distance" is supporting information, not sufficient justification.
Do not adjust unrelated constants, add contact exceptions, widen bounds, or
refresh snapshots to make a comparison look better. If several rules interact,
record the uncertainty and investigate them together rather than fitting each
measurement independently.

Keep valid analytical checks (for example elapsed timer duration and gravity)
and concrete regressions. Broad endpoint budgets for turning, flight range and
wall damage have moved out of the default pass/fail suite. Default tests still
check flat-ground support/damage, all-car finite driving/braking, wall damage,
landing recovery, ramp completion and exact replay/rollback. This is not a
blanket removal of tests that compare rates.

## Reading the existing investigations

- [Physics implementation and reference](physics.md): current boundaries, units,
  fixtures and known limitations.
- [Systematic audit](physics-audit.md): source comparison and intentional deviations.
- [Grip and support](grip-and-support.md) and [traction](physics-traction.md): recent
  contact investigations and the current baseline.
- [Rough-road feedback](rough-road-feedback.md), [margin](rough-road-margin.md),
  and [contact cycle](rough-road-cycle.md): historical experiments, including
  rejected adjustments.
- [Ramp/local response](ramp-local-response.md): historical ramp and airborne
  investigations; measurements depend on the revision recorded in each section.

Do not treat an old "next qualification" section as a task to tune current
physics. Start with a reported problem and the current code.

The [rough-road recovery investigation](rough-road-recovery.md) contains a short
authored-road tilt/self-righting report and rejected adaptation trials.
