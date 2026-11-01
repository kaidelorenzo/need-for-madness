# Cardinal wall contact

This documents the wall-repair investigation. The older
[rough-road/wall review](physics-contacts.md) describes historical implementations.
As of v83, enable these behavior changes with `[race] java_bug_fixes = true`;
with bug fixes disabled, either scaling setting executes the source-shaped rules.
The [option audit](physics-options.md) records the separation.

## What Java actually does

The headless oracle now executes 244 complete movement updates from the pinned
[Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L988)
implementation, across 61 initial setups. Rendering/recording are adapters,
not rewritten collision formulas. Power is held at 98. `WallMotionRunner.java`
covers four cardinal normals, radii 100/287/600, mixed normal wheel velocities,
separating overlap, back-side arrivals, resting drive pressure, and slow/fast
impacts. Rust's source path checks pose, wheel velocities, speed, damage, skid,
support flags and the next RNG sample. Existing fixtures were not changed.

These original Java defects are reproduced at its authored update boundary:

| Case | Source observation |
| --- | --- |
| Mixed wheel velocities, +X face at zero | The contacting wheels already have -10 normal velocity, so projection is skipped despite the shared mean moving inward at 45. After one update the front probes are 44 cm inside the wall. |
| Radius-287 separating overlap | An outward velocity of -10 becomes -23 on the contacting pair. The radius exception applies another impact while already separating. |
| Radius-287 back-side arrival | A car starting at Z=200 with outward velocity -10 ends at Z=-69 in one update. The one-sided face is applied without checking its approached side. |
| Uniform fast impact | Front wheels rebound to -30 while rear wheels retain +100, leaving the shared translation moving inward at +35. A large source position correction can obscure that velocity mismatch at coarse steps. |

The original code moves all horizontal probes with the mean wheel velocity,
but tests eligibility and applies restitution using individual wheel velocity.
It also translates selected other probes during projection, distorting their
relative geometry. Alignment/reconstruction can subsequently undo clearance.
These are general inconsistencies, not quantities that need a `dt` multiplier.

Steering against a wall is a separate high-rate amplification. At Java's authored
rate the source trace escapes; at 120/240 Hz the source-shaped Rust path keeps
rearming collision speed reconciliation on small drive-generated contacts. Its
three-second steering scenario moves only 9.05 cm sideways at 120 Hz. More
frequent impacts prevent speed and steering from developing normally.

## Bug-fixed response

`legacy_physics/walls.rs` owns a temporary per-update contact context. It records
the pre-control physical probes, momentum immediately before tyre correction,
and the finite cardinal faces actually contacted. It adds no persistent state,
background timer or secondary simulation loop.

1. Decide entry geometrically: a probe crosses a one-sided face from its front.
   An individual outward velocity cannot veto position correction when the
   shared translation still moves that probe inward. Back-side arrivals do not
   acquire the face just because they are inside its tracker volume.
2. Translate the complete temporary patch along the face normal. This retains
   relative wheel geometry. After alignment, constrain the rebuilt rigid probes
   against the same finite faces, preventing reconstruction from undoing the
   correction. Other finite wall ends stay traversable.
3. Separate pressure from impact using momentum before this update's tyre
   correction. Pure drive pressure removes the contacted wheel's inward normal
   velocity without adding restitution, impact damage or `skid = 2`. A real
   incoming velocity of 0.5 still qualifies; there is no tuned speed threshold.
   Already-outward wheels receive position correction without another impulse.
4. For a genuine impact, retain Java's per-wheel response, coefficient, damage
   calculation and random calls. Then finish the shared translational rebound.
   If inward mean velocity before the impulse is `v` and Java's impulse factor
   is `f`, its target is `v - f * max(v, 0)`. Apply only the missing outward change
   as a common normal-velocity offset to all four wheels. This preserves their
   differences, which supply Java's collision yaw, and never undoes a stronger
   existing rebound. Position-only corrections and pressure do not do this.

The restitution factor remains an event response, with no time scaling,
threshold, artificial collision cooldown or fitted angular bound. Correcting
shared translation is intentional: preserving a wheel rebound while the car
continues moving into the wall would retain the source inconsistency.

## Qualification

Actual simulation checks cover:

- Separating-wheel clearance, no false impulse/damage, back-side freedom,
  steering away and pressure versus a genuine slow impact.
- 28 fast impacts across 20/21/59/60/120/144/240 Hz, requiring the car's actual
  translational velocity to rebound. The earlier geometry-only prototype failed
  this check at 20 Hz; completing the mean response fixes it.
- 504 tilted/inverted/heading/radius/translated-track setups, checking physical
  rigid probes for four updates with an independent f64 observer. The 0.1 cm
  allowance covers f32 world coordinates/trig interpolation, as in landing tests.
- Finite wall ends and simultaneous perpendicular faces.
- Exact GGRS replay of separating contact and steering pressure, with the flag
  off/on at 20, 21, 120 and 240 Hz.
- Nimi's full Stretch wall-and-rails navigation at 21 and 120 Hz. The experimental
  scenario now passes; the unchanged baseline remains stuck at 120 Hz.

In the bounded three-second steering trace, sampled peak sideways displacement
is about 13.33 m at 21 Hz, 12.01 m at 120 Hz and 12.43 m at 240 Hz. These are
observations, not fitted cross-rate targets. The pass condition is escaping by
more than one car width. Existing ramp, rough recovery and all 5,208 experimental
neutral-landing checks remain passing.

This qualifies the tested cardinal-face interactions. It does not establish
complete correctness for sloped contacts, fast crossings that skip the original
tracker-volume broad phase, or arbitrary overlapping/infeasible wall volumes.
Playtesting should check collision feel and corner cases on real tracks. The
full suite still exposes baseline physics and AI failures; none was hidden by
relaxing its motion or completion assertions.

```sh
cargo test -p nfm-sim --all-features wall_motion_and_source_defects
cargo test -p nfm-sim --all-features wall_contact_tests::experimental_
cargo test -p nfm-sim --all-features wall_contacts_replay
cargo test -p nfm-content --test loading experimental_nimi_clears
cargo run -p nfm-tools -- oracle
```
