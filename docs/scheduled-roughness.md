# Rough-road disturbance clock

This defaults on independently of `experimental_scaling`, in the race table:

```toml
[race]
tick_hz = 120
scheduled_roughness = true
```

Set `scheduled_roughness = false` for per-tick disturbances. This remains an
experiment to compare while playtesting, not
an assertion that the arbitrary-rate rough-road model is complete.

## What runs between disturbances

Java attempts four random wheel-velocity assignments during each eligible rough
surface update, inside its ordered supported-wheel/grip loop. Those assignments
can overwrite one another; they do not guarantee a visible bounce every update.
The [source assignment](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836)
sets a velocity, rather than accumulating acceleration.

With scheduling enabled, complete four-assignment groups occur at the authored
`1100 / 53` updates per second. Strength remains unscaled. On every configured
physics tick, including ticks without a group, ordinary gravity, movement, input,
contact and rate-based grip continue. The rough surface stays active. Existing
wheel motion is neither reset nor held. There is no extra grip on a burst tick.
Normal grip therefore damps the disturbance between groups; its high-rate
interaction with the assignments can still differ from the coarse Java loop.

The clock advances even off rough ground or in the air. Events without eligible
support are discarded, not queued for landing. No additional random draws decide
whether an individual assignment happens. The first group remains interleaved
with the source wheel loop, preserving its ordering.

Events run on the first physics update crossing their due time, with up to one
configured tick of quantization. At 20 Hz, one update can cross two due times;
extra complete groups coalesce without extra grip or intermediate movement.
At 21 Hz, the small cadence difference can occasionally produce an update with
no group. This is disturbance scheduling, not a hidden physics substep.

The setting is distributed with race content and selected by the host or dedicated
server. The phase is part of snapshots and state hashes for rollback. Matching
builds are required. The setting was introduced with content fingerprint v51 /
protocol 98; current physical-state changes use v54 / protocol 101.

## Original scheduler verification and observations

The measurements below record the original scheduling revision. For the current
linear-motion contract and qualification boundaries, see [the model audit](physics-model.md).

Six simulation regressions cover uninterrupted movement/grip, complete bursts,
airborne skipping, coarse-step events, exact native-update on/off equivalence,
and phase restoration/replay across 20–240 Hz. A production simulation test runs
30 four-second rough-road cases across both rough grades, five rates and three
seeds through the existing motion observer without relaxing its alarms.
Manifest and multiplayer tests exercise distribution of the enabled setting.

The optional report `report_scheduled_roughness_comparison` compares both modes.
For grade 3, five seconds and eight seeds, mean physical horizontal speed changes
from 92.59 to 156.23 at 120 Hz and from 65.46 to 158.18 at 240 Hz. At 21 Hz it
remains about 198.86. Body-lift RMS changes from 17.78 to 26.02 cm at 120 Hz,
versus about 29.40 cm at scheduled 21 Hz. These observations do not establish
correct handling or justify strength tuning. A physical-speed gap remains;
playtesting should judge whether the spacing and damping feel appropriate.
The [subsequent traction trace](scheduled-rough-traction.md) finds less supported
acceleration rather than direct forward momentum loss, and isolates small hops
that the coarse source clock does not resolve.

The full simulation suite still has the same 14 existing failures (212 pass,
48 ignored). This option does not resolve the outstanding physics investigations.
