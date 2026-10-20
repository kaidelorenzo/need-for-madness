# Ramp speed at 20 and 120 Hz

## Reproduction

Use Tornado Shark on stage 26, yaw zero, x=0 and z=16,000, with
full throttle, scalar speed 282 and four forward wheel velocities of 282.
Measure the first tick past z=25,000. Both cars have left the ramp there.
The qualification runs with both ordinary power decay and a 200-authored-update
protection reserve, so different power histories cannot explain the result.

```sh
cargo test --locked -p nfm-sim --lib stage_26_ramp_support_reconciliation
cargo test --locked -p nfm-sim --all-features
```

The first test requires scalar speed within 1% and forward wheel velocity
within 2% at 20/120 Hz. It also requires the high-rate approach to encounter
more reconciliation events: suppressing the additional transitions cannot make
this test pass. Existing per-rate jump recordings continue to expose remaining
trajectory differences. These are specific-case qualifications, not complete
race or all-car parity claims.

## Cause

Java's [drive targets](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L722)
resolve scalar speed along chassis pitch into horizontal and vertical wheel
velocity. Its [speed reconciliation](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L854)
uses only horizontal velocity when full support returns after a partial or
unsupported update. The port correctly preserved that Java rule.

For example, speed 100 on a 30-degree incline produces forward velocity 86.6
and upward velocity 50. Measuring only 86.6 as the new scalar speed, then
applying pitch again in the next driving update, loses speed. Repeating a
measurement should not repeatedly discard an unchanged component of velocity.
Higher-frequency contact sampling makes this asymmetry more significant.

In the independently simulated stage-26 approach without protection, 20 Hz
encounters no reconciliation events on the ramp, while 120 Hz encounters two.
The first occurs near z=23,983 at pitch 27.8 degrees: scalar speed changes
from 268.7 to 235.8, although incoming mean wheel velocity has magnitude 268.8.
Projecting that incoming velocity onto the pitched drive direction gives 268.6.
The second event is near z=24,105 at pitch 42.3 degrees and again lowers scalar
speed, from 237.1 to 225.4. Subsequent grip targets inherit the reduced speed.

## Adaptation

The contact acquisition and `skid = 2` trigger still execute every configured
tick. Java's horizontal-only formula remains in the source-step branch for
bitwise comparison. Wall-triggered reconciliation retains the separate upstream
horizontal projection and time-scaled blend; this change applies to non-wall
support acquisition. Exactly level forward axes keep the existing horizontal
calculation and its floating-point heading rounding. Configured execution on
non-level support reconstructs scalar speed by inverting
its existing drive target:

```text
forward = (-sin(yaw) cos(pitch), -sin(pitch), cos(yaw) cos(pitch))
speed = dot(mean_wheel_velocity, forward) / dot(forward, forward)
```

The denominator accounts for the interpolated legacy trig table's slightly
non-unit vectors. This is a coordinate-consistency correction required to make
repeated support measurements stable under finer sampling. It is not a rate-scaled
force, a per-Hz compensation factor, or a change to contact restitution.
Tests exercise repeated acquisition, positive/negative speeds, pitched and
inverted drive directions, and flat-road sideways/vertical landing velocity.
Existing severe, combined and rear-first landing checks still apply.

## Measurements

Values are authored velocity units, sampled on the first tick past z=25,000.

| Full-power protection | Rate | Previous scalar speed | Corrected scalar speed | Previous forward velocity | Corrected forward velocity |
| --- | ---: | ---: | ---: | ---: | ---: |
| Off | 20 Hz | 266.86 | 266.86 | 183.92 | 183.92 |
| Off | 120 Hz | 238.58 | 268.28 | 159.69 | 183.24 |
| On | 20 Hz | 282.00 | 282.00 | 195.35 | 195.35 |
| On | 120 Hz | 246.38 | 282.00 | 175.04 | 192.32 |

With protection, the scalar-speed deficit disappears; the forward-velocity
shortfall falls from 10.4% to 1.6%. Without protection, the forward-velocity
shortfall falls from 13.2% to 0.4%.

Holding Up in trick mode at takeoff, the unprotected full approach lands at
z=42,572.34 at 20 Hz. At 120 Hz it formerly landed at 39,773.215 and now lands
at 42,306.875. Measured from the common z=16,000 start, the distance shortfall
falls from 10.5% to 1.0%. The 20-Hz stage-26 recording is unchanged.

## Remaining differences

This does not qualify all ramp physics. Slope contact uses provisional geometric
chassis alignment, and coarse/fine ticks sample edges, penetration and first
landing at different times. With protection, upward velocity sampled past the
ramp is about 237.0 at 20 Hz versus 217.5 at 120 Hz. Takeoff pitch also differs.
Those differences need isolated contact/alignment work; a new multiplier or
suppressed support transition would obscure them.

Protocol 28 rejects older peers because configured simulation results and the
canonical replay fingerprint change. The Java reference and its fixtures are
unchanged.
