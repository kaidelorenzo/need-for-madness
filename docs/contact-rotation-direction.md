# Contact rotation direction

The [clock audit](landing-rotation-clock.md) evaluates the shortening gate in
authored reference geometry. The [subsequent re-entry fix](contact-reentry.md)
corrects the geometric direction to start from the saved rigid pose, rather
than the deformed free probes used here. Measurements below are historical.

The experimental path now chooses the direction of contact-compression rotation
from the projected wheel-pair geometry. Free-flight rotation keeps its existing
velocity-based sign. The source/ordinary path is unchanged.

## Bug and reproduction

The [landing matrix](landing-comparison-matrix.md) found an independent Tornado
case: pitch 25 degrees, roll 40 degrees, downward velocity 80 source units,
75 units of initial clearance, flat floor and neutral input.

After its first rebound, all four stored vertical velocities can be upward
while one reconstructed corner remains slightly below the floor. The next
contact pass projects that corner upward. Previously the compression-to-angle
calculation used the **post-impact relative velocities** to choose its turn.
Those velocities describe the rebound, not the direction of the positional
correction. In this case they turn the corner back into the floor.

The saved 240 Hz run grows from about 0.69 cm to 2.06 cm penetration in one
step. Subsequent projection and reconstruction repeat the error, with angle
and penetration growing rapidly into an inversion. The problem is also
visible at 120 Hz as multiple uncommanded turns. More ticks give this feedback
more opportunities to grow; this is not evidence that restitution needs a
rate-dependent multiplier.

The local regression advances the actual simulation for three seconds and
checks every occurrence of its separating, supported, mildly tilted penetrating
state. It fails on the previous engine, passes now, and verifies exact replay
from the restored pre-contact snapshot. The earlier first-occurrence-only
probe was insufficient: an earlier contact in the same drop was healthy.

## Change

For a free pair edge `e`, corrected edge `e + d`, and a unit rotation axis `a`,
an infinitesimal turn changes the edge by:

```text
d_edge = (a × e) * d_angle
```

Consequently the sign of `d · (a × e)` selects the turn that locally reduces
error toward the projected edge. The solver uses that direction when contact
projection contributes positive squared shortening. A zero directional
component retains the previous sign. A uniform translation of both endpoints
has no directional contribution.

The pitch axis is the yaw-rotated chassis X axis. The roll axis is the chassis
Z axis transformed through pitch and yaw, matching the source's rotation order.
The result is mapped back through the source's existing inverted-pose signs
before their usual application. This avoids treating a world-coordinate
vertical correction as a fixed global roll/pitch direction. Axis construction
uses the existing deterministic sine/cosine tables.

The compression magnitude, elapsed-time clock, weakest unequal-velocity slew,
equal-velocity guard and strongest-pair selection are unchanged. So are normal
collision impulses, restitution coefficients and origin reconstruction. There
is no fitted landing-height constant, angular cap, extra contact loop or new
persistent state. This is still a local geometric direction rule, not a full
rigid-body constraint solver; coupled contact and reconstruction remain imperfect.

## Qualification

Experimental motion-alarm counts from the same 20,208-row matrix:

| Cases | Hz | Before | After |
|---|---:|---:|---:|
| Controlled contacts, 2,160 per rate | 21 | 0 | 0 |
| Controlled contacts | 60 | 116 | 22 |
| Controlled contacts | 120 | 205 | 4 |
| Controlled contacts | 240 | 331 | 0 |
| Authored ramps, 96 per rate | 21 | 0 | 0 |
| Authored ramps | 60 | 3 | 0 |
| Authored ramps | 120 | 25 | 0 |
| Authored ramps | 240 | 37 | 0 |

All runtime observations remain finite. At 120 Hz, the saved slanted case's
physical first-rebound roll/pitch travel falls from about 402/642 degrees to
52/41 degrees. Its maximum observed penetration falls from 71.75 cm to 12.50 cm.
At 240 Hz penetration falls from 77.34 cm to 2.48 cm and the later rapid
inversion is gone. Both original active motion regressions now pass.

This does not equalize bounce height: minimum-probe clearance in this case is
still about 81/62/51/38 cm at 21/60/120/240 Hz, versus 83 cm in Java. It also does
not remove all penetration: the existing landing sweep remains seven passing,
six failing and two ignored cases. Penetration counts can worsen in some groups
while motion and recovery improve; the generated report retains these metrics.
No endpoint or motion thresholds were loosened.

The four remaining 120 Hz motion alarms are extreme combined-angle, high-speed
raised-edge landings for Tornado and Nimi. Their first alarm is a 90-degree
physical rotation step. Other rates retain failures too, including 22 controlled
motion alarms at 60 Hz. They require separate inspection rather than a claim
that all landings are fixed. Rough-ground sampling still uses one seed.

A clean pre-change checkout's all-feature simulation suite reports 174 passing,
27 failing and 37 ignored tests. This revision reports 178 passing, 25 failing
and 38 ignored: two new regressions pass, two existing experimental ramp failures
are resolved, and the staged diagnostic report is ignored. There are no newly
failing names. Remaining failures include penetration, recovery, flight and wall
cases. Java oracle checks and all 2,160 source-control cases pass.

```sh
cargo test -p nfm-sim --all-features a_separating_supported_corner
cargo test -p nfm-sim --all-features projected_corner_turns
cargo test -p nfm-content --test landing_matrix
cargo test -p nfm-sim --all-features report_slanted_contact_stages -- --ignored --nocapture
NFM_LANDING_REPORT=/tmp/nfm-landing-direction.tsv cargo test -p nfm-content --test landing_matrix report_landing_comparison_matrix -- --ignored --nocapture
```

The test-only staged trace records pre-alignment orientation, candidate turns,
post-contact wheel velocities, free points, projected points and reconstructed
points. It uses the simulation's single-threaded test schedule and contributes
no production state or logging. Raw traces and full matrix outputs stay in
`/tmp`; the report command also writes a Markdown summary.

The `[race] experimental_scaling = true` path is now enabled by default. Set
it to false for baseline comparisons. Content fingerprint v40 and wire protocol 87 reject mixed physics builds.

The [follow-up phase trace](slanted-landing-step-trace.md) expands this diagnostic
to Java-verified solver phases and an impact velocity budget. It isolates a
separate, large free-rotation clock difference after the first partial impact.
