# Where scheduled rough-road acceleration diverges

Investigation after `b1401fd`. No runtime physics changes were made in this
investigation. A subsequent [authored gravity-flow experiment](authored-gravity-flow.md)
addresses the integration-order difference described below. The
scheduled disturbance clock remains enabled by default and grip remains a
bounded velocity correction multiplied by elapsed time.

## Forward momentum is not being removed

The production simulation starts from rest, with held throttle, Tornado Shark,
flat grade-3 ground, no steering, distant checkpoints and scheduled disturbances.
A two-second phase trace at 21/120/240 Hz across three seeds accounts for every
change in forward wheel velocity:

- Every forward change occurs in the tyre-grip phase and is nonnegative.
- Free motion, floor collision, alignment and reconstruction make no forward
  velocity changes in these cases.
- Final forward wheel velocity equals the sum of the grip transfers.
- Observing the phases leaves complete snapshots identical to an unobserved run.

Mean final forward velocity is 188.26 at 21 Hz, 148.77 at 120 Hz and 154.81 at
240 Hz. These are acceleration differences, not a direct loss of forward
momentum at a collision or a reconstruction error. This conclusion is scoped to
this straight, flat probe, not every rough-road encounter.

The active regression is
`scheduled_rough_acceleration_is_accounted_for_by_supported_grip`. It checks the
accounting and observer neutrality; it does not enforce matching trajectories
or preserve a particular unwanted contact sequence.

## Full-road exclusions

The five-second, eight-seed report repeats the current scheduled-road baseline
and excludes either power decay or scalar-speed reconciliation **inside the test
only**. Mean physical speed and actual grip-enabled time are:

| Rate | Normal physical speed | Constant-power physical speed | No-reconciliation physical speed | Normal grip-enabled fraction |
| --- | ---: | ---: | ---: | ---: |
| 21 Hz | 198.86 | 200.11 | 203.01 | 23.57% |
| 120 Hz | 156.23 | 155.55 | 146.73 | 14.35% |
| 240 Hz | 158.18 | 157.58 | 131.77 | 13.85% |

Power stays near 97–98, so depletion does not explain the gap. Disabling scalar
reconciliation does not restore physical motion at high rates. It keeps the
scalar demand higher but also changes kick strength, which depends on scalar
speed, and therefore changes later contact. These exclusions are not independent
additive effects and must not be interpreted as a percentage attribution.

The lower actual grip duty is a concrete limit on acceleration. It does not
justify multiplying grip by the inverse duty or restoring unsupported traction.

## A small hop the coarse clock never sees

A narrower probe sets all four vertical wheel velocities to the same upward
value on smooth flat ground, starting with full support and physical speed 200.
There are no later rough assignments, turns, roll or pitch. It uses whole
production ticks nearest 150 ms: three source updates (144.55 ms), three 21 Hz
updates (142.86 ms), eighteen 120 Hz updates, or thirty-six 240 Hz updates.

For an upward velocity of 6 authored units:

| Clock | Peak lift in window | Grip-enabled time | Final forward velocity |
| --- | ---: | ---: | ---: |
| Rust source-update path | 0 cm | 144.55 ms | 208 |
| Default 21 Hz | 0 cm | 142.86 ms | 207 |
| Default 120 Hz | 2.06 cm | 108.33 ms | 208 |
| Default 240 Hz | 2.31 cm | 108.33 ms | 208 |

The small example demonstrates lost contact time; its final speed is **not** a
large discrepancy. With an upward velocity of 12, the source path rises 5 cm and
has two supported grip updates in this window. The 120 Hz path rises 9.26 cm and
has no grip-enabled update yet; its physical forward speed remains 200 versus
208 for the source path. Rotation is zero in both examples. One-wheel and
diagonal patterns are also reported; they need not produce the same contact loss
as a whole-body hop.

Independent extracted Java runs confirm the source-update rows. The two new
three-update fixtures `rough_small_kick6.csv` and `rough_small_kick12.csv` join
the existing bitwise movement-reference test. They compare poses, support flags,
scalar speed, wheel velocities and RNG; they are not Rust-generated reference
values.

### Why the rates differ

Java applies gravity to velocity **before** moving the probes:

```
vertical_velocity += 7 * elapsed_authored_updates
position += vertical_velocity * elapsed_authored_updates
```

An upward velocity of -6 becomes +1 at the native source update. The probe never
rises. At 120 Hz the gravity increment is about 1.21; the first velocity is still
-4.79 and a short hop is resolved. This is a consequence of coarse semi-implicit
integration, not evidence that either gravity or the assigned kick needs another
tick multiplier.

There is also an existing intentional source difference. Java uses its preceding
full-support latch for grip and its five-unit floor reach even while departing.
The experimental path rejects separating speculative contacts and clears stale
full support before grip. The coarse source can damp a departing wheel during
that extra supported update; the fine experimental path can remain airborne
instead. Do not attribute every difference to rate alone, or reintroduce airborne
forces silently to fit this report. See also
[the earlier reacquisition investigation](rough-road-reacquisition.md).

## Next design question

The useful next target is **traction eligibility during compliant partial
contact**, not grip strength or a forward-speed multiplier. Determine which
corners actually remain supported and what traction they should contribute while
the car rocks. That could preserve driving through small road disturbances
without granting traction to a genuinely airborne car. It would be a deliberate
contact-model change requiring its own tests for ramps, jumps, settling and
recovery, not a correction to the units of the current grip operator.

The findings explain a mechanism for the gap; they do not establish that every
additional fine-rate hop is a gameplay bug or that this mechanism explains all
of the five-second discrepancy. Judge the resulting rough-road feel in playtests
before deciding how much of the source's coarse contact behavior to preserve.

## Reproduce

```sh
cargo test -p nfm-sim --lib rough_diagnostics::scheduled -- --include-ignored --nocapture
cargo test -p nfm-sim --features legacy-oracle --test physics four_wheel_movement_matches_java_reference
cargo run -p nfm-tools -- oracle
```

The optional report writes `nfm-scheduled-rough-traction.csv` in the system temp
directory. It records every solver phase, wheel velocities, scalar speed, pose,
contact flags, actual grip eligibility, disturbance phase and pending handoff.
The exclusion report is eight seeds over five seconds; the detailed production
trace is three seeds over two seconds. No endpoint budget was relaxed.
