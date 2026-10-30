# Retaining virtual travel through partial contact

Historical checkpoint: the [current v68 foundation](physics-model.md) retains
Java's temporary probes and endpoint response. Persistent-patch/peak behavior
and the results below are preserved on `experiment/persistent-impact-patch`;
they are not the current baseline.

Historical investigation: the statements below describe the v64/v66 checkpoints.
The [v67 experimental implementation](experimental-landing-handoff.md)
now includes the peak/rate candidate and saved probe travel behind the existing
experimental flag.

This is a diagnostic intervention, not a production physics change. The stable
runtime remains v64 / protocol 111. It follows the
[corner-motion decomposition](corner-motion-transfer.md) and tests whether
rebuilding a rigid car every tick erases the travel needed for later corners
to reach the floor.

## The intervention

Run the existing simulation with neutral inputs and one Tornado on flat ground.
After the first actual positive-to-negative floor response, retain the difference
between the corrected virtual probes and the reconstructed rigid anchors:

```
offset = projected_probes - reconstructed_rigid_anchors
next_probe_start = next_rigid_anchors + offset
```

Stop carrying the difference after all four initially descending channels have
received their first actual positive-to-negative contact response. The first
impact and all ordinary contact coefficients are unchanged. No events are
batched, no deadline is introduced, and no bounce impulse is fitted. Source
contact and angular code still execute on every actual simulation tick.

The offset is held by the test runner, with a scoped, single-pass `cfg(test)`
intervention in the existing phase instrumentation. It is deliberately absent
from runtime `Integration`, network serialization, state hashes and settings.
The harness verifies that a zero intervention produces identical snapshots,
that the carried position is continuous between ticks, and that the bounded
experiment is repeatable. Repeatability here includes rerunning the external
test offset; it does **not** qualify a new production rollback-state design.

## Controlled observations

The report covers seven flat-ground orientations, three descents and five
rates, with/without the intervention: 210 runs per angular model. Each run lasts
three simulated seconds, including later contact if it occurs. Clearance is
maximum rigid-anchor clearance during that fixed window, not a prescribed
bounce-height target. Rotation columns likewise cover the window, not a
selected single bounce.

For the combined 40° roll / 25° pitch, descent 220, forward 282 and initial gap
75 cm case:

| Angular model | Retain travel? | Last initial reflection, 120/240 Hz | Maximum clearance, 120/240 Hz |
| --- | --- | --- | --- |
| Stable v64 | No | 50.0 / 45.8 ms | 829.9 / 423.7 cm |
| Stable v64 | Yes | 50.0 / 50.0 ms | 1017.2 / 1025.5 cm |
| Peak + rate v66 experiment | No | 291.7 / 295.8 ms | 335.1 / 285.9 cm |
| Peak + rate v66 experiment | Yes | 50.0 / 50.0 ms | 855.7 / 795.2 cm |

Times start at the initial drop, not at first impact. The corresponding Java
rebound clearance from the independent reference is 846.5 cm.

For descent 80, peak + rate clearance changes from 51.8/40.6 cm to 88.2/88.7 cm;
the Java reference is 82.9 cm. The first-impact timestamp is unchanged in every
paired run. All 420 diagnostic runs complete their initial four-channel
reflection within the fixed observation window and remain finite. These results
support a missing probe-motion handoff, rather than a missing restitution gain.
They do not establish general gameplay equivalence.

## What remains unresolved

At the moment carry ends, the large-fall peak + rate probes are still **97.9 cm
and 94.3 cm** from their rigid-anchor counterparts. Across the flat-ground sweep,
39 of 105 retained runs in that model end with an offset greater than 50 cm;
the largest is 130.7 cm. These are virtual-geometry discrepancies, not observed
one-metre jumps of the displayed car. Resetting them does change the following
collision geometry discontinuously. The rigid origin does not acquire a new
one-metre translation: the carried residual has approximately zero centroid.

Thus the close height result is useful evidence, but the simple release rule is
not a complete contact model. Keeping the offset forever would instead turn
transient source probes into persistent deformable geometry. Neither choice
follows uniquely from increasing the tick rate.

The intervention covers neutral, single-car, flat-floor motion only. Commanded
rotation, changing heading, ramps, finite surface edges, other-car impulses,
recovery, repair and reset have not been qualified with carried probes. In
particular, this harness does not update the earlier wall-step geometry. It is
not presented as a general-purpose collision implementation.

I recommend preserving this as evidence and **not adding persistent probe state
to the default solver yet**. Any continued candidate needs an explicit account
of how virtual geometry returns to the rigid shape; another gain or decay time
would merely hide that missing decision. The alternative is to retain Java's
per-tick reconstruction and accept or revise its angular response locally. The
choice is a model decision, not another indisputable unit conversion.

## Scope of the work so far

There are three distinct levels of change:

1. **Elapsed-time conversion.** Velocity times elapsed time, acceleration and
   gravity over elapsed time, bounded grip/controller rates, timer durations,
   and exponential retention for repeated damping. These are justified by their
   meaning as rates or durations. Correct units do not by themselves qualify
   the combined solver's gameplay.
2. **Existing default experimental model choices.** Constant-acceleration travel
   instead of Java's coarse kick/drift; continuous arithmetic; exact inverse
   anchor-centroid reconstruction; reference-displacement evaluation of the
   nonlinear compression response; fitting a continuing full support patch;
   and source-period roughness bursts. These go beyond multiplying constants
   by elapsed time. They remain documented experimental choices and must be
   judged by the interactions and playtesting, not described as guaranteed
   Java parity. The ordinary comparison path is retained.
3. **Separate landing experiments.** Interpreting all overlap-induced rotation
   as an angular rate and sampling maximum within-reference compression are
   preserved on `experiment/overlap-angular-rate` (v66). Carrying virtual probe
   displacement is now a test-only intervention against both angular models.
   These deliberately alter source behavior; none was silently promoted by
   this investigation.

Earlier rigid-probe prediction, velocity remapping and rebound-closure attempts
were removed in `7899f0b`. They are not additional layers in today's solver.
The two preceding stable commits and this investigation add diagnostics and
explanations, not another default contact model.

The narrow difficulty is that Java's same four values act both as velocity
channels and as input to a temporary-deformation angular law. A shorter tick
changes what deformation is observed before it is discarded. That does not
require rewriting the whole engine, but it means that the position/angular
handoff cannot be extended by dimensional analysis alone.

## Reproduction

```sh
cargo test -p nfm-sim --lib probe_ -- --include-ignored
```

The report writes `nfm-retained-probes.csv` to the system temporary directory.
Stable v64 results use the checked-in source. The second controlled report used
only the preserved v66 `legacy_physics/chassis.rs` module in the same diagnostic
harness; that substitution was restored before stable verification. No
experimental artifact was reused as a stable result.

## Verification

With all features enabled, the stable unit suite reports **269 passes, the same
11 existing failures, and 60 ignored checks**. The five focused probe checks
(including the explicitly invoked report), four Java-reference integration tests
and seven rollback/replay tests pass. Strict Clippy over all simulation targets
and features passes. Production solver code, physics fingerprint and protocol
version are unchanged.
