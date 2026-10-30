# Physics test contracts and outstanding failures

Java parity, a justified time conversion, gameplay quality and rollback
determinism are different contracts. They must not be judged using one failure
count. In particular, deterministic replay means repeating the same simulation
at the same tick rate; it does not mean identical trajectories at different
rates.

## Source parity

The four integration tests in `tests/physics.rs` (enabled by `legacy-oracle`)
compare the ordinary source step with independently executed Java fixtures.
They currently pass. Their coverage is finite, not proof of exhaustive parity.
The authored duration is one update at `1100/53` Hz. A configured 20 or 21 Hz
step deliberately has a slightly different duration. Experimental motion also
contains documented geometric corrections, continuous arithmetic and behavior
choices, so bitwise Java equality is not its contract even at native duration.

For an unexplained difference near that rate, compare the same state at source
duration before investigating subdivision. The [re-entry direction fix](contact-reentry.md)
is an example: it corrects a mistaken experimental policy visible at native
duration, rather than tuning high-rate bounce strength.

## Audit of the 18 existing full-suite failures

These names remained failing before and after the re-entry fix. No expectations
were loosened or cases ignored to lower the count. The table identifies the
contract actually asserted and does not certify every expectation as correct.

| Test (short name) | What the failure means |
| --- | --- |
| `landing_recovery_preserves_speed_from_tumbled_and_equivalent_upright_poses` | AI/gameplay speed retention; not Java parity. |
| `route_ambush_approaches_a_computed_spot_then_intercepts` | AI tactical progression within its test window. |
| `repeated_behaviors_keep_independent_memory` | AI behavior-memory isolation; a local logic contract. |
| `standard_and_table_ramp_entries_remain_upright_and_clear_the_obstacle` | Ordinary nonexperimental path; its experimental counterpart passes. Source fixtures establish source behavior, not this improved-gameplay expectation. |
| `separating_wheels_do_not_let_the_chassis_drift_through_a_wall` | Ordinary path; repaired experimental counterpart passes. |
| `resolving_separating_contact_does_not_add_an_impact_impulse` | Ordinary path; experimental counterpart passes. |
| `a_separating_car_on_the_open_back_is_not_snapped_to_the_front` | Ordinary path; experimental counterpart passes. |
| `a_resting_car_can_drive_along_a_wall_instead_of_jittering_in_place` | Ordinary path; experimental counterpart passes. |
| `existing_ground_overlap_does_not_become_an_angular_velocity` | Stale assumption: it requires different initial overlaps to produce nearly equal angular changes. The retained compression response explicitly includes initial repair. Equality is not a justified contract. |
| `side_contact_turns_from_the_chassis_offset_without_an_airborne_nudge` | Assumes a particular mass-offset torque direction. Java uses compression and channel ordering, not rigid-body torque/inertia. This expectation needs a gameplay justification. |
| `a_separating_supported_corner_does_not_amplify_its_penetration` | Monotonic individual-corner depth, despite changing orientation and reconstructed geometry. Not a general invariant of the temporary-probe model; trace the actual response before calling it a duplicate impulse. |
| `floor_impulses_remain_reachable_across_fall_angles_speeds_and_rates` | Combines a minimum rebound with a reach bound inferred from rigid geometry. Temporary probes can deform during travel, so actual probe eligibility must be examined independently of that bound. |
| `side_impact_restitution_is_an_event_response_and_replays_at_every_rate` | Combines valid same-rate replay/impulse checks with a requirement that both sides impact within half a second. The recorded failure is the latter; it does not establish a restitution or replay defect. |
| `angled_impacts_rebound_beyond_the_contact_skin_at_every_rate` | Minimum rebound/gameplay expectation. Its `5*h` threshold is also out of date: the current contact reach is geometric, not time-scaled. It is not a Java fixture comparison. |
| `neutral_rear_first_landing_does_not_balance_on_one_axle` | Requires all wheels near the plane after four seconds. Useful gameplay goal, not an analytical time-conversion identity. |
| `oblique_landings_bring_unsupported_wheels_down_across_tick_rates` | Requires sustained full support after a fixed settling period. Gameplay/recovery qualification. |
| `shared_state_landings_settle_across_tick_rates` | Requires support, low speed, near-flat orientation and stability by a deadline. Broader than parity or absence of movement glitches. |
| `vertical_pitch_landings_recover_without_motion_snaps` | Mixes motion bounds with eventual recovery. The recorded failure is failure to leave an edge, not a detected motion snap. |

Thus three failures are AI, five exercise ordinary comparison behavior whose
experimental counterparts already pass, and ten concern experimental motion
with mixed assumptions and gameplay goals. They are not eighteen verified
default-physics bugs or eighteen failures to match Java.

## How to use these tests

- Keep the Java fixtures as source-port checks.
- Use small operator tests for units, geometric invariants, direction and
  duration composition where composition is actually part of the model.
- Check actual contact probes and arriving channels to validate event decisions;
  do not infer a rigid-body contact law that the source never used.
- Keep settling, recovery and rebound requirements distinct from parity. Decide
  their desired gameplay behavior explicitly before changing the solver for them.
- Keep same-rate replay exact. Observe cross-rate trajectories without imposing
  equality on nonlinear contact sequences or source quantization boundaries.

This audit leaves the legacy failures visible. Replacing stale expectations or
consolidating overlapping gameplay tests is separate from fixing the re-entry
direction bug; a lower count alone would not validate a physics change.
