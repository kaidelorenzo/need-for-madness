# Compression-to-rotation: isolated analysis

This investigation returns to the Java-shaped operation before adding another
contact-model correction. The initial isolated analysis changed no runtime
physics. The [subsequent predictor simplification](virtual-probe-clock.md)
restores deforming probe travel and removes rigid rate/rebound conversion.
Full-patch plane fitting remains a separate experimental choice; its internal
consistency tests do not establish that it preserves Java's handling.
The subsequent [contact-rate extension](contact-response-rate.md) normalizes
movement-generated correction before applying the nonlinear response, replacing
the square-root angle multiplier discussed below.

## What the source actually measures

[Mad.java L1274–1368](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274)
computes each pair's **three-dimensional length**, divided by its rest span:

```
r = length(projected_pair) / rest_span
turn = sign(post_contact_velocity_difference) * acos(r)
```

That shorthand omits three important source details: equal post-contact rates
suppress the turn, `r >= 0.9998` selects one degree, and other turns narrow to
integer degrees before strongest-pair selection. Source pitch/roll inversion
rules apply afterward.

This is a compression-driven arcade response, not the change in the pair's
geometric angle. The virtual points encode that response through deformation;
their shortening is not itself an error to remove. Keeping the visible car rigid
does not require making these intermediate probes rigid. Fitting a rigid patch
to a support normal is a different model choice, not a necessary timestep fix.

## One frozen partial contact

Take a 200 cm pair tilted 30 degrees, lower probe touching a flat floor. Both
probes move down at 20 cm per authored update. Over elapsed authored time `h`,
move the points and project only the lower one back onto the floor. Ignore all
other operations, including gravity and body reconstruction:

```
initial edge   = (100*sqrt(3), 100,        0)
projected edge = (100*sqrt(3), 100 - 20*h, 0)
squared shortening = 1 - r*r = 0.1*h - 0.01*h*h
```

At `h=1`, Java's compression angle is 17.4576 degrees before narrowing. The
edge actually changes direction by only about 5.21 degrees. With reflected
lower rate -10 and upper rate 20, the source returns -17 degrees. Reverse those
rates with exactly the same geometry and it returns +17; make them equal and
it returns zero. Restoring the pair's rest length while retaining its direction
reduces the same source response to the one-degree fallback.

## What increasing frequency exposes

For this state, before Java's threshold and narrowing:

```
Phi(h) = acos(sqrt(1 - 0.1*h + 0.01*h*h))
Phi(h) ~ sqrt(0.1*h) as h approaches zero
```

| Subdivisions per authored update | Raw turn per evaluation | `Phi(h)/sqrt(h)` | `Phi(1)` |
| --- | ---: | ---: | ---: |
| 1 | 17.4576° | 17.4576° | 17.4576° |
| 6 | 7.3551° | 18.0163° | 17.4576° |
| 12 | 5.2157° | 18.0678° | 17.4576° |
| Limit | 0° | 18.1185° | 17.4576° |

The raw angle is not an angular rate: dividing it by `h` diverges. Eventually
Java's threshold replaces it with a one-degree turn, which also fails to tend
to zero unless time-scaled or otherwise adapted.

The last two columns explain two possible extensions. Multiplying the sampled
response by `sqrt(h)` gives a finite local rate; evaluating an authored-unit
response and integrating it with `h` gives another finite rate. Both match the
unnarrowed value at `h=1`, yet their small-step limits differ. The current
square-root clock captures the leading-order behavior of this example; it is
not a derivation of the entire contact solver. Near zero tilt, changing contact
duration, existing overlap, and velocity reversal need separate consideration.

These are repeated evaluations of **one frozen state**, not accumulated turns
from a simulated landing. Actual evolution changes tilt, rates, support and
which pair wins. The table must not be used as a predicted bounce trajectory.

## Working decision

Keep probe deformation in the analysis baseline. Do not add another rigid fit,
angle ceiling, or bounce gain to compensate for the endpoint differences. The
next candidate should extend the source compression response directly, with
movement, projection and reconstruction kept in source order. Its authored-unit
response, small-step limit, velocity guard and fallback must be stated separately.
Start with one-pair short trajectories and then return to complete landings.

The tests characterize the existing source operator and its local limit. A
further sweep checks the authored free-rate interpretation against actual
virtual motion over one authored update, across three pair sizes, five tilts
and five velocity differences. A separate partial-floor check verifies the
composed unrounded response at one authored update. Neither chooses a unique
continuous contact law nor qualifies whole landings. Existing gameplay
regressions remain open.

```sh
cargo test -p nfm-sim --lib compression_tests -- --nocapture
```
