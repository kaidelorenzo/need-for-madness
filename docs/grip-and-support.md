# What Java's grip and support rules do

Investigation baseline: `0393094`, protocol 43. Production physics arithmetic and
state remain unchanged. The goal is the character of driving and bouncing, with
stable contact transitions, rather than matching a particular bounce height.
The code establishes effects and units; the author's intended interpretation of
each constant is not documented in the decompilation.

Follow-up implementation: [protocol-44 traction and settling](physics-traction.md).
The findings below describe the pre-change investigation baseline.

This follows the [contact-margin experiment](rough-road-margin.md).

## Grip is a velocity controller with several jobs

[Mad.drive L701–797](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L701)
constructs a desired wheel velocity from scalar speed, heading and pitch. Each
wheel approaches each target component by at most `n25` per source update.
There is no spring compression state or conventional tire friction calculation.

The same bounded correction performs three different functions:

- Forward components transfer engine speed into actual wheel motion.
- Horizontal components pull motion into the heading, controlling sliding.
- The vertical component pulls motion toward the pitch-based driving target.
  This supplies slope-following motion and suppresses vertical disturbances.

That last effect resembles settling/damping, but it is a bounded **constant-rate
correction**, not proportional damping. Calling `grip` a friction coefficient or
assuming its vertical use is disposable would misdescribe the source.

## Constants, purposes and timestep treatment

| Source quantity | Observable purpose | Treatment justified by that purpose |
| --- | --- | --- |
| Car grip, e.g. Tornado 20 | Base maximum change per velocity component per source update; modified before application. | Multiply the final bounded correction by elapsed source time for sustained support. This alone does not settle transition timing. |
| Heading change × speed / 250 | Reduces correction when turning harder at forward speed. | 250 is a tuning divisor, not a timer. Normalize angular change for sampling frequency; do not scale the divisor too. See the sampling caveat below. |
| Handbrake heading penalty × 4 | Further reduces correction when turning with handbrake held. | 4 is a gain on the same angular demand, not an event frequency. |
| Surface multipliers 0.75 / 0.55 | Weaken correction on surface grades 1 / 2. | Retain these dimensionless ratios; scale the resulting velocity rate once. |
| Minimum grip 1, or 5 for Java slot 8 | Prevents complete loss of the controller's correcting authority. | A floor on the correction rate; retain the floor before applying elapsed time. |
| Pitch-based target `-speed * sin(pitch)` | Requests climbing/descending velocity appropriate to the car's direction. | A target velocity, not an increment: do not multiply it by the timestep. |
| Gravity increment 7 | Adds downward velocity every source update. | A velocity rate. Its source position-before-grip ordering is a separate issue. |
| Scalar drag 0.5 | Coasting speed reduction per source update. | A bounded speed rate, scaled with elapsed time. |
| Capsized/destroyed grip `/ 5`, speed change 2 | Weakens wheel alignment and slows the scalar controller. | The divisor is a ratio; the speed change is a rate. |
| Rough-road strengths 100 / 150 | Assign upward velocities to random wheels, weighted by speed and car bounce. | Velocity-setting events, not forces to multiply by every timestep. Preserve event strength and adapt cadence separately. |
| Roughness bounce offset 0.3 | Tunes how strongly a car's bounce statistic affects those assignments. | A dimensionless handling offset, not a rate. |
| Contact skin 5 | Acquires and projects near-surface points, including separating points in Java. | A spatial capture rule. Scaling it is a model change, not an established time conversion. |
| Ground response minimum 1.1, tilt divisor 3 and cap 0.4 | Keep some rebound and increase response for tilted impacts. | Dimensionless impact response; do not scale per collision by elapsed time. |
| Full-contact angle windows ±10° | Snap nearly level or inverted cars flat and grant driving support. | Geometric thresholds, not elapsed-time rates. |
| Partial-contact counter 10 | Eventually grants driving support despite imperfect contact. | A duration in source updates. The existing elapsed-time counter preserves that role. |

Java's ground response subtracts `incoming_velocity * n46` from a downward
velocity. Thus the outgoing upward magnitude is `(n46 - 1) * incoming_velocity`.
For a flat Tornado, `n46 = 1.2` means about **20% velocity restitution**, not
120%. Tilting adds to this response, up to 0.4. Keeping this angle dependence
matters to the style of awkward landings; a blanket bounce multiplier would
change it. See [ground response L883–913](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L883).

## Support is a delayed eligibility decision

`mtouch` is not simply "a wheel currently touches the ground." It grants driving
correction based on the previous contact pass. Four contacts with suitable
orientation, fully resolved slope contact, or sustained partial contact can grant
it. `wtouch` records any acquired wheel support and has different control uses.

The source order is important:

