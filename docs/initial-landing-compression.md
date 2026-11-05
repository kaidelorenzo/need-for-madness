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
