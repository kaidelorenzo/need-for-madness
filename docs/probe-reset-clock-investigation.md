# Bounded collision-probe history

The [probe-adaptation follow-up](probe-adaptation-investigation.md) separates
angular and nonrigid residuals, audits same-state rate budgets, and compares a
gradual source-step relaxation against these periodic resets. It adds no runtime
state or default change.

This is a diagnostic continuation of the [rebuild-progress investigation](rebuild-progress-investigation.md).
Runtime physics, defaults, rollback state and agreement remain unchanged
(v107 / wire 146). All experiments explicitly select compression-only rotation.

## What was tested

The rigid car still reconstructs on every physics update. The experiment changes
only when the temporary collision probes restart from that rigid geometry.
Between resets it carries the centered difference between the previous projected
probes and the reconstructed rigid corners:

```
residual = previous_projected - previous_rigid
next_probe_start = current_rigid + residual - mean(residual)
```

Centering keeps the residual from directly adding shared translation. Existing
gravity, collision detection, restitution and compression execute normally; there
is no fabricated fourth impact, stronger impulse or negative-compression response.
The retained shape can nevertheless change subsequent contacts and body motion.

The controls compare resetting every one, two, three or six physics updates,
including every reset phase, against continuous carry. A second sweep holds a
nominal 20 Hz reset clock at 20/60/120/240 Hz physics. This is not literally a
slower body update, nor an exact Java clock: Java's authored clock is 1100/53 Hz.

## Saved delayed landings

The following times run from first contact to the last channel's initial
reflection. Heights measure the reconstructed anchor centroid's rise after its
first upward mean channel; they are not a calibrated center of mass or render
camera measurement.

| Physics / reset clock | 75 cm combined fall: delay / rise | 20 m combined fall: delay / rise |
| --- | --- | --- |
| 120 Hz / every update | 408 ms / 53 cm | 550 ms / 179 cm |
| 20 Hz / every update | 100 ms / 290 cm | 50 ms / 919 cm |
| 60 Hz / nominal 20 Hz | 133–167 ms / 218–232 cm | 67–83 ms / 695–745 cm |
| 120 Hz / nominal 20 Hz | 125–158 ms / 205–229 cm | 67–92 ms / 638–716 cm |
| 240 Hz / nominal 20 Hz | 100–167 ms / 196–216 cm | 67–96 ms / 606–659 cm |

Both saved whole falls change from two mean-channel rises to one at every
60/120/240 Hz reset phase tested. Starting instead from frozen states after three
channels have already reflected, six-update carry at 120 Hz reduces the remaining
pending wait from 200 ms to 25–42 ms, and from 433 ms to 17–25 ms respectively.

This is a substantial contact-timing improvement without extra rotation strength.
Height still varies with physics rate. The coarse reference is adapted Rust,
not independently executed Java; these numbers do not establish Java parity.
Other cases legitimately retain separated rises, including the native phase101
family. One rise is not a universal correctness requirement.

## Wider controls

The 721-condition 120 Hz matrix gives these descriptive results:

| Probe lifetime | Cases with multiple rises | Existing motion alarms |
| --- | ---: | ---: |
| Reset every update | 249 | 0 |
| Reset every six updates, six phases | 22–53 | 0 in every phase |
| Continuous carry | 95 | 54 |

No run misses all initial reflections. Multiple rises are not necessarily bugs;
the counts identify changes to inspect rather than a score to optimize.

The source-like reset-clock sweep covers ramp IDs 26, 28 and 29 at entry speeds
100 and 282, with throttle only. Across rates and all reset phases, none of the
132 approaches overturns. Maximum roll stays about 30–31 degrees, including the
20 Hz reference. Continuous carry instead overturns two of six 120 Hz ramp
controls in pitch and reaches about 12 m of probe/body residual.

An unsupported-flight control translates the same saved state away from the
floor and runs for one second. There are no contacts. Continuous carry develops
about 46.6 m of residual despite less than 0.011 cm difference in body origin
and no angle difference from baseline. Six-update carry bounds the observed
residual/reset magnitude near 2.34 m. Every-update reconstruction itself discards
up to 39 cm in this control. These are hidden probe-shape differences, not car
teleports. Reset discontinuities still need contact-boundary qualification.

## Interpretation and limits

Repeatedly discarding temporary differential travel is causally important to
these delayed contacts. Bounded history is more promising than indefinite
deformation: it preserves progress long enough to reach the surface, while
avoiding unbounded free-flight probe drift. It also avoids adding a special
landing timer or synthetic collision.

A fixed probe-reset clock is an intentional multirate collision model, not an
algebraic time scaling or an established Java bug fix. Its lifetime and the
coupling between rigid angular prediction and retained contact geometry must be
deliberate before production use. This prototype is single-car, test-only,
world-aligned state. It does not qualify steering-frame transport, previous
geometry for wall sweeps, platform edges, trick-held launches, repairs, teleports,
support-offset changes, or rollback snapshots/hashing. Neither phase nor gains
were fitted to eliminate height differences.

The next useful investigation is how bounded residuals cross real wall/platform
boundaries and rotate with steering, alongside a component audit of the angular
predictor's assumed starting geometry. A runtime candidate needs consistent
per-car state and explicit reset semantics; the scoped diagnostic is not that
implementation.

## Reproduction

```sh
cargo test -p nfm-sim --all-features --lib probe_history -- --include-ignored
cargo test -p nfm-sim --all-features
cargo clippy -p nfm-sim --all-targets --all-features -- -D warnings
```

The reports write `nfm-probe-history-{landings,timeline,flight,ramps}.csv`,
`nfm-probe-history-rate-{landings,ramps}.csv` and the eight
`nfm-probe-grid-*.csv` files under the system temporary directory. The active
checks establish exact baseline snapshots for every-update reset and scoped
history cleanup after return or unwind. The complete simulation suite passes
653 active unit and 36 integration tests (159 ignored); strict simulation Clippy
also passes. Reports were explicitly executed in addition to the active suite.
