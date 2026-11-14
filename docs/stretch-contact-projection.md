# Stretch rotation after contact projection

The negative-compression response remains enabled by default. This correction
changes only `compression_with_stretch`; original compression and the Java
reference path retain their existing rules. Race agreement is v100; wire
protocol remains 146 because the serialized settings have not changed.

## The ramp reproduction

Tornado Shark approaches the actual object-26 ramp at 20 Hz, starting at speed
100, with throttle only. The prior stretch response overturns before leaving
the ramp's test window. The standard/table entry matrix records a peak pitch
of about 90.72 degrees for that case; the native-step control peaks at 44 degrees.
Those endpoints describe the reproduction, not calibration targets.

Per-update comparisons restore the same complete snapshot into compression and
stretch simulations. At the original update 25:

- The free predictor calls for about +5.17 degrees of additional pitch.
- Ramp projection removes that movement: the projected edge's transverse
  displacement points slightly the other way, about -1.07 degrees.
- The stretch branch nevertheless applies the unconstrained positive turn,
  replacing the source's approximately -1.04-degree weak response.

The error is in the added stretch response, not Java restitution or a missing
time multiplier. Its free-motion input correctly prevented projection from
*creating* rotation, but did not account for projection *removing* that motion.
The changed posture feeds subsequent ramp contacts and outgoing wheel channels;
in the old trajectory it leaves a front/rear vertical-channel difference around
41.54 source units. The airborne stretch response then continues turning the car.
The ramp overturn is cumulative, rather than a single 90-degree impulse.

The active real-car reproduction failed before this correction with
`contact removed the nose-up travel, but the body still turned up by 5.171898 degrees`.
It now passes without a changed threshold. Its current update 25 retains the
source -1.04-degree response, with no added stretch turn. The preceding partial
constraint also reduces update 24's added turn, so the corrected continuation
does not pretend to retain the old trajectory unchanged.

## Restrict the additional free response

Let `a_free` be the existing negative-compression turn from the stretched part
of free travel. Let `a_projected` be the transverse bearing of the actual
projected edge, measured about the same starting rigid edge and physical axis.
The available added turn is:

```
a_available = clamp(a_free, min(0, a_projected), max(0, a_projected))
```

Only that available turn may replace the original weak response, using the
existing magnitude comparison. Contact can reduce or block a free stretch turn;
it cannot create, reverse or amplify one. With no projection the free response
is retained. Positive compression, equal-channel suppression, strongest-pair
selection and the source minimum remain unchanged.

The calculation uses geometry already produced by this update. It adds no
angle cap chosen for a car, ramp identifier, contact timer, timestep coefficient,
force, restitution change, persistent probe or new option. It applies on both
existing stretch call paths. Component tests check partial blocking, complete
blocking, reversal, unchanged free travel, both directions and projections that
would otherwise invent additional rotation.

## Distinguish the Nimi alarm

The separately recorded stage-26 Nimi state is already near vertical. Its floor
projection shortens the pair almost completely; source compression turns it
from about 89.10 to 0.10 degrees, and the original near-flat rule snaps to zero.
Compression and stretch make the same turn when restored to that saved state.
The stretch response can change how a race reaches such a posture; that does
not mean this final turn comes from the negative-compression branch.

This is a same-state Rust/source-rule trace, not an independently executed
original-Java full-race reproduction. It establishes no new Java bug and
introduces no change to the source turn or snap rule.

## Qualification

The complete standard/table ramp-entry matrix passes: two ramp objects, seven
rates from 20 through 240 Hz, two starting speeds and three approach phases.
The focused real-car contact reproduction and saved-approach GGRS replay at
20/21/120/240 Hz pass. Existing recorded fast-fall checks still finish in one
rise, retain actual individual contact impulses and add no reconstruction kick.
At 120 Hz the combined and high-fall examples still reduce remaining-channel
delay from about 408/550 ms to 125/92 ms. Heights are observations, not targets.

Broader results remain qualified: the simulation unit run has 600 passes and
one AI repair-run-up failure. The obstacle jump and ramp-entry failures from the
previous default qualification pass in this run. All 36 simulation integration
tests pass, as do strict Clippy and the fresh pinned Java oracle. The whole-track
continuity run has nine passes and two failures: a Nimi upright-only scenario
now overturns before the boundary, and a stage-26 Tornado low-rate motion alarm
remains. Neither check is ignored or weakened. The separate content AI suite
has not been rerun in this investigation.

The [stage-26 approach follow-up](stage26-touchdown-approach.md) independently
reproduces the large final turn in Java and separates it from the preceding
model-dependent flight. That investigation introduces no further physics change.

```sh
cargo test -p nfm-sim --all-features --lib ramp_entry
cargo test -p nfm-sim --all-features --lib contact_can_remove_free_stretch
cargo test -p nfm-sim --all-features --lib report_stretch_ramp_entry -- --ignored
cargo test -p nfm-sim --all-features --lib report_stretch_nimi_alarm -- --ignored --nocapture
```

The paired reports write `nfm-stretch-ramp-entry.csv`,
`nfm-stretch-ramp-entry-phases.csv` and, when the Nimi alarm is found,
`nfm-stretch-nimi-alarm.csv` under the system temporary directory.
