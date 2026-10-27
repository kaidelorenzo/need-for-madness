# Whole-bounce rotation and response timing

These are measurements of the fallback-only revision. See the current
[compression-response clock](compression-response-clock.md) for the subsequent
implementation, new observations and remaining qualification.

This measures the engine after the fixed-fallback clock change (`557e887`).
It adds observations and a source-reference regression, not a new physics rule.

## Observation window

The controlled Tornado drops have neutral input, initially equal downward wheel
velocities, no horizontal motion and no yaw response. A source update supplies
the same pre-impact state to each configured rate. The Java rows come from the
independent `drop_side`, `drop_combined` and `drop_pitch60` fixtures; regenerating
all three with the extracted Java `Runner` reproduces them exactly.

The observer begins with the first impact. It remembers which probes have
reflected, waits for all four to have reflected and for the car to leave
contact, then stops at the next ground contact. This avoids mistaking the gap
between staggered initial impacts for completion of the bounce. A three-second
configured-time observation limit reports incomplete scenarios explicitly.

For each physical/visible roll and pitch axis it records signed net rotation
and total absolute angular travel. Wrapped source angles are unwrapped per
step. Travel before the returning impact is recorded separately from travel
including that impact's response. These are per-axis metrics, not a combined
three-dimensional rotation angle. The whole-bounce tests are not an assertion
that different tick rates must follow the same trajectory.

```sh
cargo test -p nfm-sim --all-features report_whole_bounce_rotation -- --ignored --nocapture
cargo test -p nfm-sim --all-features trace_whole_side_bounce -- --ignored --nocapture
cargo test -p nfm-sim --all-features source_whole_bounce_rotation_matches_the_java_trace
```

The active source regression repeats the entire side rebound in the actual
simulation and checks physical/visible travel, net rotation, elapsed time and
maximum clearance against the Java trace. It also independently checks the
observation: Java moves from roll 90 to -13 before returning, then to -6 on
contact. That is 103 degrees before return, 96 degrees net through contact,
and 110 degrees total travel including its seven-degree reversal.

## Side-drop measurements

| Engine | Lowest-probe peak clearance | Roll travel before returning contact | Roll travel including returning contact | Net roll through returning contact |
| --- | ---: | ---: | ---: | ---: |
| Java | 298.57 cm | 103.00 degrees | 110.00 degrees | -96.00 degrees |
| Rust 20 Hz | 291.13 cm | 102.49 degrees | 103.53 degrees | -101.45 degrees |
| Rust 21 Hz | 302.26 cm | 103.82 degrees | 117.65 degrees | -90.00 degrees |
| Rust 60 Hz | 221.51 cm | 104.22 degrees | 104.57 degrees | -103.87 degrees |
| Rust 120 Hz | 179.38 cm | 102.70 degrees | 102.87 degrees | -102.53 degrees |
| Rust 240 Hz | 167.02 cm | 102.44 degrees | 102.53 degrees | -102.35 degrees |

Visual travel through return is 108 degrees in Java, about 117.65 at 21 Hz,
102.87 at 120 Hz and 102.53 at 240 Hz. The physical/visible followers can differ
during flight even when their accumulated endpoints are similar.

The side-drop total is already close. Calling the problem simply "too much
rotation at high rates" is misleading. The distribution of that rotation over
time differs, and the returning contact can reverse or snap orientation by a
different amount. Peak clearance is measured under the lowest support probe;
it also depends on orientation, not just vertical kinetic energy.

Other approaches do not all share the same agreement:

| Initial pose | Engine | Roll/pitch travel through return | Peak clearance |
| --- | --- | --- | ---: |
| Roll 40, pitch 20 | Java | 40 / 26 degrees | 74.93 cm |
| Roll 40, pitch 20 | Rust 120 Hz | 57.86 / 38.03 degrees | 109.15 cm |
| Pitch 60 | Java | 0 / 80 degrees | 158.27 cm |
| Pitch 60 | Rust 120 Hz | 0 / 69.93 degrees | 110.61 cm |

Thus a universal upward rebound multiplier would be especially inappropriate:
the combined case already rises higher at 120 Hz.

## What still depends on update frequency

Temporary branch instrumentation of the existing solver, subsequently removed,
identifies the selected roll candidate in the side case. The maintained per-step
trace reproduces its actual physical changes without that instrumentation:

| 120 Hz step | Contact | Physical roll change | Ending roll |
| --- | --- | ---: | ---: |
| First pair hits | Yes | -12 degrees | 78 degrees |
| Next step | No | -43 degrees | 35 degrees |
| Next step | No | -29 degrees | 6 degrees |

The two airborne changes are compression-derived candidates, not the fixed
fallback. They occur in approximately 16.7 ms combined. Subsequent nearly-rigid
steps use the already-corrected fallback of about -0.173 degrees per step.
The remaining pair hits at an incoming roll of 5.14 degrees. Java instead has
its first impact at 90 degrees and the remaining pair's at 38 degrees.

After all four have reflected, Java's mean upward wheel velocity is about
65.02 source units/update. At 120 Hz it is 50.01. The unchanged angle-dependent
restitution receives different impact angles; there is no additional timestep
multiplier in the impulse. This accounts for a substantial part of the lower
bounce, while subsequent rotation/pose reconstruction affects measured clearance.

The specific frequency-dependent operation is the compression-to-angle feedback:
each tick rebuilds a rigid wheel patch, advances endpoints, and directly adds
`acos(current separation / rest separation)` to physical orientation. Shorter
steps reduce endpoint travel but do not proportionally reduce this nonlinear
angle. The [isolated derivation](landing-rotation-scaling.md#compression-already-depends-on-elapsed-time-nonlinearly)
shows the small-compression `sqrt(dt)` dependence and source endpoint aliasing.
Consequently, rotating by nearly the same total amount does not imply that its
timing, impact angles or rebound impulses are rate independent.

This identifies a mechanism, not a requirement to make every trace match Java.
Whether the earlier rotation is an undesirable gameplay effect still needs
playtesting. We should preserve the distinction between that question and a
numerical difference alone.

## Additional multiplier trials

Temporary whole-bounce runs kept the fixed fallback scaled and multiplied only
the integer compression candidate. All edits were removed after measurement:

| 120 Hz side-drop candidate | Incoming angle at last initial impact | Peak clearance | Total roll travel through return |
| --- | ---: | ---: | ---: |
| Current unmodified compression | 5.14 degrees | 179.38 cm | 102.87 degrees |
| Compression multiplied by `dt` | 19.43 degrees | 209.44 cm | 98.93 degrees |
| Compression multiplied by `sqrt(dt)` | 7.66 degrees | 186.71 cm | 102.25 degrees |

These do not qualify either multiplier. The `dt` trial did not complete the
240 Hz pitch-60 rebound within the observer's three-second window; other cases
also changed. A regression elsewhere alone does not prove an adaptation wrong,
but improved side-drop height alone does not establish it as the correct rule.

The next angular adaptation should address the timing of compression feedback
while retaining a reasonable whole-bounce rotation, rather than fitting height,
reducing restitution, delaying collisions, or adding an angular cap. No further
production scaling was introduced by this investigation. Existing physics
failures remain visible; the new source regression, reports and Clippy pass.
