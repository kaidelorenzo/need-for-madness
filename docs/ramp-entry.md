# Ramp-entry overrotation

A playtest reported ordinary road ramps flipping cars at 120 Hz, and small
flat-topped ramps sometimes swallowing/flipping cars even near 21 Hz. These
are separate reproduction questions; fixing the first does not qualify the second.

## Reproduced high-rate failure

The focused probe loads the actual `ramp30.rad` used on stage 1. Tornado Shark
approaches straight at full power, with throttle and no trick input. From the
same full-speed approach, the prior configured solver reached 171 degrees of
physical pitch at 120 Hz, overturned and briefly moved backward. The source-step
path reached 42 degrees and the configured 21 Hz path about 50 degrees without
overturning. These are Rust executions of the original-update and configured
paths, not new Java race recordings.

The cause isolated by the change is the chassis angular response at
[Mad.drive L1274](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274).
Java obtains a signed integer angle from wheel-pair compression, or a one-degree
fallback, chooses the stronger pair and adds that angle to physical pitch/roll.
The adapted solver time-scaled the fallback but applied the full compression
candidate at every configured tick.

The compression calculation is an arcade angular steering command, not an
exact geometric constraint: it chooses sign from wheel velocity ordering, uses
only the pair's distance, and does not rotate the projected contact points to
match its result. Smaller movement steps can reduce the candidate, but do not
make this nonlinear, integer-quantized command proportional to elapsed time.
Repeated full commands over-rotate an otherwise ordinary ramp interaction.

Protocol 50 time-scales the selected command in both branches, using the existing
`authored_updates_per_second / tick_hz` conversion. Source candidate arithmetic,
integer narrowing, pair selection, rotation signs and source-step results stay
unchanged. Contact projection and restitution stay immediate. There are no
ramp-specific multipliers, angle clamps, pose fitting or extra update clocks.
The obsolete distinction between compression/fallback adapter types is removed.

In the reproduced full-speed case, the change reduces the 120 Hz peak pitch to
about 23 degrees and the car stays upright. Matching the source's exact peak or
jump distance is not an acceptance target.

## Checks and limits

The enabled regression exercises the actual standard ramp and flat-topped double
ramp (`ramp30` and `dramp15`) at 20, 21, 30, 60, 120, 144 and 240 Hz. Two approach
speeds and three initial phases check that straight approaches remain upright,
keep moving forward and clear the obstacle. They do not require matching endpoint
coordinates or angle budgets across rates.

Optional reports also inspect the asymmetric `dhilo15` and seven car models in
three lanes of the ordinary table ramp:

```sh
cargo test -p nfm-sim --all-features --lib report_authored_ramp_entry -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib report_table_ramp_lanes -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib report_stage_2_table_ramp -- --ignored --nocapture
```

One known pre-existing case remains: Tornado Shark approaching the asymmetric
high/low ramp at 20 Hz, initial speed 100 and approach phase 140 can overturn.
It fails with both the previous and revised rotation rules; the original-step
path remains upright. It is not included in the standard/table-ramp regression
or silently fixed with another constant. The actual stage-2 probe checks all 16 cars at 21/120 Hz, with three lanes,
six sampling phases and three small heading offsets (1,728 approaches). Neither
the previous nor revised rotation rules reproduced the reported intermittent
low-rate table-ramp glitch in that matrix. Landing, trick inputs, contact with
other cars and larger approach errors remain possible reproduction differences. The reports are diagnostics, not claims of complete
physics or all-car ramp qualification.

The canonical 2,000-tick replay changes intentionally to
`7331219634065885741`; deterministic replay remains exact at each configured
rate. Content fingerprint namespace v13 and protocol 50 reject older simulation
builds. No snapshot state or format change is needed.

## Remaining intermittent high-rate flips

The centered, full-speed regression above does **not** qualify intermittent ramp
flips. A broader throttle-only diagnostic varies all 16 cars over eight authored
ramps, four initial speeds, three lanes, four phases and three headings (18,432
approaches at 120 Hz). It finds 59 overturns whose corresponding configured
21 Hz and source-step approaches stay upright. These counts describe the tested
matrix, not a general probability of flipping during play.

One reproducible Tornado Shark case uses `dramp15` (object 28) at z=9000:
initial x=300, z=5141, yaw=-6 degrees, speed=200, power=98, holding throttle only.
The 120 Hz run reaches about 85 degrees pitch and 94 degrees roll, versus about
21/35 degrees at 21 Hz and 21/20 in the source-step execution. The previous
regression checked centered entries; its report also omitted peak roll. The
broader diagnostic records both axes and initializes heading and wheel velocity
together. The cause of this remaining failure is not yet isolated, and this
investigation adds no new gameplay adaptation.

```sh
cargo test -p nfm-sim --features legacy-oracle report_oblique_ramp_entries -- --ignored --nocapture
cargo test -p nfm-sim --features legacy-oracle report_ramp_trick_transitions -- --ignored --nocapture
```

The second report presses trick for 100 ms at different points on a ramp while
continuing to hold throttle. Many resulting rotations also occur in the original
update path: Java latches aerial trick mode, and the held up input then rotates
the car even after the trick button is released. This must be distinguished from
uncommanded ramp overrotation; a flip following a trick press alone does not
establish a port defect. The throttle-only reproduction above needs no trick input.


## Full-landing and instantaneous-rotation investigation

The original diagnostics stopped at z=14000. Some full-speed jumps had not
landed there. The broad and trick-transition reports now continue to z=20000
(or six seconds), recording sign-invariant quaternion rotation between ticks.
They distinguish the source's explicit 180-degree self-righting action from
ordinary chassis rotation, and do not confuse Euler angle wraps with a snap.

With the unchanged contact/alignment solver, the expanded 18,432-approach
matrix records 155 overturns, including 147 whose 21 Hz and source-step
comparisons remain upright. There are no non-recovery single-tick rotations
above 90 degrees; the largest rendered orientation change is about 40.6 degrees.
Sixty explicit self-righting events occur after capsizing. Trick-transition
reports likewise show no unexplained single-tick 180-degree rotation. These
results identify a fast landing instability, not proof that the separately
reported instantaneous takeoff/trick-button failure has been reproduced.

The known Tornado case is stable through takeoff and flight. On landing, three
wheels rebound while the fourth retains downward velocity. Compression-driven
pitch/roll grows rapidly as that corner remains unsupported. The eventual
literal 180-degree recovery must not be mistaken for the initiating failure.
The interaction of contact projection, wheel velocity signs and reconstructed
chassis orientation still needs isolation before changing its response.

Disposable experiments were rejected: source-only horizontal traction, a
starting-orientation reconstruction offset, and releasing separating wheels
from the flat contact skin moved failures between cases without resolving the
instability. Scaling the slope penetration kick by elapsed time made the matrix
worse. Separating pre-contact angular commands from the contact delta also made
stability substantially worse. None of these changes is in the gameplay solver.
No phase-specific multiplier, rotation clamp or fitted endpoint is introduced.

One independent timer defect is fixed in protocol 52 / content namespace v14:
returning upright now clears fractional `capsized_time` even when its integer
`capcnt` mirror is zero. A regression fails with the old guard at 60 Hz and
checks reset and continuous self-righting delay at 20–240 Hz. The error retained
less than one authored update; it does **not** explain the principal ramp flip.
The broader landing/roll instability remains unresolved.
