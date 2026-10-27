# Physics development and playtesting

Use this page for the current workflow. Investigation notes record historical
experiments; their endpoint tables are not acceptance targets. This process does
not change the physics baseline or require matching trajectories across rates.

## What each check establishes

| Check | Purpose | What a failure means |
| --- | --- | --- |
| Java source fixtures | Compare extracted Java routines with the Rust source-update path. | Investigate a port discrepancy, fixture provenance, or an explicitly documented adaptation. |
| Configured-rate regressions | Exercise concrete rules: contact, collisions, timers, recovery, support and finite motion. | A specified rule or previously identified gameplay problem regressed. |
| Per-tick motion alarms | Detect non-finite motion, gross position jumps, orientation snaps and rapid uncommanded flips during actual game simulation. | Inspect the first failing tick and its preceding input/contact trace; do not fit a cross-rate endpoint. |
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
real-content tests (including per-tick motion checks) without stopping after
the first failing target. The current stripped baseline has
known failures; see the [baseline audit](physics-audit.md). The ordinary `just test-sim` also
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

Three previous pitch/translation endpoint-closeness assertions were removed
with the source-frame phase compensation they tested. Java fixture comparisons,
same-rate replay checks and concrete glitch regressions remain strict.

Other ignored reports include temporary causal exclusions and diagnostic-only
rates above 240 Hz. Run them by exact name only when their question is relevant;
list names with `cargo test -p nfm-sim --all-features --lib -- --list --ignored`.
A successful report establishes execution, not equivalent feel. Existing finite
state checks and scenario completion checks still apply.

## Landing sweep

```sh
cargo test -p nfm-content --test landing_sweep
```

This fast, headless suite runs the real race schedule through its public GGRS
snapshot/advance adapter. It loads original car geometry and handling through
`Catalog`, with no graphics, sockets or mocked physics. The normal
`just physics-check` command includes it automatically.

The 5,208-case matrix covers:

- Tornado Shark (`2000tornados`), La Vita Crab (`lescrab`), Nimi and Masheen.
- 20, 21, 59, 60, 120, 144 and 240 Hz.
- A 5×5 pitch/roll grid plus six side-on, inverted and steep combined poses.
- Initial downward velocities 10/40/100 and forward velocities 0/180, in authored
  units; seed 0 and neutral input throughout.

Each car starts 20 cm above its first support point and runs for two seconds on
a flat floor. The probe checks finite state, actual body displacement, physical
and visible orientation jumps, rapid uncommanded inversions and penetration of
physical support points. An independent f64 transform observes those points;
0.1 cm allows for float pose and interpolated source-trig error. It does not
require identical trajectories or a particular final landing position. Existing
longer recovery tests retain their upright/stable-support requirements.

Another 180 cases start with a small floor overlap and an outgoing rebound.
They check release of support, gravity-only changes in outgoing velocity and
actual rigid-centroid motion. Saved, short reproducers cover the mild side-first
Tornado penetration and the legitimate timed Nimi self-righting event that an
older exact-angle event detector misclassified.

Investigate the separate corner velocity/pose mismatch with:

```sh
cargo test -p nfm-content --test landing_sweep report_corner_rebound_motion -- --ignored --nocapture
```

That report isolates each of four corners on a small raised patch for all four
cars at 21/120/240 Hz, then removes the patch for one actual free-flight probe.
It reports stored corner velocity and actual point displacement. This is a
known-issue observation, not an assertion that the contact model is qualified.
The existing ignored `an_isolated_corner_rebound_moves_the_contact_point_outward`
regression remains the explicit failing test for that unresolved inconsistency.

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

## Motion discontinuity checks

```sh
cargo test -p nfm-content --test physics_continuity -- --nocapture
```

These ordinary tests run the real ECS schedule with original stage/car content
at 20, 21, 60, 120 and 240 Hz in both rule modes. They deliberately fail on a
suspected glitch and print the seed/scenario plus a short per-tick trace. They
also test the alarm itself with injected teleports, a single-tick half turn,
a multi-tick flip, wrapped angles, resets and a smooth commanded trick.
The matrix uses a fixed seed for reproduction; deterministic reproduction does
not imply an identical path across tick rates. It is a bounded scenario suite,
not exhaustive driving or collision coverage. Add new short scenarios when
playtesting exposes another interaction.

Large collision-induced rotations can still trip these deliberately conservative
alarms. Inspect each trace before deciding whether it is a bug or an intentional
response. Never exempt all collisions, ramps or landings to make the suite pass.

