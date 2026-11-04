# Repair phase investigation

Driver v46 breaks the Garden failures into approach commitment, ground alignment,
launch handoff and ring interception. Tests use real stage 17 geometry, normal
inputs, 85% starting damage and starting power 40 or 98. The human car is moved
off the grid. No physics, health or power bonuses are supplied.

## Reproduced decision bugs

- **Urgent repair oscillation.** A feasible repair could select optional power
  preparation, then the next tick's urgent override selected repair again. The
  repeated replacement moved its entry/origin and reset its timer. Urgent,
  already-admitted repairs now skip optional preparation, consistently with the
  existing override. A two-second regression requires an anchored repair task
  and exact full-state rollback replay; it fails before this change.
- **Attempt clock owned the wrong phase.** The six-second execution window was
  spent travelling to the entry. Alignment now uses its existing monotonically
  improving-distance/no-progress guard; the bounded window starts on committed
  run-up/flight execution. Its duration is unchanged.
- **Crest crossing mistaken for a missed launch.** The missed-runway test ran
  before launch completion, and completion required an unsupported tick. Final
  wheel/settling support can remain latched at the crest, discarding a valid
  repair just before takeoff. Spatial completion (selected crest, usable lateral
  lane and sufficient height) now runs before missed-runway classification.
  Unrelated hops and passes below/outside the crest still do not qualify.

The aligned low-power Tornado case still failed after the clock change alone;
the launch-handoff correction was also necessary. With both, all four aligned
handoffs restore health through the actual ring rule.

## Ground path following

The driving trace shows chassis heading improving while sideways tyre velocity
still carries the car outside the launch lane. A distant crest target makes the
return to the centerline too shallow. Resource paths now use a local pursuit
point on their anchored incoming/outgoing segments, with the existing preview
distance and wall visibility check. The actual arrival corner remains unchanged
for planning identity and prediction. Required race gates retain their separate
navigation. There is no larger prediction search or new per-car/track rule.

Earlier experiments extending preview time by the steering estimate, or adding
a grip-based settling allowance to the run-up length, did not consistently solve
the problem. They are not shipped. Longer run-up geometry alone does not make a
point-seeking controller track that line.

## Current qualification

| Start | From original grid | Correct only alignment at first run-up handoff |
| --- | --- | --- |
| Crab, power 40 | Heals at about 49 seconds | Heals |
| Crab, power 98 | No repair within 60 seconds | Heals |
| Tornado, power 40 | Heals at about 52 seconds | Heals |
| Tornado, power 98 | No repair within 60 seconds | Heals |

The counterfactual preserves recorded power, speed, damage and AI memory. It
centers the car at the selected entry and aligns heading, steering and horizontal
velocity with that runway. It is a test fixture, not game behavior. All four then
heal about 1–1.3 seconds after handoff. This narrows the high-power failures to
approach control rather than proving it is solved. The low-power grid times are
still slow; the earlier Crab scenario healed in about 26 seconds.

Both low-power full-grid scenarios require actual health restoration within the
original minute and compare complete state against GGRS replay on every tick.
Normal short tests cover commitment, reaching the selected run-up and completing
all four aligned flights. None count merely choosing a repair as success.

```sh
cargo test -p nfm-sim urgent_feasible_repair
cargo test -p nfm-sim aligned_repair_handoffs
cargo test -p nfm-content damaged_low_power
cargo test -p nfm-sim report_garden_repair_entry -- --ignored --nocapture
cargo test -p nfm-sim report_aligned_garden_repair_handoff -- --ignored --nocapture
cargo test -p nfm-content report_garden_repair_efficiency -- --ignored --nocapture
```

The short CSV records the planner's pre-physics state and actual issued controls
per tick. The separate bounded log records task/memory every 100 ms. Comparing a
post-physics position to the previous planning observation would shift the cause
by a tick. Reports live under the system temporary directory.
