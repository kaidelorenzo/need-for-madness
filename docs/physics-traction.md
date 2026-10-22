# Traction and settling at configurable tick rates

Protocol 44 applies the purpose-based approach from the
[grip/support investigation](grip-and-support.md). Rates remain time-scaled;
collision responses and geometric constraints remain immediate. Bounce height
and exact landing position are observations, not solver tuning targets.

## Controller behavior

Previously, both horizontal and vertical wheel corrections required `mtouch`,
Java's previous-update full-support latch. At high rates the car spent much more
time in partial contact, disabling its drive correction despite having enough
contact to steer. On rough roads that produced a large physical speed penalty.

Configured updates now separate the two uses of grip:

- **Horizontal traction:** any previous wheel support permits bounded correction
  toward the existing speed/heading/pitch target. Steering already uses this
  support rule. The same handling gains, surface ratios and elapsed-time scaling
  apply; there is no rough-road-specific traction multiplier.
- **Vertical settling:** still requires full support. Partial horizontal traction
  does not damp upward kicks or add a force to keep the car attached to a surface.
- **Full-support bookkeeping:** retains eligibility for scalar drag/skid loss,
  rough-road bursts, skid-effect draws, heading reconciliation and speed resets.
  Partial contact adds wheel correction, not another complete supported update.

This is the existing arcade car-level velocity controller, not a replacement
rigid-body or tire-load model. It does not calculate a separate traction force
for each loaded tire. Contact remains sampled on ticks using the existing flags;
there is no added grace timer or held support during sustained flight.

Heading-dependent grip now samples heading every configured motion update,
including flight. A landing therefore uses adjacent-update angular demand rather
than dividing a whole unsupported turn by one small timestep. This changes no
handling gain and adds no rollback state. The original `txz` remains the legacy
supported-heading field.

Java reference execution keeps its original full-support gate, heading sampling,
arithmetic and RNG order. Ground restitution, angle-dependent bounce, projection,
chassis alignment, gravity, event strengths and event scheduling are unchanged.
The existing provisional rough-road contact-skin exception is also unchanged.

## Driving observations

The five-second, eight-seed Tornado rough-road probe starts from rest with held
throttle, normal power decay and no other cars or generated terrain triangles.
Mean horizontal wheel speed uses authored velocity units:

| Roughness | Before, 20 / 120 Hz | Partial horizontal traction, 20 / 120 Hz |
| --- | ---: | ---: |
| Grade 3 | 184.51 / 109.01 | 210.65 / 192.32 |
| Grade 4 | 165.67 / 87.26 | 209.75 / 203.94 |

These measure actual wheel motion, not just the scalar speed counter. They show
substantially less loss of driving authority at 120 Hz without a speed bonus or
weaker kicks. [All measured rates](measurements/partial-traction-2026-10-21.csv)
are retained, including substantial remaining differences at 240 Hz. No claim of
equal stochastic ride distributions or complete rate independence is made.

## Behavior checks and compatibility

Enabled checks cover partial-contact drive and sliding correction, unchanged
vertical response during partial support, loss of traction after leaving contact,
the original source gate, turning demand across flight, 120 settled landing
pose/rate combinations, ordinary driving, ramps, the half-pipe, AI racing and
GGRS save/restore replay. Java reference fixtures and the original-input source
replay remain unchanged.

Old per-rate launch/landing recordings were replaced with behavior checks:
climbing and clearing the ramp, forward motion, landing within the simulation
window and settling without renewed contact chatter. The half-pipe ascent check
uses the steep face's geometry rather than a recorded apex height. The old
twofold rough-road height criterion is now an optional report, not an acceptance
target. None of these changes assert that subjective feel has been verified.

The synthetic unpowered ramp already produces inverted exits at 144/240 Hz in
the previous baseline; those remain possible. This change does not introduce a
special-case correction for that separate alignment behavior. Playtesting is
still needed, especially at the highest supported rates.

Wire protocol 44 rejects older simulation builds. Snapshot encoding remains v10;
the reviewed canonical replay digest is `8730837831342142091`. Clients and servers
must update together. No new setting or configuration format was added.

Verification: 399 workspace tests pass (13 optional diagnostics ignored), all
35 Java fixture groups verify, and strict workspace Clippy plus formatting checks
pass. The optional rough-road rate report also runs successfully.

```sh
cargo test --workspace --all-features
cargo test -p nfm-sim --all-features --lib report_rough_road_feedback -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib report_rough_road_rate_ensemble -- --ignored --nocapture
cargo run -p nfm-tools -- oracle
```
