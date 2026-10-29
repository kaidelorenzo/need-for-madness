# Authored angular response as a rate

This records the original rate-law checkpoint. The later
[near-rest correction](contact-response-boundaries.md#continuous-weak-response-near-rest)
replaces the experimental one-degree minimum with a size-relative weak fallback.
The [current model](physics-model.md) is the normative contract.

The `[race] experimental_scaling = true` path (now the default) now separates free angular
response from the geometric change caused by contact projection. The ordinary
Java port is unchanged. This replaces the free-motion law in
[compression-response-clock.md](compression-response-clock.md).

## Why change it?

The [Java-verified slanted landing trace](slanted-landing-step-trace.md) isolates
the state just after the first partial impact. In the old experiment, advancing
48.18 ms in one step leaves roll/pitch at 21/12 degrees; six substeps leave
3.864/2.588 degrees. Final wheel velocities agree. The fine simulation flattens
before the next pair strikes, reducing its angle-dependent restitution.

The old clock scales sampled squared compression before converting it to an
angle. Squared free shortening has the form `A h - B h²`. Its sign can change
with step size: a full authored update can reach Java's weak response while
substeps still produce strong rotation. This is not a missing bounce multiplier.

## Response law

Wheel velocities retain their authored-update units. For each original wheel
pair, compute the unrounded Java compression response from the current rigid
geometry and those rates, independently of the configured step size:

```text
dy = dx sin(roll) cos(pitch) - dz sin(pitch)
u = vertical_velocity[j] - vertical_velocity[i]
q_reference = (dx² + dz² + 2 dy u + u²) / L²
Phi(s) = asin(sqrt(clamp(s, 0, 1)))
free_rate = Phi(1 - q_reference)
```

`dx,dz` are local anchor differences and `L` is the source pair's rest length.
Using local geometry avoids extracting a response rate from already integrated,
rounded world coordinates. Translation and heading do not change this curve.

Integrate this rate over elapsed authored time `h`, then apply the observed
change from contact projection once:

```text
contact_change = Phi(1 - q_projected) - Phi(1 - q_free)
rotation = h free_rate + contact_change
```

The two latter ratios use actual free and projected points in this update.
At `h=1`, free plus contact recovers the combined unrounded source compression
response, apart from floating-point geometry differences. This is an authored
response curve used as a rate, not an extra speculative simulation step.

The existing equal-post-velocity guard, strongest-pair selection, tie handling,
weak one-degree-per-authored-update slew and
[contact-direction correction](contact-rotation-direction.md) remain. The
experimental path retains fractional angles; the ordinary port retains Java's
integer narrowing and threshold. No new setting, persistent state, angular cap,
bounce coefficient or hidden low-frequency loop is introduced.

Two trial laws extrapolated squared free strain and combined contact with that
extrapolation. Both fixed the isolated example but could cancel actual contact
correction and worsened penetration. The selected split keeps the authored free
rate separate from the actual geometric contact change.

## Qualification and remaining regressions

The actual-simulation partial-impact regression now preserves the weak authored
response across 1, 2, 6, 12 and 24 subdivisions of the same elapsed interval.
It also checks exact restore/replay. A separate regression changes world
position and heading. Analytic rate checks cover three relative velocities,
three bank angles and seven rates from 20 through 240 Hz. Their tolerance is
unchanged; the expected curve now comes from the authored response rather than
the superseded continuous-limit formula. The old implementation fails these
regressions.

For the saved slanted Tornado landing:

| Simulation | Old clearance | New clearance |
|---|---:|---:|
| Java | 82.94 cm | unchanged |
| 21 Hz experiment | 81.35 cm | 82.09 cm |
| 60 Hz experiment | 62.14 cm | 74.41 cm |
| 120 Hz experiment | 50.65 cm | 73.42 cm |
| 240 Hz experiment | 38.37 cm | 52.12 cm |

At 120 Hz the mean outgoing upward speed becomes 31.02 source units versus
Java's 29.36. This restores most of the velocity deficit without fitting an
endpoint, but does not qualify all bounce heights or impact geometry.

**Compared with the preceding experiment, penetration and recovery regress.** In the 2,160-case controlled matrix at
120 Hz, median maximum penetration increases from 2.91 to 12.63 cm; the 95th
percentile changes from 50.50 to 50.73 cm. Upright recoveries fall from 1,339 to
1,316. In 96 authored-ramp cases, the 95th percentile increases from 14.15 to
27.85 cm and recoveries fall from 91 to 80. The same ramp recovery count at
240 Hz falls from 84 to 74. Motion alarms fall to zero at every measured rate
for both groups, but absence of an alarm does not imply acceptable contact.

The follow-up [contact-projection investigation](contact-projection-rotation.md)
finds no high-rate amplification in five short landing scenarios and makes no
additional physics change. It also compares these aggregate measures against
Java and ordinary 21 Hz: overall penetration and stable-contact observations are
better at experimental 120 Hz, despite the regression against the preceding
experiment. These descriptive measures are not acceptance criteria. Retain the
angular-rate improvement; use concrete unwanted gameplay to select further fixes.
This remains experimental, but is now enabled by default. Use
`[race] experimental_scaling = false` for baseline comparisons.

## Reproduction

```sh
cargo test -p nfm-sim --all-features free_compression_uses_the_authored
cargo test -p nfm-sim --all-features partial_impact_free_rotation
cargo test -p nfm-sim --all-features authored_free_rotation
cargo test -p nfm-sim --lib report_post_impact_free_rotation_subdivision -- --ignored --nocapture
cargo test -p nfm-sim --lib report_slanted_contact_stages -- --ignored --nocapture
cargo test -p nfm-content --test landing_matrix -- --ignored --nocapture
```

The complete simulation library currently reports 182 passed, 24 failed and
39 ignored. No new failing test names appear relative to the preceding commit;
one prior angular-overresponse failure now passes. The landing sweep remains
7 passed, 6 failed and 2 ignored. Existing contact failures are retained.
Content fingerprint v41 and wire protocol 88 prevent mixing simulation versions.

## Airborne contact coupling follow-up

The [large-fall investigation](high-fall-ghost-contact.md) exposed a mismatch
between this angular clock and independently integrated virtual wheels. The
experimental path now uses the same passive angular response to predict the
rigid airborne contact shape. It keeps source compliance near support and
source impact impulses, then commits the combined angular response once.
This addresses a reproduced remote second kick without changing restitution.
