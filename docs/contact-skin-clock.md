# Horizontal contact skin and short-step rebound capture

The v85 investigation below isolates short-step lost motion at the source
projection. Model v86 adapts that operator under `experimental_scaling`, with
no additional flag. The source comparison path, five-centimetre spatial margin
and restitution formula remain unchanged. This does not explain every tilted
landing, rough-road recovery or large-fall discrepancy.

## What Java actually does

Pinned [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L883)
accepts a floor probe when `y > 245`, then assigns `y = 250`. This also happens
when the point is above the ground and moving away from it. The subsequent
velocity reflection has a separate positive-arrival guard. Consequently an
upward velocity can survive while its upward displacement is discarded.
Raised horizontal trackers use the same five-unit reach relative to their plane.

`contact_skin.csv` independently executes one original movement update for
90 combinations of plane height, initial gap and velocity. It includes both
approach/departure and the exact boundary. For a probe starting on the floor:

| Initial vertical velocity | After gravity | Source result |
| ---: | ---: | --- |
| -12 | -5 | Ends exactly 5 cm above the floor; no contact |
| -11 | -4 | Clamped onto the floor; velocity remains -4 |
| -20 | -13 | Leaves the floor; velocity remains -13 |
| 93 | 100 | Impacts and rebounds at approximately -20 |

Velocities here are centimetres per authored update; Java Y points downward.
These are source observations, not new assertions that its settling mechanic
is a bug. Existing grip behavior can additionally affect a later update; that
is separate from this contact projection.

## A small full-solver reproduction

The tests use Tornado Shark, neutral input, no steering, level geometry, and
both ordinary ground and a large raised horizontal tracker. One incoming impact
produces the same -20 outgoing wheel velocity in every partition. The ordinary
experimental gravity integrator and existing per-wheel grip repair remain on
for every partition, isolating projection from an unrelated supported-grip
correction. All physical rotation stays zero.

Observe one authored unit of time after that impact, subdivided evenly:

| Substeps | v85 body rise | v86 body rise | v86 cancelled upward travel | Final vertical velocity |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 16.5 cm | 16.5 cm | 0 cm | -13 |
| 2 | 16.5 cm | 16.5 cm | 0 cm | -13 |
| 4 | 0 cm | 16.5 cm | 0 cm | -13 |
| 6 | 0 cm | 16.5 cm | 0 cm | -13 |
| 12 | 0 cm | 16.5 cm | 0 cm | -13 |

This is an exact elapsed-time subdivision test, not a comparison of rounded
whole-tick durations. Six subdivisions correspond to about 124.5 Hz. The
`source_margin_reproduces_a_high_rate_rebound_being_clamped_back_down` control
retains the original capture at configured 120/240 Hz. The adapted release
regression checks ordinary and raised ground at 20/21/59/60/120/144/240 Hz.

For this short episode, the identity is:

```
actual body rise + cancelled upward travel = 20*T - 7*T*T/2
```

`T` is elapsed authored updates. At every step, collision-to-projection velocity
is unchanged. The discrepancy first appears in the position projection;
gravity, restitution strength, angular response and later body following are
not its cause. This does not imply they are correct in every other scenario.

The source's kick-then-drift integrator would give 13 cm in the isolated first
outgoing update, rather than the experimental integrator's 16.5 cm. That known
numerical difference must not be attributed to the skin or tuned away here.

## Why subdivision exposes it

Starting on the plane with outgoing velocity `v`, experimental free displacement
is `v*h + 7*h*h/2`. The same fixed five-centimetre band still projects to the
plane whenever that displacement is greater than -5. A strong rebound that
escapes the band in one long step can remain inside it on every short step.
The position is reset each time, so those short displacements never accumulate.

Five centimetres divided by the step duration corresponds to a net average
speed of about 1.04 m/s at source duration, 6 m/s at 120 Hz and 12 m/s at 240 Hz.
These are displacement/step equivalents, not precise initial-velocity cutoffs;
the gravity term also enters the actual decision.

