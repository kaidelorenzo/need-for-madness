# Direct wheel-pair rotation experiment

**Archived transverse-only experiment.** The `"motion"` model and its evaluation
axis remain removed. The supported options are now `"compression"` and
`"compression_with_stretch"` (the default); see [current response](stretch-response.md).
Commands below describe the historical prototype.

**Historical experiment.** This describes the transverse-only prototype from
`cf25cd6` and its qualification at `cf62d8d`; its mode and example commands apply
to those revisions. The current option retains compression and
[handles its negative domain](stretch-response.md).

`[race] wheel_rotation = "motion"` replaces the compression-derived angular
calculation with one geometric pair calculation on every update. The default
remains `"compression"`. This is an intentional alternative model, independent
of the source-bug and timestep-scaling flags.

```sh
cargo run --release -p nfm-game -- examples/races/pair-motion.toml
```

It supersedes the earlier `landing_rotation = "compression_with_motion"`
prototype. That prototype kept compression, selected a stronger geometric
candidate during unfinished contacts and saved pending-channel bits. Those
branches, bits and configuration option have been removed. There is no compatibility
alias for the superseded option. Race agreement is v91 and wire protocol is 141.

The [broader qualification](wheel-rotation-qualification.md) subsequently found
an exact-vertical recovery failure and several AI regressions. It includes 192
paired races, the wider landing/ramp matrix and complete failure classification.
The model remains an experiment, not a replacement recommendation.

## One pair calculation

The [matched landing study](landing-manifestation-comparison.md) established that
source compression can select little rotation while channels move strongly in
opposite directions. Compression measures edge shortening; relative transverse
motion can instead stretch the edge. Opposing channel signs are not the essential
property: adding a common falling velocity changes those signs without changing
the relative movement.

The replacement measures transverse displacement directly. For each of Java's
four pitch/roll wheel pairs, let `r` be its edge before travel/contact, `r'` its
edge after travel/contact, and `a` the existing physical rotation axis:

```
t = a × r
turn = atan2((r' − r) · t, t · t)
```

The numerator extracts motion around the axis. Displacement along the edge,
including compression, stretching and axial reversal, contributes no turn. The
denominator uses the original squared tangent length, rather than the deformed
edge's axial component. This is the bearing of the transverse predictor with
its axial component retained: pure axial collapse cannot become a false half-turn.
It is a finite, first-order geometric update, not an exact finite-angle rigid fit.
Known-rate component tests check convergence under subdivision.

The source's strongest-pair arbitration and physical/source angle conventions
remain. There is no source compression candidate, angular minimum, opposing-sign
gate or landing-state gate in this path. Actual travel already incorporates the
timestep, so the result receives no additional elapsed-time multiplier.

Temporary probes still last only one update. Individual wheel reflections apply
immediately on actual terrain contact. Restitution, channel velocities, rigid
reconstruction, source plane snaps, body following and other enabled source
repairs retain their existing code. There are no springs, tension forces,
retained wheel positions, contact grouping, slow subclocks or new rollback state.
The same calculation applies in free flight, and full-physics AI forecasts inherit
it through the normal simulation step.

## What changed in the observations

This is simpler than the preceding fallback, but it is not uniformly closer to
Java. It intentionally changes the angular response throughout a fall, including
before first contact. The following are synthetic flat-floor observations with
Tornado Shark and neutral controls, not estimates of normal-play frequency.
Rise is measured above the response's lowest centroid using the same observation
window as the source study.

| Recorded fall, 120 Hz | Compression | Direct pair motion |
| --- | --- | --- |
| Combined angle, 75 cm: completed-channel upward reversals | 2 | 1 |
| Combined angle, 75 cm: final initial reflection after first contact | 408 ms | 133 ms |
| Combined angle, 75 cm: centroid rise | 0.53 m | 2.95 m |
| Combined angle, 20 m: completed-channel upward reversals | 2 | 1 |
| Combined angle, 20 m: final initial reflection after first contact | 550 ms | 192 ms |
| Combined angle, 20 m: centroid rise | 1.79 m | 6.98 m |

The corresponding Java rises are approximately 3.1 m and 9.7 m. Heights are
observations, not calibration targets. The new 21 Hz high fall rises 10.39 m,
versus 8.44 m with compression; both produce one broad rise.

Starting both alternatives from the **same pre-contact Rust snapshot** separates
the landing response from altered free-flight attitude. In the 120 Hz high fall,
the last initial reflection moves from relative update 67 to 13 (first contact
is update 1). Rise changes from 1.79 m to 7.95 m. Both tests retain real individual
contacts and unchanged post-projection velocities through reconstruction.

![Full-fall motion comparison](landing-motion-comparison.svg)

The three 240-clearance phase groups expose a tradeoff:

| Initial roll / pitch, descent ± spread | Rate | Multiple reversals, compression → motion |
| --- | --- | --- |
| 0° / 55°, 60 ± 0 | 21 | 0/240 → 0/240 |
| 0° / 55°, 60 ± 0 | 120 | 0/240 → 0/240 |
| 40° / 25°, 60 ± 30 | 21 | 115/240 → 240/240 |
| 40° / 25°, 60 ± 30 | 120 | 8/240 → 42/240 |
| 20° / 65°, 125 ± 30 | 21 | 2/240 → 0/240 |
| 20° / 65°, 125 ± 30 | 120 | 240/240 → 0/240 |

Every phase case completes its first channel reflections; neither the phase
sweep nor the sideways/inverted pose matrix triggers the shared abrupt-motion
alarms. Multiple reversals are not automatically a defect: the banked group
retains more split rebounds, and post-contact posture differs substantially.

Fixed unequal world-vertical channels also produce an inherent vertical attractor:
as their edge becomes vertical, the movement becomes axial and stops producing
rotation. For a pure roll pair with relative vertical rate `u` and length `L`,
the small-step limit is `dθ/dt = (u/L) cos(θ)`. A component test compares this
against its independent analytic solution and checks convergence. This explains
the changed airborne posture in the plot; it is not conserved angular momentum.
It is a significant handling difference from Java, not a missing timestep factor.

This is not a universal Java-parity claim or a reason to add a special banked-case
rule. Slopes, ledges, tricks, steering and car collisions need playtesting.

## Checks and reproduction

Component tests isolate axial compression/stretch, transverse movement, common
translation/fall velocity, heading and inverted coordinate signs, degenerate
edges, strongest-pair selection and known-rate angular motion. Symmetric flat
falls retain identical snapshots across the two modes at 21/120/240 Hz.
Save/restore tests replay every state from before, during and after first contact;
GGRS integration tests exercise the shared model at all three rates.

```sh
cargo test -p nfm-sim wheel_rotation
cargo test -p nfm-sim manifestation::candidate
cargo test -p nfm-sim manifestation::candidate -- --include-ignored
```

Ignored reports write `nfm-mixed-pair-turn-candidate.csv`,
`nfm-mixed-pair-candidate-grid.csv`, `nfm-mixed-pair-pose-matrix.csv`,
`nfm-motion-landing-trajectories.csv`, and `nfm-matched-touchdown-rotation.csv`
under the system temporary directory. These report outcomes rather than imposing
identical endpoints at different rates.

Removing the prior pending-channel byte restores the pre-prototype checksum
encoding. All 549 source stage-1 checksums are restored to their previous values;
independent Java fixtures remain unchanged. The default physics still uses
compression. The new model is distributed and fingerprinted with race settings.
