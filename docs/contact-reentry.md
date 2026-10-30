# Contact re-entry and the saved body pose

Model v71 / protocol 118 corrects an experimental direction-policy mistake that
was already visible near Java's update rate. The ordinary/source path, rebound
strength, compression magnitude, clock conversions and body reconstruction are
unchanged.

## First isolate the low-rate difference

The source step is one authored update (`1100/53` updates per second), not exactly
20 or 21 Hz. The diagnostic compares that source step, experimental motion with
the same authored duration, ordinary 21 Hz, experimental 21 Hz, and experimental
120 Hz, always starting from the same state. This separates deliberate geometric
changes and arithmetic policy from a timestep effect.

In a side-landing re-entry, even a full authored experimental step turned the car
away from the projected target. Temporary travel had carried the probe edge past
horizontal. The old geometric override chose its direction from that deformed
free edge, but applied the increment to the saved rigid orientation.

## The correction needs the orientation it is applied to

An exact isolated example has a 100 cm rigid pair:

```
saved rigid edge: (80,  60), bank +36.87 degrees
free probe edge:  (80, -60), bank -36.87 degrees
projected edge:   (80, -30), bank -20.56 degrees
```

Projection turns the **free probes** positively toward their target, but the
actual body is still at the saved bank. Its direction toward the target is
negative. The compression magnitude is `acos(sqrt(73)/10) = 31.306446 degrees`.
The old override applied `+31.306446`; the corrected override applies
`-31.306446`, agreeing with the source's direction in this case.

The geometric policy now evaluates the tangent from the actual saved rigid edge
to the actual projected edge. It uses neither the deformed free edge nor a
future authored-reference edge as the body's starting orientation. The reference
shortening gate and angle magnitude remain unchanged.

A real schedule regression first performs a side impact, saves the resulting
pose, then restarts its next update identically in each mode. Before the fix,
the native experimental step moved roll from `21.431252` to `30.467228` degrees,
away from the projected bank of `-19.521088`. The source comparison turned
toward the target. The corrected experimental controller also turns toward it
at native duration and at 20, 21 and 120 Hz. This is a direction contract, not
a requirement that all final angles be equal.

The wall-entry unit fixture from the preceding clock audit had explicitly
protected direction from the *free-probe* tangent. Its expectation was therefore
part of the same mistaken policy. It now checks direction from the saved pose;
the independent crossing example and real schedule regression reproduce the
reason for that change. No landing tolerance was increased.

## What the re-entry trace does and does not show

Actual overlap can be projected while its vertical channel is already negative.
The source normal-restitution guard correctly leaves that departing channel
unchanged. A new schedule test observes these repairs after real impacts and
checks that they do not apply another normal velocity impulse, across source,
native experimental, 20, 21, 120 and 240 Hz steps.

This does not establish that every contact side effect is arrival-only. Java
calls its damage/impact-cue routine outside the positive-velocity guard. That
source behavior is preserved here and should be evaluated separately from
reflection or geometric repair. Likewise, an increasing individual corner depth
can result from the angular controller and discarded deformation even if no
second normal impulse occurs.

The trace report records each wheel's initial, free, projected and rebuilt
surface depth, its incoming/outgoing channel, and the tick's physical angles,
damage and tire-cue changes. Damage/cue deltas are per tick and repeated on each
wheel row; do not sum all four rows as independent events. Tick numbers across
rates do not represent equal elapsed time. The ordinary comparison is anchored
by existing Java fixtures; the report does not execute a new Java oracle itself.

```sh
cargo test -p nfm-sim --lib contact_turn_is_directed
cargo test -p nfm-sim --lib post_impact_reentry_turns -- --nocapture
cargo test -p nfm-sim --lib departing_floor_projection
cargo test -p nfm-sim --lib report_contact_reentry -- --ignored --nocapture
```

The report writes `/tmp/nfm-contact-reentry.csv`. It is an observation tool, not
a cross-rate endpoint target. See [test contracts](physics-test-contracts.md)
for why the existing failure count is not a count of Java-parity defects.

Verification: 63 legacy component checks, four Java-reference integration tests,
seven rollback/replay tests, four protocol tests and nine manifest tests pass.
Strict Clippy passes for all simulation/network targets and features. The full
simulation unit suite initially retained the same 18 failing names. After
configuring five wall/ramp checks to use experimental motion and removing their
duplicates, it reports 287 passes, 13 failures and 62 ignored reports with
`legacy-oracle` enabled.
