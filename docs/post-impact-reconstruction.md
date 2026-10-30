# Post-impact reconstruction and contact grouping

Historical checkpoint: the [current v68 foundation](physics-model.md) retains
Java's temporary probes and endpoint response. Persistent-patch/peak behavior
and the results below are preserved on `experiment/persistent-impact-patch`;
they are not the current baseline.

Historical investigation: the statements below describe the v64/v66 checkpoints.
The [v67 experimental implementation](experimental-landing-handoff.md)
now includes the peak/rate candidate and saved probe travel behind the existing
experimental flag.

The stable `feat/bevy-rollback-race` branch retains model v64 / protocol 111.
The alternative `experiment/overlap-angular-rate` branch preserves the rate-only
checkpoint below as v65 and now continues with the [peak-response investigation](corner-motion-transfer.md)
as v66 / protocol 113. It is not a qualified replacement. No extra runtime
setting was added.

## First meaningful divergence

For Tornado, roll 40°, pitch 25°, descent 220, forward 282 and initial gap 75 cm,
120 and 240 Hz first hit corner 3 at **16.667 ms**. Both have incoming channel
222.421 and reflected channel **-123.474**. Restitution and the first impulse
agree. There is no missing tick multiplier on this collision.

Afterward, the probes and the reconstructed rigid car can move differently.
Three channels still point down; corner 3's channel points up. The virtual
corner moves upward, but the centroid descends and the authored free angular
curve chooses its weak one-degree/update response. Rebuilding the rigid shape
can therefore put that corner below the floor again. A later geometric contact
then changes orientation without another velocity impulse.

The bounded diagnostic now starts both continuations from the **same saved
post-impact state**, rather than from slightly different first-impact poses.
Only the physics timestep changes; state, RNG, controls and ECS configuration
are identical. A separate check verifies exact restore/replay at each rate.

From that shared start:

| Continuation | Observation |
| --- | --- |
| First 240 Hz step | Corner 3 moves from 3.116 cm above the floor to 13.767 cm above it in free travel. Rigid reconstruction places it **8.479 cm below** the floor. No new contact occurred. |
| 240 Hz, +12.5 ms | A corner-3 position repair, with **no new impulse**, turns roll **20.256°** and pitch **13.493°**. The overlap-derived roll term is -22.174°, with +1.918° from the motion-rate term. |
| 120 Hz, +25 ms | The corresponding repair occurs together with the next two arriving corners. They receive restitution before that large turn flattens the car. |

In the independent whole-fall 240 Hz run, early repair lowers the next impact's
roll/pitch to 17.04°/9.55°, versus 37.36°/23.09° at 120 Hz. Java's restitution
coefficient depends on those angles. The late corner responses become weaker,
explaining the rebound deficit without inventing lost momentum in another phase.

## What this does and does not establish

The immediate issue is reconstruction feeding a position-repair response back
into the next contact's orientation. It is not merely random first-contact
timing or an incorrect restitution constant.

Java deliberately uses deforming temporary probes and a rigid reconstructed
car. A temporary difference between them is not automatically a bug, and a
blanket zero-penetration requirement is not an established invariant of this
solver. The evidence is the resulting repair/contact sequence and its angular
response, not penetration alone. The coarse authored update often observes
several corners together and skips this particular intermediate sequence.

## Preserved rate candidate

The candidate treats the **entire compression-driven turn** as an authored
angular rate, including the response to existing overlap. Positional projection
remains unscaled. With the v64 reference-displacement calculation unchanged:

```
contact_turn = h * (Phi(reference_corrected) - Phi(reference_free))
```

This removes the isolated fast repair turn. A real-simulation regression first
checks that both reference chords are stretched and no new impulse occurred;
it then verifies the one-degree/authored-update weak response. The v64 clock
turns 20.256° in 0.08648 authored updates and fails. The candidate passes.

However, this changes the later contact sequence substantially. The surviving
incoming channels are not transferred coherently into the rigid motion while
some corners are already rebounding. The last initially incoming corner can
remain unresolved for hundreds of milliseconds; this is not just a smaller
endpoint error:

| Larger fall, same initial conditions | Stable v64 | Rate candidate |
| --- | ---: | ---: |
| 120 Hz, last initially falling corner receives its first reflection | 50 ms | 550 ms |
| 240 Hz, same event | 45.83 ms | 825 ms |
| 120 Hz rebound clearance | 829.88 cm | 242.55 cm |
| 240 Hz rebound clearance | 423.67 cm | 102.83 cm |

Java's clearance is 846.48 cm. The smaller fall also loses much of its rebound.
The candidate remains preserved for joint testing with the missing
contact/probe-to-chassis relationship before replacing stable handling.
Neither a bounce gain nor a contact batching deadline was added to compensate.

The remaining question is how the source's temporary deformation and rigid
reconstruction should exchange motion during partial contact. A position-only
clamp would not establish that transfer: it could hide overlap while leaving
the stored corner channels inconsistent. Likewise, changing the weak angular
curve just to bring the other corners down would be a different model choice.
Keep both clock interpretations available while testing that boundary.

## Reproduction

```sh
cargo test -p nfm-sim --lib the_shared_post_impact_window
cargo test -p nfm-sim --lib report_shared_post_impact_grouping -- --ignored
```

The report writes `nfm-grouping-phases.csv` and `nfm-grouping-angles.csv` under
the system temporary directory. It covers only 50 ms after the frozen impact,
with separate free, overlap, motion and applied angular contributions, plus
new-impact and positional-repair masks. Heights and complete-race endpoints
are not acceptance targets.

The rate-only v65 checkpoint's full unit suite reports 258 passes, 18 failures and 58 ignored
checks. Seven previously passing recovery/landing checks fail with that
interpretation. The candidate-specific weak-rate regression passes; the stable
clock fails it, reflecting the different overlap-response contract.

The stable branch's diagnostic refactor has a byte-identical 20,208-row matrix
before/after. With the subsequent motion-decomposition checks, its unit suite
reports 267 passes, the same 11 existing failures, and 59 ignored checks.
Java-reference integration, rollback and strict Clippy
pass. The default physics has not been changed by this investigation.
