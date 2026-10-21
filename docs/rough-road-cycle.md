# One asymmetric rough-road burst: contact and grip handoff

Baseline: `547c5e3`, protocol 43. This follows the
[rough-road feedback investigation](rough-road-feedback.md). Production physics,
source formulas and acceptance thresholds remain unchanged. Temporary stage
logging and the Java-skin comparison were reverted before regression checks.

## Reproduction

```sh
cargo test -p nfm-sim --all-features --lib report_asymmetric_rough_cycle -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib trace_asymmetric_rough_cycle -- --ignored --nocapture --test-threads=1
```

The diagnostic generates one **real source-step burst**, starting Tornado at
scalar/forward speed 200, full power and flat full support. It then clones the
complete resulting car/adapter/RNG state into each clock. A long existing rough
cooldown suppresses subsequent bursts. Held throttle drives the ordinary movement
solver; AI, walls, added support triangles, race completion and power/stunt updates
are excluded. This is an isolated motion test, not a complete race comparison.

Three burst seeds run with the Rust source-step clock and configured
20/21/59/120/144/240 Hz. Independent windows end after 1/2/4/8/16/32 source
intervals, clipping only the final configured step. A one-source-interval window
at 20 Hz is omitted: clipping it to exactly `scale == 1` would select the special
integral source path and mislabel that result as configured execution.

The Java-skin comparison changes only the global-ground contact call's
`source_skin` argument to `true`, as described in the earlier investigation.
The matched-time report has 123 cases per contact rule. Source-step results
remain identical between the two rules.

[Matched-time measurements](measurements/rough-road-cycle-2026-10-21.csv) retain
all 246 cases. `-1` denotes an event not observed within that window. Grip columns
sum positive/negative changes in mean forward wheel velocity. In this flat,
straight, single-car scenario, those changes come from the drive/grip phase;
there is no wall/slope response or steering to conflate with them.

## The first contact fork

Seed 0's actual post-burst vertical wheel velocities are:

```text
[-6.462766, 0, 0, -32.31383]
```

Source references: [vertical grip](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L787),
[ground capture/projection](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L883),
and [chassis alignment](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274).

All wheels start on the plane at y=250 cm. The solver advances their positions,
then applies grip using the previous `mtouch`, then projects contacts. The raw
position and the velocity used to decide acquisition therefore come from
**different points in the same update**.

The [retained first-step stage records](measurements/rough-road-first-contact-2026-10-21.csv)
show:

| Clock/rule | Raw y, weak wheel 0 | Raw y, strong wheel 3 | Vertical velocities after grip, wheels 0 / 3 | Acquired wheels | Full support afterward |
| --- | ---: | ---: | ---: | ---: | --- |
| Source | 250.5372 | 224.6862 | 0 / -5.3138 | 3 | no |
| 20 Hz, configured | 250.6946 | 223.8680 | -0.0000 / -4.2950 | 3 | no |
| 120 Hz, configured | 249.5923 | 245.1212 | -1.7930 / -27.6440 | 2 | no |
| 120 Hz, Java skin | 249.5923 | 245.1212 | -1.7930 / -27.6440 | 4 | yes |

Coordinates are down-positive. Java acquires points above y=245 inside its
five-centimetre skin regardless of separating velocity. At the source interval,
the strong wheel has already moved about 25.31 cm upward and cannot be captured.
At 120 Hz it has moved only 4.88 cm, so the same source rule captures it. The
configured separating-wheel exception instead allows it and the weak wheel to
rise, reducing contact to two wheels and losing full-support grip on the next tick.

The contact fork appears **before** chassis reconstruction. Reconstruction cannot
be its original cause in this example, although it feeds back into later contacts.

### The spatial skin creates a rate-dependent capture threshold

For a wheel initially on the plane with upward velocity magnitude `u`, the
configured gravity/position extension gives the pre-contact displacement:

```text
downward displacement = -u * d + 3.5 * d² + 3.5 * d
```

Here `d` is elapsed time in source-update units. To leave a five-centimetre skin
in that step requires approximately:

```text
u >= 5 / d + 3.5 * (d + 1)
```

