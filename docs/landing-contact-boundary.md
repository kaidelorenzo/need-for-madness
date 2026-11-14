# Where the saved landing first separates under subdivision

This follows the [identical-state handoff study](landing-state-handoffs.md).
It adds a focused component reproduction and an exact-duration partition report.
This report explicitly selects `wheel_rotation = "compression"`. The ordinary
game now defaults to `"compression_with_stretch"`; the table below is not a
measurement of that default. The investigation itself changes no runtime physics,
flags, restitution or contact rules.

## Start from independently verified Java state

The neutral Tornado Shark continuation starts immediately after two native
updates, at roll 10°, pitch 7°. Three channels have already reflected. Corner 0
is at world Y = 183.10274 cm, with downward velocity 109 cm/authored update;
the four-channel mean is upward at approximately −31.999. The native state and
its following update are checked against `landing_long_rebound_visual.csv`,
generated from the pinned, unmodified Java methods.

Every continuation restores this same snapshot. The report subdivides exactly
one authored interval, rather than comparing a rounded number of configured
ticks. One interval is approximately 48.18 ms; six subdivisions are approximately
124.53 Hz, **not exactly 120 Hz**. The existing configured-120-Hz report remains
the comparison for the real runtime rate.

## The contact decision changes before angular response

For the adapted constant-gravity predictor, corner 0 reaches the exterior edge
of Java's five-unit contact skin when:

```
y0 + v0*h + 3.5*h*h = 245
```

The solution is approximately 26.88 ms after the saved state. A complete source
update predicts past that point and reflects the channel immediately. A half
update ends after 24.09 ms, before reaching the skin. Thus just two subdivisions
are enough to miss that first-update contact; no extreme simulation rate is
needed.

| Continuation | First prediction duration | Corner-0 free Y | Reflected on first update? | First reflection after saved state |
| --- | ---: | ---: | --- | ---: |
| Original source | 48.18 ms | 299.10 cm | Yes | 48.18 ms |
| Adapted, one update | 48.18 ms | 295.60 cm | Yes | 48.18 ms |
| Adapted, two subdivisions | 24.09 ms | 238.48 cm | No | 385.45 ms |
| Adapted, three subdivisions | 16.06 ms | 219.82 cm | No | 417.58 ms |
| Adapted, six subdivisions | 8.03 ms | 201.37 cm | No | 441.67 ms |
| Adapted, twelve subdivisions | 4.02 ms | 192.21 cm | No | 449.70 ms |
| Adapted, twenty-four subdivisions | 2.01 ms | 187.65 cm | No | 455.72 ms |

These are measured event times for a deliberately isolated state, not desired
timings or estimates of frequency in ordinary play.

The active test also evaluates Java's kick-then-drift prediction
`y0 + (v0 + 7*h)*h`. It gives the same first-update contact classification for
all tested subdivisions. Changing gravity integration is therefore not the
cause of this particular split. Contact is decided before pair rotation; the
first-contact difference cannot be caused retroactively by the subsequent
angular curve, body follower or reconstruction.

## Why the next prediction does not finish the original downward travel

In the two-subdivision control the first free point reaches Y = 238.48, but
rebuilding puts the retained corner at Y = 176.72. The next update starts from
that rebuilt corner, not the previous free point. After one complete authored
interval, the retained corner is at Y = 164.79, the pending channel is still
downward at 116, and mean channel velocity is upward at approximately −24.999.

This is not a second impulse stored by reconstruction. Its input and output
velocity channels are identical. The source-shaped rigid reconstruction retains
the centroid and angular response, rather than all four independent probe
movements. The still-downward channel is applied to a freshly rebuilt corner
on every update; it eventually reaches the contact skin during the return from
the earlier rise. The existing phase-budget tests trace that later reflection.

Importantly, the two-subdivision first update turns pitch only −4.70° and roll
−0.50°. The large 120-Hz early angular response is not required for the late
contact to appear. This does not establish that the nonlinear angular clock
is ideal; it separates that open question from this first contact decision.

## Consequence for further work

This case supplies no evidence for another missing multiplier. It demonstrates
a timestep-sensitive interaction between individual contacts and Java's temporary
probe reconstruction, including when the gravity convention is controlled.
The normal source staggered rebound remains a mechanic to preserve. Changing
how independent wheel movement survives a rigid rebuild would require a justified
contact adaptation, rather than being presented as an obvious time conversion
or an established Java bug. No replacement solver or selectable experiment is
introduced by this investigation.

```sh
cargo test -p nfm-sim --all-features contact_boundary
cargo test -p nfm-sim --all-features report_saved_contact_partition_boundary -- --ignored
```

The report writes `nfm-saved-contact-partition.csv` under the system temporary
directory. It includes the first prediction/projection/rebuild, angular turns,
state after one exact interval, and the remaining channel's first reflection.
The active component test qualifies the analytical entry boundary, agreement of
the two gravity orderings on contact classification, unchanged pose through the
contact decision, and unchanged channels through reconstruction. It does not
require a particular delayed-rebound duration as desirable behavior.
