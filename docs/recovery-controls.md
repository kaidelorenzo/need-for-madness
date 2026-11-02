# Recovery controls and the HUD

Recovery allows aerial direction controls after a bounce, above the original
height gate and subject to each direction's release latch. It does not enter
ordinary trick mode or provide Up/Down trick translation.

A permitted control need not produce a continuing turn. The source solver has
independent wheel velocities. After an uneven landing their passive compression
rotation can oppose the rotation commanded by Left or Right. The car can move a
little and then settle at an angle while the held input reaches full strength.
Releasing a key clears its latch, but does not erase that wheel motion.

This is reproduced directly by original Java, without modifying Mad.drive:
start above the ground with 45-degree roll, Recovery enabled, and wheel vertical
velocities [-10, 10, -10, 10]. After 42 updates, holding Left settles at -9 degrees;
holding Right settles at 189 degrees. The car remains above the height gate,
with both direction latches clear. The same test with equal wheel velocities
continues turning. The checked-in `recovery_momentum.csv` fixture records each
step, including actuator values and latches. Rust's source path matches those
168 observations exactly. Modern 21/120 Hz tests characterize the same balancing
behavior; they do not demand an identical equilibrium angle across rates.

A second Java test holds either direction for 42 updates, then releases all
inputs for 18 updates. It starts higher (-30000 source Y) so the whole experiment
stays above the recovery gate, without contacts or repositioning between phases.
It asserts a stationary physical/displayed angle over the final eight held
updates, full-strength input, and opposite physical/displayed rotation after
release. The `recovery_release.csv` fixture records all 120 updates.

| Input | Held balance | First three released angles |
| --- | --- | --- |
| Left | -9° | -8°, -6°, -4° |
| Right | 189° | 188°, 186°, 184° |

The reversal begins while the released actuator is still positive (19, 17, 15),
so it does not depend on Java's later release-counter undershoot below zero.
Rust's source path matches the release fixture per tick as well.

The “Recovery” cue checks the original height, contact and direction-latch
permissions, not net rotation. It can remain visible while an accepted input is
balanced by passive wheel response. Recovery mechanics and the cue remain
unchanged; changes to this behavior are deferred pending playtesting.

To regenerate/check Java evidence, use the existing pinned-source oracle:

```sh
cargo run -p nfm-tools -- oracle
cargo test -p nfm-sim --all-features recovery
```
