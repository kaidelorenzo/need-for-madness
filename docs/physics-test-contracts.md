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
step deliberately has a slightly different duration. Experimental motion contains documented numerical clock conversions and
continuous arithmetic; independently qualified source-rule changes belong to
`java_bug_fixes`. Bitwise Java equality is not their combined contract even at
native duration.

For an unexplained difference near that rate, compare the same state at source
duration before investigating subdivision. The [re-entry direction fix](contact-reentry.md)
is an example: it corrects a mistaken experimental policy visible at native
duration, rather than tuning high-rate bounce strength.

## The original eight unit failures have been reviewed

The [component review](failure-component-review.md) records the reproducing
states, corrected contracts, actual AI defect, unchanged gameplay requirements,
and content-level qualification. The earlier review passed its then-current suite. The [current work plan](current-work-plan.md) records today's checks and the goals reclassified after removing unsupported replacements.

The result came from separating quantities and responsibilities, not fitting
physics to endpoints: target validity versus pursuit admission, driving setting
versus passive velocity, actual contact probes versus rigid reconstruction,
and individual reflections versus complete-bounce timing. Finite-platform
projection is also checked against independently executed Java, including the
subsequent rigid-corner residual. Java-reference and
same-rate replay checks remain strict. The later
[source contact-direction repair](contact-reentry.md#source-direction-bug-and-independent-flag-v75)
has a Java reproducer, a frozen same-state comparison, and a full neutral-landing
motion regression. Its clock and Java bug-fix switches remain independent. The
[source origin-drift follow-up](contact-reconstruction.md#missing-ground-contact-source-origin-drift-v76)
adds strict Java phases, a derived coordinate-error contract, and predicted
contact ticks for each declared gravity integrator. It removes the incomplete
drops without changing observation windows or fitting gravity.

## Continuing workflow

- Keep Java fixtures as source-port checks.
- Freeze the incoming state at the first failing boundary; do not require a long
  flight to reproduce a small local operation.
- Check the input quantities and units before changing runtime code.
- Distinguish established time conversion, experimental adaptation and reproduced
  Java bugs. Ordinary Rust AI logic is outside those physics options.
- Keep scenario coverage after reducing the local contract. Invalid expectations
  should be replaced with justified checks, not met using a new coefficient.
- Keep motion alarms running after overlap observations; geometry reports do not
  suppress motion or contact-timing failures.
- Treat passing checks as their stated contracts, not proof of complete Java
  handling, visual clearance or correct behavior on every track.

## Clearance observations versus solver contracts

The three former landing failures required every rebuilt rigid corner to stay
above the floor within 0.1 cm. The independently executed Java fixtures and
coordinate equations show that this is not a constraint of its temporary-probe
architecture. That requirement has been replaced, not met by altering physics
or increasing an allowed penetration depth. Runtime physics and protocol remain
unchanged in this test review.

The two 5,208-case sweeps retain their entire pose/car/rate/input matrices and
two-second motion checks. They additionally require first contact at the tick
predicted by each declared gravity integrator. Original abrupt-motion limits
remain strict. They report overlap onset/depth, peak and sampled duration using
the same 0.1 cm cutoff. The saved side-drop cases remain active with contact and
motion contracts and explicit overlap observations.

Phase checks separately require the actual free/contact probes to follow the
floor's eligibility and restitution rules. Reconstruction must preserve the
projected centroid and velocity channels; it does not preserve every projected
corner. Exact replay remains required on impulse ticks. There are 84 additional
mirrored, overturned and steep cases spanning both clocks and seven rates.
The original Java all-four and staggered rebound fixtures remain strict.

This does not certify that all overlap is harmless. Visible mesh clipping,
missing rebounds, persistent bad support and undesirable bounce style remain
playtesting concerns. Virtual anchor overlap alone does not identify which of
those is occurring. See the [landing workflow](physics-testing.md#landing-sweep).

## Visible playtesting defects

The [Grapefruit Power investigation](grapefruit-playtest.md) reproduces reduced
high-rate ramp launch height and actual visible body-panel intrusion during a
tilted landing. These are not merely virtual-anchor overlap observations.
The retained squared-shortening correction has two new component checks and an
actual staggered-landing/replay regression. It improves 120 Hz takeoff height and
intrusion, but does not qualify every trajectory, rate or visual contact. The green-road artwork
also has a separate depth-layering mismatch with Java's object painter.

## Historical full-check status (v77–v80)

The following records the earlier implementation. Unsupported follower/fit
policies described here have since been removed. Current checks, changed
contracts and unresolved goals are in the [work plan](current-work-plan.md).

The stage-26 Nimi touchdown alarm has been resolved by the
[experimental body-following correction](contact-reentry.md#timed-body-following-at-touchdown-v77).
The physical stabilization target and impulses are unchanged; the visible body
now uses its existing elapsed-time response instead of being reset directly.
The original 90-degree motion limit remains, and the complete authored-track
throttle sweep now passes. This is an experimental-response consistency fix;
Java's source visual reset is separately pinned by 24 new native cases.

The formerly failing `loading::expanded_driver_finishes_stage_26` now passes
at 30 and 120 Hz within its unchanged 600-second window. A small fenced-ramp
reproducer isolated a mismatch between point-sized detour planning and the
controller's waypoint capture tolerance; the path search now reserves that
same radius/travel tolerance. See the [component review](failure-component-review.md#follow-up-stage-26-detour-capture-tolerance-v78).
No physics or preset tuning was needed. All active simulation/content checks
pass; this does not qualify expert AI performance or every gameplay edge case.

The landing targets pass: 13 checks in `landing_sweep` and 8 in `landing_matrix`,
each retaining two ignored reports. The simulation unit suite has 340 passes
and 69 ignored reports, including the new followed-body tests and
saved-touchdown replay. The new trace stages are test-only and do not change
the source physical-phase CSV schema.

The broader run also found a stale stage-1 source-recording digest fixture. A
read-only audit recovered **all 549 old hashes** after removing only ten encoded
bytes added by later state fields: false grip-sample validity, zero roughness
phase, and the absent drive-handoff tag. The source path leaves these fields
constant. The existing Rust fixture was refreshed only after this review; its
input recording, frame-by-frame embedded/external state equality and final
checksum assertion remain strict. No compatibility hashing code or diagnostic
example was retained. This refresh is not a Java-oracle update or a physics fix.

```sh
cargo test -p nfm-content --test landing_sweep --test landing_matrix -- --nocapture
cargo test -p nfm-sim --lib mirrored_and_capsized_landings
cargo test -p nfm-content --test physics_continuity authored_tracks_have_no_abrupt_motion
cargo test -p nfm-content --test loading expanded_driver_finishes_stage_26
```


### Body pose following (v80)

The [pose-following review](body-pose-smoothing.md) adds an independent Java
fixture, a moving-target convergence property, and active mirrored landing
checks. Those checks assert visible panel clearance when the physical hull is
clear, without lifting the body or changing its outgoing channels. Frozen
contact replay remains exact. A separate straight-road rejoining regression
preserves shallow merges through intermediate markers, bounded by corners and
gates; the existing mixed stage-1 pack test retains its original finish budget.


### Floor reconstruction (v81)

The [floor repair](floor-rebuild-repair.md) adds a strict physical-anchor
clearance regression and a combined-angle saved-state replay. Tests retain the
inverse's centroid contract at `before_floor_repair`; the final pose must differ
only by the mathematically minimal floor-normal translation. No impulse or
angle assertion is relaxed. The ordinary Java phase fixtures still reproduce
the source defect with bug fixes disabled. Additional ignored reports observe
oblique landings, native-clock/source-repair controls and launch-phase variation.


## Independent evidence for the Java bug-fix branches

| Repair under `java_bug_fixes` | Independent Java reproducer | What it establishes |
| --- | --- | --- |
| Per-wheel grip eligibility | `PartialSupportRunner` / `partial_support.csv` | Grip erases gravity on a hanging axle when the historical driving latch is set. |
| Contact rotation direction | `ContactDirectionRunner` / `contact_direction.csv` | A frozen contact rotates away from the projected patch. |
| Exact origin inverse | `LandingStepRunner` free-fall case / `free_fall_origin_steps.csv` | Reconstruction adds uncommanded translation despite unchanged physical orientation. |
| Floor constraint after rigid rebuilding | `LandingStepRunner` floor cases / `landing_floor_projection_steps.csv`, `landing_staggered_floor_steps.csv` | Rebuilt anchors can penetrate the floor after temporary points were projected clear. |

As of v83, all intentional behavior policies are gated by `java_bug_fixes`.
The following additional source observations are independently pinned:

| Repair | Independent Java reproducer | What it establishes |
| --- | --- | --- |
| Wall contact consistency | `WallMotionRunner` / `wall_motion.csv` | Mixed wheel velocities can skip clearance; source per-wheel rebounds can leave shared translation inward; radius exceptions can apply outward/back-side impacts. |
| Air-control guard and bounds | `BehaviorPolicyRunner` / `behavior_policy.csv` | Down release can test Up momentum, release can cross its stopping bound, and growth can overshoot the existing maximum. |
| Exact collision tie-break | `BehaviorPolicyRunner` / `behavior_policy.csv` | Identical momentum/mass can leave both directed collision passes without a dominant car. |
| Reverse-travel angle roundoff | `CarContactEpisodeRunner` / `car_contact_episode.csv` (Masheen, update 4) | Float squaring produces a cosine of about -1.0000000082. Java narrows `acos(NaN)` to zero while moving backward; the independent clamp repair returns 180 degrees. |
| Separating car-contact transfers | `CarContactEpisodeRunner` separating mode / `car_contact_separating.csv` | Masheen/Tornado start moving apart at relative speed +165. Original `Mad.colide` reverses this to −187.5 and adds 5,073/6,157 damage in one call. Source comparisons retain the defect; the repair suppresses transfers for an opening pair without scaling the first impact or sustained lift. |

Independent evidence establishes a source defect; it does not prove every detail
of a replacement policy or qualify all gameplay. Classification and limitations
are explicit in the [option audit](physics-options.md). The old shared-support
fitting and saved grip-budget replacements are no longer retained. Do not infer
an independently reproduced Java defect merely from flag membership.

These runners use the pinned Java movement or collision function. Traced cases also check
that observations leave the uninstrumented result unchanged. The original
behavior is reproduced in Java; the proposed repairs are verified in Rust.
That does not establish that every complete Java race reaches the frozen state,
or that a repair automatically preserves every aspect of gameplay feel.
The grip fixture was missing from this independent set before the current audit;
its earlier source-path characterization alone was not equivalent evidence.

## Native candidate review

This records the v83 evidence review. **v84 removes the unsupported replacements**
identified below; see the [current option audit](physics-options.md). The original
Java fixtures remain unchanged and active.

`CandidateRepairRunner` executes the pinned original movement pass for eight
updates in each of eleven local cases. Each phase-instrumented execution is
checked against a separate uninstrumented execution. The `candidate_*.csv`
fixtures contain 616 phase observations and 88 final states, including body
angles, wheel channels, drivetrain speed and support flags. Rust must match
both at `Step::SOURCE`; a closer high-rate endpoint is not used as evidence.
The fixtures seed local states to isolate decisions. They do not establish
that every seed is reached during an ordinary race.

| Case / fixture | Original Java observation | What this supports |
| --- | --- | --- |
| `candidate_departure` | All free probes are 33 cm clear of the floor; stale grip changes upward channels from -33 to -18 in the same pass | A native unsupported-grip defect, supplementing the existing hanging-axle fixture. The supported-wheel guard already addresses it; early clearing of the whole-car latch is a broader change |
| `candidate_stale` | A ramp leaves paired probe heights at 229.19 / 250 cm and generates a 9-degree roll. The earlier four-floor count then resets roll to zero | Rejecting the stale flat count. The regression verifies the repair preserves projected points and outgoing velocities |
| `candidate_skin` | A free departing probe moves from 250 to 246 cm, then is projected back to 250 with velocity still -4 | Rebound recapture exists natively. Whether suppressing small rebounds is a bug or deliberate settling is not established |
| `candidate_support` | Four projected probes are at 250, but rigid rebuilding places two at 271.58; the car levels itself by update 8 | The existing floor-rebuild defect, not a new need for a full orientation fit. The test removes overlap using minimum floor translation while retaining the source angle |
| `candidate_weak_zero`, `candidate_weak_small`, `candidate_weak_medium` | Zero wheel-rate difference yields zero roll. Differences of 0.001 and 0.1 both yield one degree per update, accumulating eight degrees | Java's explicit minimum-turn mechanic. Its discontinuity is real; replacing the minimum with a velocity-dependent curve is not thereby proven a Java bug fix |
| `candidate_handoff` | Starting with demand 230 and wheel speed 200, the default untracked surface permits 15 units of grip. The first update ends with demand and wheel speed both 215 | The native source handoff works as written. Its finer-step extension loses demand sooner; that is not a reproduced Java defect. The current repair and original agree on this native first handoff |
| `candidate_rest_follow` | A stationary supported slope keeps the visual pitch at 20 while the physical target starts at 30 and subsequently changes | A native mismatch due to the rest guard. This supports examining that guard, not replacing every part of following |
| `candidate_wrap_follow` | Visual 360 and physical 0 describe the same orientation; Java nevertheless turns the visible pose to 178 on the first update | A seeded full-turn representation error. Reachability during normal play remains unqualified |
| `candidate_snap_follow` | A physical 5-degree angle snaps to zero, and visual 89 immediately resets to zero too | Explicit source snap behavior. Its existence does not establish that bypassing the follower is a bug |

### Are the repairs minimal?

Not all have that qualification. The wrong-component air-release guard and
existing-limit clamps are small local repairs. The origin inverse and minimum
floor translation have clear geometric contracts. The new stale-count case
supports a final-plane eligibility check without changing contact impulses.
The supported-wheel grip guard already fixes the reproduced unsupported-channel
correction; the additional whole-car latch change needs a separate justification.

The full support fit is broader than the reproduced overlap requires. The weak
minimum replacement and saved grip budget are not established native Java bug
repairs. Rest-guard and turn-alias evidence also does not independently justify
preserving the follower across Java's intentional physical snap. The wall
replacement repairs independently reproduced source defects, but those defects
do not prove that every detail is the smallest possible repair.

The v83 review added evidence and negative findings without changing runtime
physics. The v84 follow-up removes the unsupported rules instead of manufacturing
a failing Java test for intentional behavior.

```sh
cargo test -p nfm-sim --lib candidate_repair_tests
cargo run -p nfm-tools -- oracle
```