This projection is an idempotent geometric operation. It is not a force or
acceleration that can simply be multiplied by elapsed time. Extending only the
velocity integration leaves its finite spatial capture band active at an
increasing frequency.

## Candidate implications

A disposable one-dimensional calculation compared two possible changes against
the original projection. Both recover the missing travel in the flat example,
which shows why that example alone cannot choose a design:

- Multiplying the five-centimetre reach by `h` lets the finer-step rebound escape.
  It also shrinks the geometric contact region for approaching and nearly resting
  probes. Java's five is a spatial test; the source does not establish that it
  was intended as a velocity or time allowance. This remains an interpretation,
  not a derived conversion of a known rate.
- Excluding an exterior, departing probe from capture preserves the contact
  region for approaching probes and still resolves actual penetration. It adds
  a decision rule, and changes native Java behavior in the -11 case above.
  The previously removed approach-only replacement therefore cannot be silently
  restored as a proven Java bug fix or as mere time scaling.

## Retained adaptation (v86)

`MotionStep::horizontal_contact` keeps the source proximity test and accepts:

- A point on or inside the physical surface, even if separating.
- An exterior point that is stationary or approaching the surface.

It excludes only exterior points whose predicted travel is outward. The existing
floor/tracker code then performs its original projection and response for accepted
contacts. Finite tracker bounds and ordered processing remain in place. The
geometric projection used for alignment still follows only admitted contacts.

The decision uses actual pre-contact point travel, not velocity after grip has
already changed it. A velocity can be turned around by grip after the predicted
positions have been computed; this does not retroactively change that travel.
No stored displacement, permanent contact geometry, new settling threshold or
bounce multiplier is added. The five-centimetre margin is not scaled.

This is an experimental timestep adaptation of a discrete operator. It is not
claimed to repair a proven Java bug, so `java_bug_fixes` does not control it.
With experimental scaling disabled, the original predicate remains exact and
all 90 native Java boundary cases still pass. With it enabled, weak exterior
departures can also differ at native duration: retaining their outward travel
is intentional, not an exact-native-parity claim or a hidden rate cutoff.

Regressions cover identical elapsed-time rebound travel, unchanged impulses,
resting/approaching contact, outward penetration repair, return landings, finite
raised support, mirrored/overturned probes and replay. Four previously optional
simulation rebound scenarios and two content sweep scenarios are active again.
The content checks include multiple car geometries, rates and tilted landings.
Sloped-plane feedback and other removed source-rule replacements are unchanged.

## Broader bounce qualification

A controlled before/after run of `report_whole_bounce_rotation` retained every
reported field in 17 of 18 rows. The sole change was the 240 Hz side bounce:
clearance rose from 170.69 to 173.28 cm, with a small corresponding rotation and
impact-interval change. All three saved 21/120 Hz cases were unchanged.

The 120 Hz reports still differ from the independent Java fixture:

| Saved case | Java clearance | 120 Hz clearance |
| --- | ---: | ---: |
| Side | 298.57 cm | 189.95 cm |
| Combined | 74.93 cm | 139.43 cm |
| Pitch 60 | 158.27 cm | 110.23 cm |

These are observations of coupled contact/rotation with the current adaptations
and source repairs, not acceptance targets or differences attributed to this
change. They show that fixing small-step capture does not resolve the stronger
staggered-bounce discrepancies. The [saved pitch trace](pitch-landing-trace.md) now isolates contact timing and
weak-response/reconstruction effects in one of those cases.

## Reproduce

```
cargo test -p nfm-sim --lib contact_skin_tests -- --nocapture
cargo run -p nfm-tools -- oracle
```

The runner uses the pinned original movement and existing source stubs. It does
not contain a replacement contact formula. Previously checked-in Java fixtures
remain unchanged; the new fixture is verified by the same oracle workflow.