1. Build wheel positions, add gravity, and advance them.
2. Apply grip if the **previous** contact pass granted driving support.
3. Interleave the four random rough-road assignments with the four wheel grip
   corrections. Assignments can hit a wheel whose correction has or has not yet
   run. This order is preserved in Rust.
4. Resolve current contacts and impacts; calculate chassis alignment.
5. Decide support for the next update and reconstruct the body.

Sources: [wheel movement L637](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L637),
[roughness L836](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L836),
[support L1369–1428](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1369).

After a kick, source execution can apply one large vertical correction after
the wheel positions have already moved away. At 120 Hz the final eligible update
is much shorter and applies a smaller correction before support is lost. This
changes the total takeoff damping even though the sustained grip **rate** has
been converted correctly. Calling all of this either a time-based force or an
instantaneous collision would conflate distinct operations.

## Exclusions confirm the role, not a replacement rule

The existing controlled-kick diagnostic was rerun with temporary exclusions.
All start with flat support, speed 200, held throttle, no later random bursts,
and the same wheel velocity disturbance. The following uniform kick of 32 is
an especially simple case: there is no pitch/roll evolution to confuse the result.

| Exclusion | Source first support return | 120 Hz | Meaning |
| --- | ---: | ---: | --- |
| None | 192.7 ms | 341.7 ms | One source correction substantially shortens the bounce. |
| Remove vertical grip | 385.5 ms | 391.7 ms | Without that correction, the gravity/contact cycle is similar across rates. |
| Start without previous support | 385.5 ms | 391.7 ms | Removing eligibility has the same vertical result without changing the grip formula. |
| Force eligibility for one source interval | 192.7 ms | 148.2 ms | A fixed grace timer changes the motion again; it is not a justified repair. |

These are elapsed times from the kick to reacquisition after an observed loss,
not exact collision times or durations measured from the first unsupported tick.
The first and second rows' peak rises are about 25 versus 58 cm at source cadence,
and 45 versus 58 cm at 120 Hz. The significance is the change in duration and
settling character, not those heights as target values.

The artificial grace interval distributes correction through multiple position
updates; Java applies its correction after one whole position update. Equalizing
its total duration does not equalize the trajectory. It also permits controller
action without actual contact. No such grace state was added to the game.

[216 retained exclusion cases](measurements/rough-road-grip-purpose-2026-10-21.csv)
cover three wheel patterns, six strengths and source/120/240 Hz. To reproduce,
run `report_contact_margin_kicks` from the preceding investigation. Temporarily
omit only `approach(&mut self.scy[k], n28, n25 * dt)` for the vertical exclusion;
for the unsupported start clear `mtouch`/`wtouch` after `initial()` in that test;
for the grace exclusion force `mtouch` before motion while test elapsed source
time is below 1, clipping the step at that boundary. Restore both files afterward.
The grace-clock 20 Hz result is deliberately not retained: boundary clipping
would select the integral source path for its first update.

## What to keep, and what still needs a design decision

Keep the bounded velocity-rate conversion, pitch-based targets, surface ratios,
roughness event amplitudes and angle-dependent impact response. Their purposes
are understandable without fitting a jump's endpoint. Do not remove vertical
alignment, apply an unscaled grip correction every high-rate update, add a fixed
takeoff timer, or compensate with a speed bonus.

The remaining design issue is **eligibility around contact transitions**: how to
retain the helpful settling effect without giving artificial traction during
flight, swallowing roughness, or creating repeated contact/release. A possible
future change must address that shared behavior; another surface/model-specific
multiplier does not do so. The tests above do not establish a replacement policy.
For now the original latch/order remains, with its differences explicitly noted.

There is another sampling caveat to review before changing grip: Java updates
`txz` only while driving support is active. The Rust heading sample also advances
only in that block, but its change is divided by the current timestep. On return
from a long unsupported turn, that difference can span many updates. It should
not automatically be interpreted as an adjacent-tick angular velocity. Deciding
whether it represents accumulated slip or turning rate matters more than tuning
the 250 divisor. No change was made on this unqualified interpretation.

## Stability coverage

The landing-settling regression now covers 15 poses, including roof landings,
inverted pitch, and roll 89.9/90/90.1 degrees at
20/21/30/59/60/120/144/240 Hz. Each shared pre-impact state runs for approximately
four seconds, then must remain supported and stable in height for another second.
That exercises **120 pose/rate combinations** and catches an endpoint that only
briefly appears settled. Ordinary flat-driving checks now cover the same eight
rates. Existing ramp, half-pipe, deformation, contact and rollback checks remain.
These tests do not establish subjective bounce quality, every vehicle's behavior,
or behavior on arbitrary custom terrain; playtesting is still needed for feel.

Verification: all 137 simulation tests pass (11 optional reports/qualifications
ignored); strict simulation-crate Clippy, workspace formatting and diff checks
pass. The solver edits in this investigation are documentation comments only.