At one source interval that threshold is 12 authored velocity units. At 120 Hz it
is about 33.01, and at 240 Hz about 61.62. Thus a fixed spatial capture followed
by position clamping can swallow a kick at high rates even when that same kick
launches a wheel in Java. This is a consequence of how the source uses the skin,
not an error in the isolated gravity integrator.

For seed 0 with the Java skin at 120 Hz, the body stays at y=206 throughout the
16-source-interval trace. The kick velocities are gradually absorbed while every
step reprojects the wheels to the plane and keeps grip enabled. That good-looking
forward-speed result is **not** faithful kick/ride behavior.

## Asymmetry also changes the input to chassis alignment

At the source interval, one large vertical grip increment cancels the weak kick.
At 120 Hz the smaller rate-scaled increment leaves it active. In the first contact
step, the unchanged Java compression/fallback selector consequently chooses
-1 degree for pitch/roll in the source path, but a +1-degree fallback candidate
in configured 120 Hz execution, applied there as +0.172956 degrees.

The fallback candidates tie in magnitude. The source's existing first-pair tie
order encounters different nonzero candidates because the weak velocity survived.
Changing the tie breaker or multiplying the angular response would alter a rule
that is correctly ported; it would not address why its inputs differ.

With the Java skin all four wheel positions are projected and near-level snapping
clears that first angular increment. With separating-wheel release only two are
projected, so the increment survives and affects the next geometry reconstruction.
These branches explain why a small first contact difference can persist beyond
the original kick.

## The traction deficit persists through reacquisition

At 16 source intervals (770.909 ms), with later rough bursts still suppressed:

| Burst seed | Source full-support return (ms) | 20 Hz return (ms) | 120 Hz return (ms) | Source / 20 / 120 final forward wheel velocity |
| --- | ---: | ---: | ---: | ---: |
| 0 | 144.545 | 150 | 225 | 244.00 / 244.27 / 234.42 |
| 1 | 240.909 | 250 | 300 | 245.00 / 245.31 / 230.52 |
| 2 | 96.364 | 100 | 166.667 | 244.00 / 243.75 / 237.44 |

These are first return times after losing full support; transition timing remains
quantized to the selected clock. The delays of 50–75 ms relative to configured
20 Hz exceed one 120 Hz tick. The source and configured 20 Hz are close in these
cases, while the configured 120 Hz trajectory has longer partial contact.

For seed 0, positive forward grip transfer totals 41.00 / 41.27 / 31.42 units
respectively. Full-support time is 674.545 / 670.909 / 554.242 ms. Body travel is
35.530 / 35.577 / 34.411 m. Thus the discrepancy is already measurable after one
burst, before repeated roughness can amplify it. It affects physical wheel motion
and position, not just the scalar speed counter.

## Implications for an eventual adaptation

Follow-up: [the timestep-scaled margin experiment](rough-road-margin.md) preserves
strong kicks but does not resolve their contact/traction discrepancy. No production
change was adopted; the separating-wheel exception also remains provisional.

The narrow investigation now identifies an actual mechanism:

1. Java's kick, previous-support grip, capture skin and projection were coupled
   at a roughly 48 ms update interval.
2. At smaller steps the kick moves a wheel less before acquisition, while the
   preceding support gate permits only a smaller grip increment.
3. Source-style acquisition can repeatedly erase the separating displacement.
   Releasing the wheel preserves that motion but changes support and the next
   grip opportunity, as well as the angular/reconstruction feedback.
4. The altered partial-contact duration leaves a physical traction deficit that
   survives reacquisition. Repeating bursts compounds it.

This is not evidence for weakening kicks, deleting speed resets, changing pair
selection, or adding a model-specific speed bonus. Restoring the Java skin alone
also fails to preserve the kick in the seed-0 high-rate case.

A coherent next candidate should distinguish **separating motion/projection** from
**the near-surface support used by driving**, then test their combined response.
That is a model hypothesis, not yet a qualified implementation. A support policy
must not supply grip during genuine flight or erase the source's rough-road
character. Simply scaling a spatial margin by `dt` is not automatically a time
conversion; its meaning must be defined first.

Keep Java's source branch/order and the narrow movement boundary readable. Judge
any candidate against these short cycles, full random rough-road ensembles,
ordinary flat contact, jumps, slopes, mixed-angle landings and rollback. Matching
one endpoint or retaining forward speed while swallowing the bump is insufficient.
