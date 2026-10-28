# High-fall second bounce: a contact the rigid car cannot reach

The larger-fall reproduction establishes a real physics defect. It is not a
shadow animation: the simulation applies another upward impulse while its
reconstructed rigid car remains above the floor. This investigation adds
observations and an active failing regression, without changing production
physics or the default flag.

## Reproduction and evidence

Tornado starts with physical roll 40 degrees, pitch 25 degrees, a 75 cm normal
gap, downward wheel velocity 220 source units and forward velocity 282. It runs
neutral inputs at 120 Hz with experimental physics. The high initial velocity
isolates a large fall's contact state without requiring a long flight or a
particular ramp. The same case at downward velocity 80 did not expose this
remote final impulse; the earlier investigation stopped too low in the range.

| Event | Time | Mean vertical velocity after contact |
|---|---:|---:|
| First corner impact | 16.67 ms | +135.95 |
| Next pair impacts; initial rebound begins | 41.67 ms | -30.07 |
| Delayed last-corner impulse | 366.67 ms | -67.27 |

Velocities use the original units and sign: positive is down. The delayed event
changes mean velocity by -84.42, from +17.15 immediately before collision to
-67.27. It is large enough to reverse the car into a second upward flight.

At this last event, the closest rigid support point starts **50.68 cm above the
floor**, and ends **46.36 cm above it**. The origin moves only 3.97 cm downward.
The entire measured angular path plus origin travel and the original 5 cm
speculative reach permits less than **9.98 cm** of vertical approach. A real
rigid support point cannot reach this floor during that update. Restoring and
replaying the saved pre-step snapshot reproduces the identical result.

The 240 Hz version also shows a late impulse, at 300 ms with the nearest rigid
point still 25.64 cm above the floor before the update. This is not a claim that
every large fall or landing angle fails. The diagnostic covers five angles,
three descending velocities (80/220/600), two forward velocities and original,
ordinary and experimental timing paths.

## Where the inconsistency comes from

`Mad.drive` builds a rigid four-point patch, then advances each point vertically
using its own stored `scy[k]`. Ground response changes only the impacting point's
velocity. Alignment chooses an angle from that deformed patch, and reconstruction
rebuilds a rigid car; the point positions become rigid again next update, but
the independent velocities are retained.

In this case three points have already rebounded. The fourth retains a large
downward velocity from the original fall even while the actual car has bounced
upward. Every update puts that virtual point back onto the rigid car, then
lets it fall independently again. Eventually its single-update excursion reaches
the floor from well above it. Its reflection then changes the mean velocity
and launches the whole car upward: the reported delayed kick.

The authored angular-rate adaptation makes this coupling failure visible. The
ordinary 120 Hz path rotates quickly and completes its initial corner impacts
by 33.33 ms; the experimental path retains the unreflected corner velocity
until 366.67 ms. The authored/source path completes the corresponding impacts
in two updates (96.36 ms). Thus this is not established as an original-Java bug;
it is a mismatch between the adapted angular response and the retained source
point integration. An isolated angular-rate regression cannot qualify that
coupling by itself.

## Regression and proposed direction

The active test computes a conservative rigid-motion bound:

```text
maximum point height change <= abs(origin delta Y)
                            + maximum anchor radius * total angular path
```

It includes every observed solver phase and the final physical pose, then adds
the existing 5 cm contact reach. If the rigid car cannot reach the floor and
remains clear afterward, a floor collision impulse is a failure. The tolerance
only covers numeric noise; there is no cross-rate height target or fitted limit.
The current engine fails at tick 44. Keep this failure visible until fixed.

The next adaptation should make contact-point trajectories and impact velocities
consistent with the rigid pose actually advanced. This needs qualification of
initial impulse strength as well as later clearance. Merely ignoring remote
contacts leaves the incompatible velocity stored and can move the large kick
to a later genuine contact; merely zeroing it or clipping rebound can erase
legitimate bounce. No such workaround is implemented here, and this is not a
reason to tune restitution or undo all of the angular-rate change.

## Reproduction commands

```sh
cargo test -p nfm-sim --lib a_high_fall_cannot_rebound -- --nocapture
cargo test -p nfm-sim --lib report_delayed_bounce_contacts -- --ignored --nocapture
```

The first command intentionally fails until the defect is resolved. The second
writes the bounded `nfm-delayed-bounce.csv` in the system temporary directory.
It now includes high fall speeds, ordinary high-rate controls, physical/visual
angles, mean collision/grip/post-solver velocity changes and car height.
The new assertion adds one known failure to the previous simulation suite;
no production coefficients, networking protocol or content fingerprint change.
