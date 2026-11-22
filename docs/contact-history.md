# Bounded collision-trajectory history

`[race] contact_history = true` is enabled by default. Set it to `false` for
fresh probes. The server or casual P2P room host owns this race setting; it is
distributed to clients and included in content agreement. Race agreement is
v110. The old `wheel_rotation` configuration and all
negative-compression angular-response code have been removed without compatibility.

## Model

The body remains rigid and updates at the configured physics frequency. The
existing free compression/angular law remains unchanged. Retained history is
used for collision trajectories, not as an additional angular strain response.
Source restitution and wheel-channel impulse strength are unchanged.

After contact, center the projected temporary probes and reconstructed rigid
anchors. Align their horizontal footprints using the least-squares planar
rotation, then retain the remaining displacement:

```
residual_xz_i = rotate_to_best_match(center(projected_xz_i)) - center(reconstructed_xz_i)
residual_y_i = center(projected_y_i) - center(reconstructed_y_i)
h = elapsed_seconds * LEGACY_UPDATES_PER_SECOND
next_probe_start_i = current_rigid_i + max(0, 1-h) * previous_residual_i
```

Centering prevents memory from directly adding shared translation. Aligning
heading removes the best-fit rigid yaw already represented by the rebuilt body:
the free probe pass advances all four horizontal points by the same average
velocity while body yaw is calculated separately. Without alignment, their
heading difference can be retained as deformation and cause persistent
alternating support during a spin. The fit preserves remaining non-rigid
horizontal displacement and vertical residual. It is a geometric decomposition,
not an extra force or fitted damping factor; it cannot distinguish a true
deformation that happens to resemble rigid yaw. Subsequent contacts and
reconstruction can still change body motion. The residual stays in world
coordinates after alignment; no extra angular force is added.
The angular stage sees the ordinary free rigid-reference response and actual
contact projection. Treating retained geometry as a free angular strain state
was tested separately and is deliberately excluded: it substantially increased
rotation in some saved landings. See [candidate diligence](probe-candidate-diligence.md).

## Constants and how they were chosen

There is one model timescale: **one authored Java update**. The reference rate
is the existing `LEGACY_UPDATES_PER_SECOND = 1100 / 53`, about 20.75 Hz, derived
from the original racing loop's nominal update interval. One interval is about
48.18 ms. It is not the physics rate or render rate.

The `1` in `1-h` means that a whole authored-size step regenerates fresh probes,
as Java does. At 120 Hz, each step retains about 82.7% of the previous residual;
at 240 Hz, about 91.4%. At 21 Hz, about 1.17% is retained. At `h >= 1`, history
is disabled for the step rather than applying a negative retention.

At fine rates this is geometric decay, not an expiry deadline: an unforced
residual retains roughly a third of its size after one authored interval, tending
to `exp(-1)` as the timestep becomes small. New relative motion can keep adding
to it. The interval is a relaxation timescale, not a maximum age or countdown.

This is an explicit-Euler relaxation interpretation of source regeneration.
**The one-update relaxation is an intentional model choice, not a uniquely
derived missing time conversion.** Java's immediate geometric reset does not
specify a finite continuous relaxation constant. The choice matches the fresh
probe boundary at `h=1` and performed well in the documented controls; no gain
was fitted to a bounce height or landing distance.

There is no landing timer, angle/speed threshold, fourth-wheel trigger, minimum
bounce gain, fixed reset phase or fitted decay coefficient. Four probes and
their centroid follow the source layout. Exactly zero residual is omitted;
there is no small-motion cutoff.

## State, lifecycle and walls

Each car's integration state stores the twelve centered residual coordinates,
the preceding final physical pose, and its support offset. Snapshots and
forecasts copy this state, and state digests hash it. No render state or global
research accumulator participates in production physics.
The option is race-wide; humans and bots each have their own independent state.

The previous final pose must match the next movement entry exactly. An external
pose correction/teleport or support-offset change discards the old trajectory;
there is no fitted distance tolerance. Repair explicitly clears history.
Creating or restarting a race creates fresh integration state. Disabling the
flag clears any previous history on the next movement step.

Wall queries use the preceding query geometry. Final rigid-wall clearance uses
the preceding **rigid** geometry. A retained query can remain outside a wall
while reconstruction moves a rigid corner across it; therefore the retained-
history path also constrains finite front-side rigid crossings even when the
query did not establish that face. This is a positional constraint and adds no
impact impulse. Back-side arrivals and motion above/beyond finite walls remain
unconstrained. Candidate faces retain the existing model ownership and continued-
support rules, including traversable joins between adjacent half-pipes. Rigid
correction also reports contact to prediction/AI; it cannot silently make a
blocked route appear clear. Existing dirt-ramp-side and wall-steering tests exercise this
distinction. Without retained query history, the previous wall path remains.

## Testing

Active runtime tests cover hashed state, per-step save/restore, clearing on
repair and geometry discontinuities, and no history for disabled/coarse steps.
The existing GGRS tests exercise the new default. Native Java fixtures retain
fresh probes. The descriptive landing matrix includes fresh ordinary, fresh
experimental and contact-history modes; observations are guides rather than
identical-trajectory requirements across rates.

The v108 comparison matrix has 29,232 rows, including 9,024 contact-history
scenarios, with no motion alarms. The eight replay fingerprints now explicitly
cover experimental scaling, Java repairs and contact history. The reviewed Rust
stage-1 checksum fixture was regenerated for the added state encoding; recorded
inputs and independent Java fixtures were not changed.

Ordinary-port continuity controls explicitly select fresh probes; modern
controls exercise the new default. Render-clearance tests run both models,
retaining the older clipping witness on the fresh-probe control. No rendering
correction was added to accommodate this physics change.

### AI qualification

The subsequent [AI investigation](ai-outcome-investigation.md) records the
repair/runway fixes and revised component/episode contracts in AI driver v58.
The five-failure counts below describe the original integration run.

The final full-workspace run has **1,292 passing tests, five failing AI outcome
tests, and 241 ignored tests**. The game/menu/rendering suite passes 316 tests
with 15 ignored. All networking/server and GGRS targets pass. These results are
from Linux; they do not establish cross-platform hash qualification.
Strict workspace Clippy (`--all-targets --all-features -- -D warnings`) passes.
Cargo still reports the existing `bluer 0.16.1` future-compatibility notice.

Compared against the previous branch (`40101c4`), two existing content-AI failures
remain, one previously failing case now passes, and three previously passing AI
outcome checks regress. These remain active tests:

| Check | Previous branch | Contact history |
| --- | --- | --- |
| On-route jumps maintain the required power | Fail | Fail |
| Low-power Garden repair obstacle detour | Fail | Fail |
| Failed launches can build power and repair | Fail | Pass |
| Banked refill preserves the next ramp opportunity | Pass | Fail |
| Urgent repair run-up finishes its first attempt | Pass | Fail |
| Standstill repair run-up at different entry speeds | Pass | Fail |

These are power/repair outcomes. Their replay checks do not report divergent
state. They require follow-up on AI decisions with the changed trajectories;
no physics gain or test outcome threshold was adjusted to make them pass.

See [current work plan](current-work-plan.md) for the broad-suite results and
remaining qualifications. The earlier investigation documents are historical:
their test-only accumulator predates the production lifecycle and wall integration.

```sh
cargo test -p nfm-sim --all-features
cargo test -p nfm-content --test landing_matrix report_landing_comparison_matrix -- --ignored
cargo test --workspace --all-features --no-fail-fast
```