Each confirmed bug also gets its own short, named simulation regression asserting
the unwanted motion does not occur. The stage-1 ramp inversion now has separate
21 Hz and 120 Hz tests: the source-rate control passes and the high-rate case
fails before its fix. A broad matrix alarm or arithmetic-only unit test does not
replace that gameplay reproducer. Keep its input sequence and motion limits
unchanged while evaluating a proposed fix.

Rough-road recovery now has named inverted-landing regressions and a 90-case
motion matrix in `rough_recovery_tests`. Additional car-motion regressions catch
visible rotation from tiny residual wheel velocities, tilted free-fall pose drift,
and the excessive 240 Hz launch. All use motion properties within a run.
The original stage-26 takeoff check now requires an actual upward launch and
retains its airborne/forward-motion checks; its historical `vy < -150` magnitude
budget was not a glitch criterion and has been removed. Complete-jump tests still
require the car to clear the ramp and land. None of the new rough-landing inputs,
recovery limits or motion assertions were relaxed to pass the fixes.

Configured-duration contact probes now carry the race definition's physics mode
into each clipped measurement step; the explicit source-reference path remains
legacy. The rear-first 45°/240 Hz hovering-axle regression now passes:
vertical grip is conditional on actual wheel support. `contacts` also contains a
48-case ordinary oblique-landing sweep, 120/240 Hz GGRS replay checks and a
96-case supported rough-kick ordering check. An optional
`trace_rear_first_landing` prints heights, velocities and contact state without
setting cross-rate trajectory targets. The exact-90° side case now passes too:
a rank-deficient contact fit retains the chassis offset's moment arm. The named
side regression checks bounded velocities, no sudden half-flips and sustained
upright wheel support at 20–240 Hz; nearby-angle/headings/translated-position
sweeps and pitch cases exercise the same rule. Airborne and zero-offset controls
exclude a forced tipping nudge, and 120/240 Hz GGRS replay checks cover recovery.
The combined-landing matrix now passes. Wall/AI and explicit legacy-ramp issues
remain listed in the current audit.

Wall constraints have a named authored regression,
`nimi_does_not_teleport_at_the_stage_one_wall_at_60_hz`, and short actual-simulation
cases in `race/wall_contact_tests.rs`. Those cover all four normals and five
rates, positional-only contact, open-back arrivals and GGRS replay. The optional
`trace_nimi_stage_one_wall` report prints a bounded contact window without model
polygon dumps. The 30 revised cases in the broad authored-track motion sweep
now pass; its legacy inversion alarms remain. Wall escape also passes after
separating drive pressure from incoming collision momentum. Its original
three-second/100-unit clearance test is unchanged; a clean-contact scenario
additionally requires driving along the wall rather than jittering in place.
Real 0.5-unit impacts remain covered, and the pressure escape replays through
GGRS. AI and explicit legacy-ramp checks still fail. The motion limits are
unchanged.


For excessive landing motion, `jump_tests::landing_response` contains ordinary
flat-ground separation regressions, including an actual impact followed by a
rebound. Run `just physics-report report_landing_response` for a short report of
physical/body angular travel, peak angular rates and upward velocity. It uses
common pre-impact states rather than complete jump distances. Its rate-to-rate
measurements are diagnostic observations, not parity requirements.

`just physics-report trace_angled_landing` exposes the first axle impacts one
tick at a time. `just physics-report report_landing_contact_timing` varies
initial height across the contact margin and reports half-second angular travel
and the first airborne rebound's axle-velocity difference. These reports help
separate a repeatable contact-response issue from a single sampling phase.


`just oracle` now also verifies three short angled-landing Java fixtures with
wheel velocities, not only rendered/physical angles. They capture first contact,
rebound and early settling from the original movement function. The checked-in
fixtures run in the ordinary Rust physics integration test without a JDK.
`just physics-report report_airborne_rebound_rotation` isolates the later tumble
from contact generation: identical residual axle velocities run far above every
surface. Its regular Revised regression checks that this smooth motion does not
accelerate with the number of simulation updates.


The opt-in reproducer
`just physics-report an_isolated_corner_rebound_moves_the_contact_point_outward`
currently **fails intentionally**. It records one actual raised-corner impact,
then probes its outgoing chassis motion without another support projection.
This separates a stored wheel rebound from the direction the rigid car really
moves. Keep it ignored until a qualified contact fix passes it; passing that
single case is not enough to replace the broad landing/recovery checks.
`trace_angled_landing` also reports the unconstrained wheel patch's edge strain.
