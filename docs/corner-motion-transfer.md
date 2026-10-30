# Corner motion and the rigid reconstruction handoff

Historical checkpoint: the [current v68 foundation](physics-model.md) retains
Java's temporary probes and endpoint response. Persistent-patch/peak behavior
and the results below are preserved on `experiment/persistent-impact-patch`;
they are not the current baseline.

Historical investigation: the statements below describe the v64/v66 checkpoints.
The [v67 experimental implementation](experimental-landing-handoff.md)
now includes the peak/rate candidate and saved probe travel behind the existing
experimental flag.

The [shared post-impact trace](post-impact-reconstruction.md) explains where
contact grouping first differs. This follow-up separates two causes of the
motion discarded while rebuilding a rigid car. Stable v64 physics is unchanged.
The preserved `experiment/overlap-angular-rate` branch continues as model v66 /
protocol 113 with the peak-response candidate below.

## Separate incompatible deformation from rigid motion

The diagnostic projects the four vertical channels onto equal-weight rigid
translation, roll and pitch modes. Equal weights follow the source centroid
average; this is a measurement reference, not a proposed inertia model.

Use local anchor coordinates about their centroid, including asymmetric cars.
For current roll `r`, pitch `p`, and angular rates in radians/authored update:

```
a[k] = x[k] cos(r) cos(p)
b[k] = -x[k] sin(r) sin(p) - z[k] cos(p)
rigid_vertical[k] = mean_vertical + a[k]*roll_rate + b[k]*pitch_rate
```

A two-variable least-squares solve finds the representable motion. The remaining
component is orthogonal to rigid motion. Its rank check uses floating-point
precision, not a gameplay threshold; unobservable poses return no fit rather
than inventing a physical fallback. Tests verify centroid preservation,
orthogonality, exact preservation of representable motion and idempotence.

For the saved large-fall state, corner 3 has the following rates in cm per
authored update. Actual rigid travel is measured from a real contact-free tick,
with the known half-step gravity contribution removed:

| Motion field | Corner channel | Best rigid fit | Incompatible component | Actual rigid travel |
| --- | ---: | ---: | ---: | ---: |
| One rebounding corner | -123.474 | -37.000 | -86.474 | +133.781 |
| Two corners on the same side rebound | -123.474 | -123.474 | 0 | +48.648 |

Y is down: the virtual corner requests upward travel while its reconstructed
rigid counterpart moves downward. Crucially, **the second field has no twist**.
Removing incompatible deformation alone cannot repair this handoff.

The equal-weight fit would require roughly -122.9°/-53.5° per authored update
in roll/pitch for the first field, and -210.0°/0° for the second. The source-style
curve instead produces about -1°/-1° and -1°/0°. Those fit rates are not being
installed in the engine: doing so would replace its arcade angular law, with
substantial handling consequences. Nor is the mean translational velocity wrong;
the source's mean is preserved.

## A specific endpoint blind spot

For an initial pair edge `e` and relative vertical travel `u` over an authored
reference update:

```
q(t) = |e + (0,u,0)*t|² / rest_span²
t_closest = clamp(-e.y/u, 0, 1)
```

The pair can shorten, pass its closest separation, then re-expand before `t=1`.
Java samples the final length and selects its one-degree fallback if that
endpoint is stretched. Our reference-unit rate faithfully retained this alias.
It did not retain the compression traversed inside that reference interval.

![Unrounded reference compression and its sampled endpoint](figures/compression-endpoint.svg)

The plot uses the frozen one-corner state. It is an algebraic reference chord,
not an actual bounce trajectory. A separate real side-drop reproduction reaches
a 43.09° closest-compression response while its endpoint rule returns about 1°.

## Preserved peak-response experiment

The v66 experiment evaluates the exact minimum chord length over `0 <= t <= 1`
for both the free and corrected reference trajectories, then uses the existing
rate integration. It introduces no gain, collision deadline, hidden substep loop
or velocity cap. Positions and source restitution are unchanged.

This intentionally changes a source behavior: the descending/re-expanding part
of the endpoint curve no longer erases an earlier compression maximum. It is
not an exact authored-Hz port. The ordinary comparison path still is.

The real side-landing regression fails with the v65 endpoint rule (about 1°
versus 43.09°) and passes with peak evaluation. Expanding weak-mode subdivision,
world-position/heading invariance, source controls and exact replay remain
separate checks; no motion/penetration budget was increased.

For the combined-angle larger fall used in the preceding investigation:

| Measure | Rate-only v65 | Peak + rate v66 | Stable v64 |
| --- | ---: | ---: | ---: |
| Last initially falling corner reflects, 120 Hz | 550 ms | 291.67 ms | 50 ms |
| Same event, 240 Hz | 825 ms | 295.83 ms | 45.83 ms |
| Rebound clearance, 120 Hz | 242.55 cm | 335.05 cm | 829.88 cm |
| Rebound clearance, 240 Hz | 102.83 cm | 285.87 cm | 423.67 cm |

The smaller fall improves from 8.49/2.92 cm to 51.82/40.59 cm at 120/240 Hz.
Java's corresponding smaller/larger clearances are 82.94/846.48 cm. The new
candidate narrows the rate-only contact-timing disagreement, but does not yet
recover source-like complete landings. Its coarse smaller fall also rotates
107.8° over the rebound, versus stable v64's 47.8° and Java's 50°: handling
qualification remains necessary.

A controlled combination with peak evaluation and the stable unscaled-overlap
clock also remains short on the larger fall (333/411 cm at 120/240 Hz). Thus
restoring that clock alone does not resolve the remaining transfer. Both
effects must be understood together rather than fitting restitution to height.

## Reproduction

The reproduction commands below apply to the stable branch's measurement code.

```sh
cargo test -p nfm-sim --lib vertical_motion
cargo test -p nfm-sim --lib report_corner_to_chassis_transfer -- --ignored
```

The bounded `nfm-corner-transfer.csv` report separates requested, representable,
incompatible and actual rigid motion for the shared one-corner rebound and a
twist-free two-corner control. The measurement code is test-only. The next
handoff experiment must account for the representable motion gap as well as
twist, while preserving the chosen angular handling deliberately.

One focused next candidate is to retain the virtual displacement discarded by
rigid reconstruction while a partial-contact episode still has unresolved
corners. That would let an incoming probe accumulate its actual travel even
when the reconstructed centroid has started rising. Contacts would still occur
on their real simulation ticks, without batching them or waiting for a deadline.
Its release rule, commanded rotation and rollback state would need explicit
tests; neither a permanent soft body nor a new force coefficient is implied.

The [retained-displacement investigation](probe-displacement-investigation.md)
now tests that candidate without adding production state. It substantially
improves the peak-response experiment's contact timing and clearance, while
exposing a large unresolved offset when the carry ends. It is preserved as
evidence, not installed as another default physics layer.

## Verification snapshot

Stable measurements add three projection-reference tests and one ignored bounded
report: **267 passes, the same 11 existing failures, 59 ignored checks**. No
runtime physics or network version changes are made on the stable branch.

The v66 candidate reports **263 passes, 13 failures, 58 ignored checks**, versus
258/18/58 at its rate-only checkpoint. Two failures remain beyond the stable
failure set: separating-corner penetration feedback and an unreachable rigid-
floor reaction. Neither assertion was weakened. All 9,024 experimental matrix
cases remain finite with zero motion alarms; source/ordinary rows remain
unchanged. Strict Clippy and source/replay checks pass. The experiment remains
separate because the transfer gap and coarse rotation still need qualification.
