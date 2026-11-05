# Initial landing compression and the later weak-turn phase

This investigation follows the original temporary-probe solver. It adds only
component tests and diagnostic tracing, with no runtime physics change, new
option or replacement contact model. A difference from Java is not itself a bug.

## Compression is strong after the first reflection

The full-model Tornado Shark, 20 m clearance, roll 20°, pitch 65°, descending
channels 95/95/155/155 case reproduces the long late-wheel sequence at 120 Hz.
The pair rest length for pitch is 202 cm. Define measured squared shortening as
`q = 1 - pair_length_squared / rest_length_squared`; positive is compression,
negative is stretch. This is not merely vertical distance or edge inclination.

| Step | Pair 1–3 measured q | Normalized q used by curve | Candidate turn |
| --- | ---: | ---: | ---: |
| 575 ms, first wheel captured | −0.13356 | −0.77250 | −0.173° (minimum) |
| 583 ms, reflected channel's next travel | +0.46072 | +2.66372 | −15.566° |

The first contact is a capture within Java's five-unit floor band: its probe is
pulled slightly **down**, so this particular correction stretches the pair.
The reflection changes channel 3 from approximately +238.54 to −143.12
cm/authored update. On the next step, the pair compresses strongly from relative
motion. That pair needs no further contact correction; it wins pitch arbitration
and the physical pose receives its full candidate turn. No later conversion or
reconstruction erases that turn.

This is why “the first impact should produce compression” needs separate checks
for the immediate positional correction and the subsequent reflected-channel
movement. Both mechanisms are present; their timing and sign differ.

## The high-rate path turns farther early

To remove contact timing as a confounder, save the corrected/adapted authored-step
state immediately after its first rear-pair impact. Translate that entire state
10,000 cm upward and replay exactly one authored interval using different
subdivision counts. All trials start with identical body, wheel channels,
integration and RNG state. No probe is projected during any trial.

| Subdivisions | Pitch turn | Anchor-centroid downward travel | Corner-0 downward travel | Steps with normalized pitch q ≥ 1 |
| ---: | ---: | ---: | ---: | ---: |
| 1 | −48.615° | 21.301 cm | 57.142 cm | 0 |
| 2 | −65.137° | 21.299 cm | 82.191 cm | 1 |
| 6 | −70.619° | 21.299 cm | 91.394 cm | 4 |
| 12 | −72.689° | 21.303 cm | 94.956 cm | 8 |
| 24 | −73.582° | 21.300 cm | 96.500 cm | 16 |
| 120 | −74.201° | 21.316 cm | 97.593 cm | 78 |

There is no competing roll candidate in this control. Mean translation is
essentially unchanged; the changing retained corner travel accompanies a larger
pitch response. This is not an initial shortage of compression. The comparison
is against the adapted authored-step control, not a claim of identical Java
endpoints. The native report separately retains raw-source and corrected-source
controls; existing independent Java phase fixtures still pass.

For a rigid pair, relative vertical channel `u`, initial vertical separation `d`,
rest length `L` and elapsed authored duration `h`, the current free-motion clock is:

```
q(h) / h = -(2*d*u + u*u*h) / (L*L)
turn = h * asin(sqrt(clamp(q(h)/h, 0, 1)))
```

Velocity equality, direction and the source minimum surround this curve. The
quadratic term leaves an explicit `h` dependence inside the nonlinear function.
During strong post-impact motion the normalized value can exceed one and reach
the curve's 90°/authored-interval bound. Subdivision also changes the pose at
which subsequent evaluations occur. Therefore multiplying the final angle by
`h` does not imply the entire interval gives the same turn. The formula's algebra
is already component-tested; whether its finite-interval interpretation preserves
the desired handling is still open. No coefficient is fitted here.

## Why compression later disappears

At 833 ms in the continuous 120 Hz fall, channel 0 is still downward and the other
three channels are upward. Every active pair is now **stretching**, not
compressing. For pair 0–2, raw q is −0.08746 and normalized q is −0.50587.
The existing calculation consequently returns its minimum −0.173° turn.
The corner-0 virtual probe moves down 37.266 cm while its rebuilt rigid corner
moves up 1.531 cm during that update.

This is not a positive compression signal lost in angle conversion or pair
selection. It reaches the curve as stretch. It also does not prove that the
minimum, reconstruction or probe model is a Java bug. The old idea that this
mismatch alone justifies rigid contact replacement remains withdrawn.

## Reproduction and next boundary

```sh
cargo test -p nfm-sim --lib initial_compression -- --include-ignored
```

Two active component tests retain the immediate-capture/next-step compression
sequence and the later stretched-pair/minimum-turn phase. Two optional reports
write `nfm-initial-landing-compression.csv` and
`nfm-initial-compression-subdivision.csv` under the system temporary directory.
The first records all four pairs before and after projection, their incoming and
outgoing channels, geometric repair, normalized scalars, candidate angles,
selected axis turns and rebuilt corner positions. Native, corrected authored,
adapted authored, 21, 120 and 240 Hz runs remain separate.

The next bounded question is the **finite-interval free-compression response from
identical post-impact state**, including saturation and the transition into the
weak-turn region. It is now isolated without ground projection, contact timing,
mean-motion changes or a new collision model. This is a clock-interpretation
investigation, not evidence yet that any particular replacement is correct or
that this alone causes the reported delayed bounce.


