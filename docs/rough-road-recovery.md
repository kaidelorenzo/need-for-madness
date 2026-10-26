# Rough-road landing and self-righting

Revised physics is the default. The current behavior is described in the
[physics audit](physics-audit.md#bug-2-poor-recovery-after-a-rough-ground-landing).
The earlier scaling trials below are historical and do not describe the current
solver.

The regression uses the authored `bumproad.rad` collision mesh, Tornado Shark,
seed zero, a drop from solver Y = -100, 135° roll and forward wheel speed 50.
Neutral inputs must recover half a second of sustained supported upright motion
within six seconds. It checks the actual ECS simulation and car pose, not a
match against another timestep or a Java trajectory.

```sh
cargo test -p nfm-sim --all-features rough_road_overturned_landing
cargo test -p nfm-sim --all-features tiny_residual_wheel_motion
cargo test -p nfm-sim --all-features revised_recovery_counts
```

The source rule converted negligible wheel-velocity differences into a minimum
one-degree angular step. Revised mode now derives rotation from the actual
integrated/projected wheel geometry. The chassis origin is also reconstructed as the inverse of its wheel transform,
removing tilt-dependent movement unrelated to wheel velocity. The recovery clock
additionally accepts real partial support instead of requiring the driving full-support latch. Its
supported-time delay, start-speed threshold and half-roll remain unchanged.
No upright pose reset, freeze period or recovery-specific force tuning is added.
The unchanged 21 Hz and 120 Hz car-motion regressions pass. A 90-case matrix
checks both inverted orientations, three slow speeds, three seeds and
20/21/60/120/240 Hz against the same six-second recovery criterion.

Optional measurements and a per-tick trace remain available:

```sh
cargo test -p nfm-sim --lib report_rough_landing_recovery -- --ignored --nocapture
cargo test -p nfm-sim --lib trace_rough_road_self_righting -- --ignored --nocapture
```

The report includes 21/120/240 Hz, 135°/180° rolls, several slow launch speeds and
three seeds. These observations are not trajectory acceptance targets. The slow
oblique 240 Hz case originally ejected the car far above its drop height; its
named regression now passes after correcting chassis reconstruction. Separate
motion tests check that tiny wheel velocities do not create visible rotation
and that a tilted free-falling car does not move against its wheel velocities.
Other collision/landing scenarios remain under investigation.

## Rejected trials

The Java chassis heuristic combines a geometry-derived compression angle with
a signed one-degree fallback. Applying compression angles without timestep
scaling improved this settling example, but failed the existing straight ramp
entry sweep through 240 Hz, causing upside-down and backwards entries. That
trial was reverted.

A second trial scaled compression angles by the square root of elapsed source
time, while keeping the one-degree fallback proportional to elapsed time. This
was motivated by the small-compression behavior of `acos(1 - compression)`.
It passed the existing simulation suite and straight-ramp sweep, but did not
consistently improve recovery: some moving, capsized bumpy-road cases accumulated
less recovery time. That local approximation does not establish a sound extension
of the complete solver, so it was also reverted.

Those trials were superseded by signed wheel geometry and the partial-support
recovery rule above. Further work must identify a reproduced motion defect. Any retained adjustment needs
a mechanical explanation and checks for tilted settling, supported capsized
recovery, ramp entry and trick engagement. The report is diagnostic, not an
assertion that trajectories at different rates must coincide.
