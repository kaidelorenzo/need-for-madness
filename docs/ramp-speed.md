# Ramp speed investigation

Status: unresolved. The pitched-speed reconstruction introduced in `c09a4bb`
was reverted because it changed the physical rule rather than establishing a
justified timestep conversion. Its improved jump-distance measurements are not
proof of correctness.

## Reproduction and observations

Use Tornado Shark on stage 26, yaw zero, x=0 and z=16,000, full throttle,
scalar speed 282, and four forward wheel velocities of 282. Compare 20 and
120 Hz at the first tick past z=25,000. Test both ordinary power decay and a
200-authored-update full-power protection reserve.

In the unprotected approach, 20 Hz encountered no speed-reconciliation events
on the ramp and 120 Hz encountered two. Near z=23,983 at pitch 27.8 degrees,
scalar speed changed from 268.7 to 235.8; near z=24,105 at pitch 42.3 degrees,
it changed from 237.1 to 225.4. These are observations from the investigation,
not asserted target values.

Java's [drive target](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L722)
resolves speed along chassis pitch. Its [reconciliation](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854)
uses horizontal velocity. The port preserves those formulas. The rejected
change instead inverted the pitched drive target on non-level, non-wall support.
That made repeated measurements stable but changed the reset's meaning and
required a separate level-road exception. Neither establishes equivalence to
the original behavior under a change of timestep.

## Original update ordering at 20 Hz

`Mad.drive` first advances wheel positions with their existing velocities and
gravity. It then uses the previous update's `mtouch` flag to decide whether to
apply ground grip toward the pitched drive target. If `skid == 2`, it replaces
scalar speed with the horizontal, heading-aligned wheel velocity after that grip
step; otherwise lack of full support arms `skid == 2` for a later update.

Only afterward does the solver correct ground and ramp penetration, modify
wheel velocities, derive chassis orientation, and establish support for the next
update. `mtouch` is not simply a current geometric four-wheel contact test:
Java also sets it through near-level chassis alignment and a partial-contact
counter. Those paths and their ordering must be included in the comparison.

The slope correction subtracts penetration divided by an angle-dependent divisor
from vertical wheel velocity, then clamps the wheel to the surface. This couples
position correction and velocity response. Its effective time dependence needs
to be derived from the 20 Hz update, rather than assuming it is either a force
or an instantaneous bounce. No replacement law has yet been qualified.

## Next qualification

Trace support flags, wheel penetration, chassis alignment, grip corrections,
and speed resets together through the same ramp segment. Distinguish genuine
landing or skid events from transitions caused by the discretization of contact.

Adapt quantities according to their meaning: additive rates scale with elapsed
time; multiplicative retention uses elapsed-time exponentiation; event impulses
and state resets are not automatically scaled. A repeated response needs a
justified time model before introducing a blend or multiplier. Preserve the
Java formulas and structure unless the timestep analysis justifies a change.

The independently added wall-response adaptation remains separate and is not
qualified by this investigation. Takeoff pitch, vertical velocity, and landing
range still differ across rates. Do not treat a matching endpoint as proof that
the intermediate dynamics are correct.