The [clock-factor follow-up](compression-clock-factors.md) now accounts for the
isolated production turn with an independent scalar model, separates explicit
timestep dependence from pose feedback, and shows why simply holding the
quadratic measurement duration fixed is not an established replacement.


## Third contact through the remaining channel's rebound

The follow-up traces all channel reflections and decomposes corner-0 travel into
free centroid motion, contact projection, rebuilt-centroid correction and relative
motion from rotation. No runtime physics, collision representation, flag, timer,
restitution or alignment policy changes.

For the same full-model high fall at 120 Hz, downward is positive:

| Event | Time | Newly reflected wheels | Mean outgoing channel |
| --- | ---: | --- | ---: |
| First rear wheel | 575 ms | 3 | +113.123 |
| Other rear wheel | 583 ms | 2 | +18.434 |
| First front wheel: third contact | 683 ms | 1 | −32.935 |
| Remaining front wheel | 1125 ms | 0 | −49.013 |

At the third contact the mean switches from +32.962 to −32.935, while wheel 0
remains downward at about +194.28 cm/authored update. The current positions have
already advanced; the changed channels affect travel on the next update.
That next update has genuine **upward centroid motion**, without further contact
or a rebuild/floor correction. It also turns roll by about −10.49° and pitch by
−2.07°, initially moving corner 0 downward relative to that rising centroid.

The later interval is not a motionless car waiting on a release timer. The mean
rises, ordinary common gravity brings its vertical rate back through zero around
910 ms, and it falls again. Wheel 0 still retains the downward channel throughout.
Its eventual reflection reverses the mean upward a second time.

### Exact reconstruction budget

After the third contact, the difference between channel 0 and the mean is about
227.21 cm/authored update. Common gravity does not remove that difference.
It produces approximately 39.30 cm of relative virtual-probe descent each
120 Hz update. Most later pairs stretch, invoking the source minimum turns;
rigid rotation retains only about 0.50 cm of that relative movement per update.

At 833 ms the measured budget is:

| Component | Corner-0 Y displacement |
| --- | ---: |
| Free centroid motion | −2.032 cm |
| Relative virtual-probe movement | +39.298 cm |
| Actual virtual-probe movement | +37.266 cm |
| Relative movement retained by rigid rotation | +0.501 cm |
| Actual rebuilt corner movement | −1.531 cm |

There is no intervening projection, velocity reset, floor-rebuild lift or extra
impulse during this interval. Tests independently check constant-gravity mean
travel, persistence of the relative channel, unchanged post-projection channels
and centroid preservation. The mismatch is the source's temporary-probe/rigid
reconstruction architecture; it is not itself proof of a defect.

### Pose-only causal controls

These interventions preserve anchor centroid, all wheel channels and integration
state, and then resume the unchanged 120 Hz solver. They test geometry's role;
they are not proposed gameplay changes or valid alternate coarse trajectories.
The authored pitch targets come from the existing authored-step control.

| Intervention | Next front reflections |
| --- | --- |
| Baseline after rear pair | wheel 1 at 683 ms; wheel 0 at 1125 ms |
| Restore authored post-rear pitch at that same state | wheel 1 at 683 ms; wheel 0 at 1125 ms |
| Baseline just before third contact | wheel 1 at 683 ms; wheel 0 at 1125 ms |
| Substitute authored post-response pitch just before third contact | wheel 1 at 700 ms; wheel 0 at 1108 ms |
| Level roll just before third contact | both front channels at 717 ms |
| Substitute authored post-response pitch after third contact | wheel 0 at 1125 ms |

The earlier pitch change does not remove the long split in this case. The altered
pitch rapidly converges under the current response. A banked front pair, however,
can reflect separately; the first reflection sends the mean upward while the
other channel remains downward. Leveling the roll groups the front reflections
and removes that lingering initial downward front channel. Forcing cars flat
would change important gameplay and is **not** a proposed fix.

The raw-source, corrected authored and adapted authored controls all group the
front reflections into one update in this high-fall case. Both 120 and 240 Hz
split them. That identifies an event-resolution/retained-channel mechanism;
it does not establish that a particular grouping replacement is justified.

### Independent Java evidence

The existing independently generated `landing_native_phase_gap101_visual.csv`
already contains the same qualitative sequence in another scenario: at source
update 3, channel 0 is downward while the mean is upward; by update 6 the mean
is downward again; at update 8 channel 0 reflects and the mean becomes upward
again. The existing native-phase test checks every row against the source-shaped
Rust path. A focused new test classifies this sequence from that Java fixture.

This is evidence that the mechanism exists in Java, **not a Java-bug finding**.
The fixture uses a different pose and descent speed, so its timings cannot be
used as a quantitative cross-rate comparison to this high fall. The ghost-bounce
reproduction is now more narrowly explained, but has not been matched to an
input recording of the player's exact incident.

```sh
cargo test -p nfm-sim --lib third_contact -- --include-ignored
```

Optional reports write `nfm-third-contact-budget.csv` and
`nfm-third-contact-interventions.csv` under the system temporary directory.
The next question is the intended lifetime/role of a still-downward channel
after a staggered contact has already reversed mean motion. Any proposed change
must justify that source behavior explicitly; skipping impulses by mean direction,
forcing flat landings or increasing restitution is not established by this trace.


The [matched Java/21/120 comparison](landing-manifestation-comparison.md) now
measures the manifestations directly. Repeated reversals can become either more
or less frequent with refinement, depending on the landing family. The steep/
faster high-rate family consistently produces much weaker separated rises.
