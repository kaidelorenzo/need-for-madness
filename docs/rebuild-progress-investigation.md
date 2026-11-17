# Pending-wheel progress across rigid rebuilding

Follow-up: the [bounded probe-reset clock study](probe-reset-clock-investigation.md)
extends the short causal handoff to full falls, ramps, unsupported flight and a
721-case matrix. It distinguishes per-tick rigid reconstruction from resetting
temporary geometry, with no runtime change.

This investigation returns to compression-only motion after the broad stretch
experiments. It changes no runtime physics/defaults, impulses, snapshots or
agreement (v107 / wire 146). It adds short reproductions and a bounded diagnostic
handoff using the existing test probe-offset facility.

## Where progress disappears

The temporary probes and retained rigid anchors follow different motions:

```
free_i = rigid_start_i + channel_travel_i
projected_i = free_i + contact_correction_i
new_centroid = mean(projected)
new_rigid_i = new_centroid + final_rotated_local_offset_i
```

The next update starts from `new_rigid_i`. The individual channel is retained,
but the difference between `projected_i` and `new_rigid_i` is not stored. There
is no additional "pull this wheel upward" operation: relative temporary travel
is discarded while the chosen rigid shape is rebuilt around the shared centroid.

In the saved 20 m fall's selected 120 Hz update, positive Y points downward:

| Contribution | Pending corner's vertical travel |
| --- | ---: |
| Free temporary probe | +33.915 cm |
| Shared centroid | −5.382 cm |
| Relative travel retained by rigid rotation | +5.189 cm |
| Contact mean correction | 0 |
| Coordinate inverse mean shift | 0 |
| Floor-rebuild shift | 0 |
| Actual rigid-anchor travel | **−0.193 cm** |

The free relative travel is about +39.298 cm; about 34.108 cm of it is absent
from the rebuilt shape. The pending channel remains positive and is bit-identical
before/after reconstruction. Subsequent gravity continues advancing that channel.
This is position/representation loss, not a velocity reset or a timer waiting to
release a bounce.

## A short same-state comparison

Freeze a naturally reached compression-only state after three channels have
reflected, with a pending corner whose free descent is rebuilt upward. Restore
that identical state for every continuation, retaining channels, pose and RNG.
Observe exactly 25 ms:

| Saved control | 40 Hz: one step | 120 Hz: three steps | 240 Hz: six steps |
| --- | --- | --- | --- |
| 75 cm combined fall | Pending channel reflects | No pending reflection | No pending reflection |
| 20 m combined fall | Pending channel reflects | No pending reflection | No pending reflection |

For the large fall, the pending rigid anchor begins about 63.95 cm above the
source's five-centimetre contact skin. The single coarse free prediction travels
102.37 cm downward and reaches the surface before reconstruction. The first
120 Hz prediction travels only 33.92 cm and does not reach the skin. Rebuilding
then loses most of its relative progress before the next prediction begins.

The pending channel's ending gravity advance agrees across the same physical
duration, within f32 arithmetic roundoff. There is no contact projection or floor
repair during the three small baseline updates, and reconstruction does not
alter their channels. Their combined rigid-anchor movement is about 8.13 cm
**upward**, even though every free prediction for that corner is downward.

A vertically translated control places the same state 40.96 m farther from the
floor. The coarse update also discards probe progress there: its temporary probe
moves about 102.37 cm down, while its rigid anchor moves about 14.03 cm up.
Successful coarse-step contact therefore does not mean that coarse rebuilding
retains the independent wheel trajectory. The longer free prediction simply
reaches the surface before that deformation is discarded.

Changing step size also reevaluates the nonlinear angular operator at different
poses. The paired-rate observation alone does not isolate every effect of
subdivision; the next intervention specifically checks the discarded geometry.

## Bounded causal handoff

For only the next two/five diagnostic handoffs, restore the previous projected
shape before the next free prediction:

```
residual_i = previous_projected_i - previous_rebuilt_i
centered_residual_i = residual_i - mean(residual)
next_temporary_start_i = next_rigid_start_i + centered_residual_i
```

