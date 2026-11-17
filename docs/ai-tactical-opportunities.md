# Tactical opportunities and behavioral qualification (driver v59)

This work improves attack admission and pursuit execution. It does not establish
a win-rate improvement or require either side of a pack race to survive.

## Decisions and movement

Chase admission uses the greater of current-power terminal speed and existing
horizontal momentum, rather than the car's advertised full-power maximum.
The quadratic interception estimate still assumes constant rival velocity and
instant access to that speed envelope. It can reject an implausible chase; it
does not certify acceleration, steering, policy speed limits, contact or success.

Opportunistic ground attacks (`opportunity` and `race_threat` targeting) require
a clear footprint corridor toward their tactical aim. Direct pursuit/intercept
queries stop at estimated contact distance, so an opponent in front of a wall
remains attackable. Blocking and rear-approach tactics check their staging
point. Existing finite-wall geometry distinguishes barriers from overhead
structures; this is not a new obstacle classifier or pathfinder.

Deliberate hunting policies can still choose targets requiring a detour.
Ground corridor queries do not reject aerial attacks. Ambush setup keeps its
separate site/arrival qualification; the pursuit check applies after launch.
These distinctions avoid turning every policy into a cautious racing driver.

Slow planning owns target selection, pursuit budgets and cooldowns. Fast control
refreshes a committed target's aim from live motion using the same aim function
as planning. It does not select another opponent or renew the pursuit lease.
A blocked cached attack yields to the next applicable movement intent before
the next planning result is applied. An old frozen job cannot restore an attack
whose live corridor is now blocked.

The changes add no persistent state, new configuration fields, timers or physics
rollouts. Chase calculations and wall queries are synchronous read-only work.
Bot content agreement uses AI driver v59; physics/race format v108 and wire 147
are unchanged.

## Behavioral cases

Tests run the real simulation with controlled starts and ordinary inputs:

| Situation | Required behavior |
| --- | --- |
| Same chase at low versus full power | Reject the faster constant-motion forecast at low power; execute the full-power chase against prescribed inputs |
| Momentum above powered terminal speed | Retain credit for existing motion in the optimistic estimate |
| Near opponent behind a barrier, farther opponent in the open | Prefer clear opportunistic contact; a hunter may choose the detour |
| Opponent immediately in front of a wall | Allow contact without requiring passage through the opponent's center |
| Overhead structure above both cars | Keep the ground opportunity available |
| Committed opponent moves behind a wall | Invalidate movement before replanning, including after restoring a pending job |
| Moving opponent between slow planning updates | Refresh steering aim each physics tick while retaining target ownership |
| Reachable offset oncoming car | Steer and produce actual physical contact; reproduce it through rollback |

Discrete choices are checked at 21 and 120 Hz. The moving-target/contact cases
use GGRS sync replay. The blocked-target counterfactual restores the nonzero
simulation clock and pending planning state, then compares every resulting
snapshot; it does not reset the job to make the test pass.

```sh
cargo test -p nfm-sim --lib tactics_tests::opportunities
cargo test -p nfm-sim -p nfm-content --all-targets --all-features
cargo clippy -p nfm-sim -p nfm-content --all-targets --all-features -- -D warnings
```

## Comparative reports

Four old broad acceptance gates are now reports: opening-grid health, mixed-pack
lap counts at a fixed time, full-car-pool finisher quotas, and uninterrupted
power exposure through a lap. They print observations without enforcing those
quotas. This is a testing-policy change, not evidence that the measured behavior
improved. Keep individual progress, damage, power, elimination and race outcomes
together when investigating the results.

```sh
cargo test -p nfm-content --test ai_diagnostics report_garden_grid_contacts -- --ignored --nocapture
cargo test -p nfm-content --test loading report_mixed_stage_one_pack_progress -- --ignored --nocapture
cargo test -p nfm-content --test loading report_default_racer_pace_across_the_car_pool -- --ignored --nocapture
cargo test -p nfm-content --test ai_diagnostics report_on_route_lap_power -- --ignored --nocapture
```

Controlled traffic responses, checkpoint collection, real power awards, repair
execution and deterministic replay remain acceptance tests. Adverse race reports
should produce a concrete decision/execution scenario, rather than another
population quota or a policy change fitted to an aggregate.

## Verification and limits

All simulation/content features and targets pass: **812 tests passed, zero
failed, 230 ignored**. Strict Clippy passes. The four converted reports and the
existing paired tactical-pack report run successfully; their results are
observations, not additional quality passes.

The geometry check is a local opportunity estimate. It does not prove a curved
steering path, jump clearance, future opponent inputs or a favorable outcome.
The oncoming-contact fixture establishes one execution capability, not universal
interception skill. Broader competitive strength still needs varied reference
opponents and investigation of concrete mistakes on holdout tracks/lineups.
