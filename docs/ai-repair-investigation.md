# Repair phase investigation

Drivers v46–v47 break the Garden failures into approach commitment, ground alignment,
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
  repair just before takeoff. Spatial completion (selected crest, actual surface
  span and sufficient height) now runs before missed-runway classification.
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

Driver v47 makes three further changes:

- Resource steering evaluates the same refined pursuit point as the follower.
  The old predictor penalized leaving the original incoming segment even when
  rounding that advisory corner was the requested maneuver. Real race gates
  keep their separate arrival/crossing rules.
- Before a bend, preview reserves the existing source wheel/yaw response time
  plus component-wise tyre-velocity alignment time. After the bend it returns
  to local segment pursuit. Chassis heading alone does not establish alignment.
  The tyre estimate is checked against real flat-asphalt settling. There is no
  longer simulation horizon, extra candidate grid or per-model rule.
- Material observations now match the solver: bare ground is class 1 (75%
  grip), not asphalt. Material is chosen by horizontal tracker coverage and
  authored order, independently of supporting height. Predictions update it
  along their motion rather than freezing the starting material. A static
  material index and a bounded query window reuse the existing cell utility;
  per-step queries do not rescan the whole track. Boundary and overlapping
  local/giant-patch tests compare it against the source lookup. The source
  lookup was extracted without changing its logic.

A valid crest handoff also distinguishes the radius-eroded planning lane from
its underlying ramp span. Removing the same geometric erosion for the handoff
allows a real launch near an edge; it does not authorize launching from outside
the actual surface. Unit cases retain those boundaries.

An attempted residual-drift terminal cost did not consistently fix alignment
and is not shipped. Extending run-up length alone was also insufficient.

## Current qualification (driver v47)

| Start | Original grid, actual repair | First attempt |
| --- | --- | --- |
| Crab, power 40 | About 6.3 seconds | Completes |
| Crab, power 98 | About 5.1 seconds | Completes |
| Tornado, power 40 | About 21.8 seconds | Still misses the narrow ramp sideways |
| Tornado, power 98 | About 5.6 seconds | Completes |

Driver v46 recorded about 49/52 seconds for the two low-power cases and no repair
within a minute for either high-power case. Correcting material prediction
exposed a low-power Tornado miss that an earlier, less accurate four-case run
had hidden; that earlier first-attempt result is not the current qualification.

The counterfactual preserves recorded power, speed, damage and AI memory. It
centers the car at the selected entry and aligns heading, steering and horizontal
velocity with that runway. It is a test fixture, not game behavior. All four then
heal about 1–1.3 seconds after handoff. This isolates navigation from flight capability.
All four full-grid scenarios now require actual health restoration within the
original minute and compare complete state against GGRS replay on every tick.
Three also require completing the first committed approach without abandoning
it. The fourth first-attempt test is explicitly ignored as a known regression
target, not weakened to accept a retry.

Low-power Tornado departs through the ramp's side before its top. The planner
currently sees ground beside the ramp as safe but does not receive a required
launch passage/width constraint. That is the next navigation gap; forcing a
crest handoff after missing the surface would hide it. Some nearby launches also
need better late-flight correction. No tested success establishes general repair
reliability on arbitrary tracks, seeds or damage/traffic conditions.

```sh
cargo test -p nfm-sim garden_racers_complete_selected_repair
cargo test -p nfm-sim urgent_feasible_repair
cargo test -p nfm-sim aligned_repair_handoffs
cargo test -p nfm-content navigates_to_the_garden_repair
cargo test -p nfm-sim report_garden_repair_entry -- --ignored --nocapture
cargo test -p nfm-sim report_aligned_garden_repair_handoff -- --ignored --nocapture
cargo test -p nfm-content report_garden_repair_efficiency -- --ignored --nocapture
```

The short CSV records the planner's pre-physics state and actual issued controls
per tick. The separate bounded log records task/memory every 100 ms. Comparing a
post-physics position to the previous planning observation would shift the cause
by a tick. Reports live under the system temporary directory.


Release mixed-pack profiling (same host, seed 0, six bots, 120 Hz, 60 seconds per
stage) records whole-tick p99 of 0.82/1.56/3.02/3.34 ms on stages 1/7/17/26.
Instrumented replay preserves exact state. Minimum active bots are 6/5/3/5;
these are not all-survivor timing comparisons. The 1 ms performance goal remains
open. Clearance qualification dominates the slowest cases, not material lookup.