The actual body pose and channels are not rewritten by the handoff. The existing
contact detector, restitution and compression rule execute normally. The first
update is identical in both branches. Only subsequent temporary starting points
differ. The offset is held solely by the test harness; no runtime state is added.

| Saved control | 120 Hz handoff: pending reflection | 240 Hz handoff: pending reflection |
| --- | ---: | ---: |
| 75 cm combined fall | 25 ms | 20.83 ms |
| 20 m combined fall | 16.67 ms | 16.67 ms |

The corresponding ordinary small-step controls have no pending reflection during
that 25 ms interval. Restoring the discarded geometry is enough to change the
existing collision decision, without stretch or a fabricated fourth impulse.
This supports the reset as a causal part of the delay.

The observer explicitly separates the rigid entry anchors from offset temporary
probe starts. Their coordinates are different in the handoff branch; treating
probe-to-rebuild differences as actual body displacement would overstate motion.
The report includes both starting gaps and measures rigid travel from the actual
rigid anchors.

This handoff is **not** a qualified persistent-probe implementation. The angular
calculation was designed around fresh rigid starting geometry, and this short
experiment defines neither a long-term deformation law nor a release/reset
lifetime. Prior persistent-patch experiments had those unresolved problems.
The result establishes causality, not a ready game fix.

## Independent Java evidence

The existing pinned `landing_native_phase_gap101_steps.csv` fixture contains the
same qualitative cancellation. The new active check first compares the complete
source-shaped Rust trace against every Java phase, then examines source updates
4 and 5. This is a different initial fall from the 20 m control above, so its
numbers are evidence of the mechanism, not a matched cross-rate comparison.

| Java update | Pending probe's free descent | Rebuilt anchor travel | Travel after removing source inverse's common drift |
| --- | ---: | ---: | ---: |
| 4 | +58.00 cm | −7.74 cm | −6.29 cm |
| 5 | +65.00 cm | −1.75 cm | +0.72 cm |

The free/projected points agree and the channels remain unchanged across
reconstruction. Removing the source inverse's common drift leaves an upward
rebuild in update 4 and only a small fraction of predicted descent in update 5.
The already-repaired Java coordinate approximation is not the full explanation.
No new Java fixture was generated or adjusted to fit the Rust result.

This establishes that the mechanism exists in Java. It does not classify all
of Java's discarded temporary deformation as a bug, or identify another algebra
error in the current exact inverse.

## Finding and remaining design boundary

The collision predictor can advance an independent channel toward a surface,
while rigid reconstruction gives the next prediction a different starting path.
At coarse resolution, contact can occur before that mismatch is exposed; finer
resolution repeatedly exposes it between contacts. There is no newly identified
missing time multiplier, duplicate rotation or special pending-wheel reset here.

A local repair needs to define how unresolved channel motion and collision
trajectories remain consistent across rigid rebuilding. The short handoff proves
where to investigate, but silently persisting all probe geometry would redefine
the source state model. Any retained deformation needs a physical/numerical role
and lifetime; any channel rewrite needs to account for the motion it changes.
Elevated-platform edges, repairs/teleports, unsupported flight and source-shaped
angular behaviour would all need qualification for such a candidate.

## Reproduction and verification

```sh
cargo test -p nfm-sim --all-features --lib rebuild_progress -- --include-ignored --nocapture
```

The three active checks reproduce the subdivision discrepancy, establish the
bounded handoff's causal effect and independently qualify the Java cancellation.
The explicit report writes `nfm-rebuild-progress-loss.csv` under the system
temporary directory, separating rigid/probe gaps, shared translation, contact,
inverse, rotation and floor contributions.

The full simulation suite passes 651 active unit tests and 36 integration tests,
with 153 ignored tests. Strict all-target/all-feature simulation Clippy,
formatting and whitespace checks pass. These diagnostics do not change or
requalify the recorded v107 real-content AI regressions.
