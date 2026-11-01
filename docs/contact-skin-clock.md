# Horizontal contact skin and short-step rebound capture

This is an investigation, not a runtime physics change. The source predicate,
projection, restitution and option ownership are unchanged. It identifies a
specific source of high-rate lost motion; it does not explain every tilted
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

| Substeps | Body rise | Upward travel cancelled by projection | Final vertical velocity |
| ---: | ---: | ---: | ---: |
| 1 | 16.5 cm | 0 cm | -13 |
| 2 | 16.5 cm | 0 cm | -13 |
| 4 | 0 cm | 16.5 cm | -13 |
| 6 | 0 cm | 16.5 cm | -13 |
| 12 | 0 cm | 16.5 cm | -13 |

This is an exact elapsed-time subdivision test, not a comparison of rounded
whole-tick durations. Six subdivisions correspond to about 124.5 Hz. The
existing `source_margin_reproduces_a_high_rate_rebound_being_clamped_back_down`
scenario separately exercises configured 120/240 Hz impacts.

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

The narrower follow-up candidate is separating-contact handling: proximity to a
surface should not itself erase outward free travel. Test that policy separately
with resting/approaching probes, re-entry, finite raised edges, tilted/overturned
cars and rollback. Its intentional native behavior change needs explicit option
ownership distinct from numerical clock conversion. No additional flag or
replacement is introduced by this investigation.

## Reproduce

```
cargo test -p nfm-sim --lib contact_skin_tests -- --nocapture
cargo run -p nfm-tools -- oracle
```

The runner uses the pinned original movement and existing source stubs. It does
not contain a replacement contact formula. Previously checked-in Java fixtures
remain unchanged; the new fixture is verified by the same oracle workflow.
