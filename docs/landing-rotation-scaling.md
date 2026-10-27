# Landing rotation: separating the two source branches

This page records the investigation and first fallback-only follow-up. The
current [compression-response clock](compression-response-clock.md) implements
the subsequent derived free-motion conversion and separating-contact fix.

This follows the [contact-grouping investigation](landing-contact-grouping.md).
It investigates the current source-shaped response after the speculative
angular model, height correction and contact-margin scaling were removed in
`2e775a7`. The investigation itself did not change production physics. Its
follow-up implements only the fixed fallback clock, as described below.

## Source calculation

[Mad.drive L1274–1339](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274)
evaluates four wheel pairs after movement and contact projection. Each candidate:

1. Returns zero if stored vertical velocities are equal.
2. Computes `r = current pair separation / authored rest separation`.
3. Returns a signed one-degree correction when `r >= 0.9998`.
4. Otherwise returns signed `acos(r)` in degrees, narrowed to an integer.

The strongest candidate for each axis wins. The source uses the same map in
flight and contact. The correction is not an explicit angular-velocity state.

## Fixed fallback

A controlled airborne case starts at pitch -20 degrees with wheel velocities
`[0, 0, -5, -5]`, far from every surface. Over approximately a quarter second,
the current path rotates at -21, -60, -120 and -240 degrees/second at the
corresponding configured rates. Scaling **only the fallback** by authored
elapsed time gives approximately -20.75 degrees/second at every tested rate.

This is direct evidence of update-count dependence independent of landing
contacts, restitution or collision grouping. The existing active
`experimental_airborne_rebound_does_not_accelerate_with_tick_rate` regression
already exposes the problem. Scaling that fixed correction is a defensible
angular-slew interpretation; it is not evidence for scaling all compression.

## Compression already depends on elapsed time, nonlinearly

The maintained diagnostic runs actual simulation steps from equal geometry and
velocities, without ground contact:

```sh
cargo test -p nfm-sim --all-features report_free_fall_pair_rotation -- --ignored --nocapture
cargo test -p nfm-sim --all-features report_airborne_rebound_rotation -- --ignored --nocapture
```

For a 45-degree bank and a five-unit vertical velocity difference:

| Rate | First-step angular change | Change divided by timestep |
| --- | ---: | ---: |
| 21 Hz | -13 degrees | -273 degrees/second |
| 120 Hz | -5 degrees | -600 degrees/second |
| 240 Hz | -3 degrees | -720 degrees/second |

The right column is the **local first-step response**, not a sustained trajectory
or a proposed target. Smaller steps reduce the candidate, but not proportionally
to their duration. For rest separation `L`, bank `a`, relative downward speed
`dv` in the compressing direction, and elapsed authored time `dt`:

```text
r² = 1 - 2 sin(a) (dv/L) dt + (dv/L)² dt²
acos(r) ≈ sqrt(2 sin(a) (dv/L) dt)     for small compression
```

Thus the smooth, unrounded candidate is locally proportional to `sqrt(dt)`,
not `dt`. Multiplying that angle by another `dt` is not generally the same as
integrating a timestep-independent angular rate. Integer narrowing and the
0.9998 branch threshold further affect small responses.

There is also endpoint aliasing. With the same 45-degree geometry but a
218-unit velocity difference, the 21 Hz sample produces only a one-degree
fallback; 120 Hz produces 34 degrees and 240 Hz produces 25 degrees. The long
step moves the endpoints through compression and back into extension before
the source measures their final separation. Shorter steps observe compression
instead. This source limitation is separate from contact grouping and cannot
be explained by the fallback's clock alone.

## Temporary isolated scaling trials

Temporary source edits changed only the candidate multipliers when
`experimental_scaling` was enabled. Each variant ran the existing actual
side-drop contact, clearance and free-flight reports, then was removed. The
ordinary path remained unchanged. The current checked-in diagnostic reports
only the unmodified baseline; the variants below are observations, not new
config options or retained alternate solvers.

At 120 Hz, from the same source-generated pre-impact 90-degree side-drop state:

| Temporary variant | Roll before opposite-side impact | Maximum lowest-probe clearance |
| --- | ---: | ---: |
| No additional scaling | 2.00 degrees | 146.19 cm |
| Only fallback multiplied by `dt` | 5.14 degrees | 179.38 cm |
| Only integer compression candidate multiplied by `dt` | 19.43 degrees | 198.90 cm |
| Both candidates multiplied by `dt` | 19.43 degrees | 209.44 cm |
| Fallback by `dt`, compression candidate by `sqrt(dt)` | 7.66 degrees | 186.71 cm |

The source Java fixture reaches its opposite-side impact at 38 degrees, with
about 299 cm maximum lowest-probe clearance. These are contextual observations,
not targets used to choose a multiplier. The source coefficient is unchanged
in every trial. Clearance also depends on the evolving orientation, so it is
not a pure measurement of rebound energy.

Multiplying both candidates by `dt` slows rotation and raises the clearance in
this case, but the 21/60/120/240 Hz clearances are still approximately
303/251/209/173 cm. That is not qualification of a universal scaling rule.
The square-root trial follows the small-compression asymptote, but does not
resolve the finite-step branch changes or contact/reconstruction interactions.

## Conclusion and next implementation boundary

Keep geometric compression and discrete rebound strength intact. The fixed
fallback can reasonably become an elapsed-time angular slew behind the
experimental flag. Do not infer that the entire compression candidate should
receive the same multiplier, or that leaving it unchanged makes it rate
independent. Its interpretation needs a separate decision: what continuous
angular response should the source's nonlinear geometric feedback represent?

Any subsequent adaptation should isolate that response, retain the original
source boundary, and qualify short free-flight/contact cases before judging
complete bounces. Neither different bounce height nor more rotation alone
establishes a gameplay glitch. No speed threshold, collision delay, restitution
multiplier, contact grouping or replacement chassis solver was introduced here.

## Implemented follow-up: fixed fallback only

With `[race] experimental_scaling = true`, the fixed fallback is now signed
`dt` degrees instead of signed one degree. The ordinary engine and authored
source update retain the original correction. Equal-velocity guards, geometric
compression, integer inverse-trig narrowing, contact reach, restitution and
candidate selection are unchanged. The source endpoint-sampling limitation is
intentionally retained; no compensation for it was added.

The existing actual airborne regression now passes at 20/21/60/120/240 Hz.
Branch checks also cover 59/144 Hz, both signs, the ratio threshold, extended
pairs and a compressed candidate that narrows to one degree (which must remain
unscaled). Existing side-impact rollback/restitution checks cover the adapted
movement. Content fingerprint v38 and protocol 84 reject mixed physics builds.

Follow-up validation: Java oracle regeneration/comparison, four source integration
checks, the source contact-grouping regression, side-impact rollback/restitution,
protocol checks and Clippy pass. The full simulation library reports 167 passing,
28 failing and 33 ignored tests, resolving the fallback-rate regression with no
new failing test names. The real-content landing sweep remains seven passing,
six failing and two ignored. Existing compression/landing issues are unresolved;
this small change does not qualify the complete high-rate physics engine.


## Follow-up: measure the entire rebound

The [whole-bounce investigation](whole-bounce-rotation.md) measures net rotation,
total physical/visible angular travel and returning-contact response separately.
The 90-degree side case turns about 103 degrees before touching down again in
both Java and current Rust, despite the substantial difference in impact timing
and rebound height. A combined-angle case differs more. These observations
replace any inference that early flattening necessarily means excess total
rotation over the whole rebound.
