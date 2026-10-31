# Component review of the eight simulation-unit failures

Model v74 / protocol 121 changes AI pursuit admission. It makes **no runtime
physics changes**: the normal port/time conversions, experimental adaptations
and Java bug-fix option remain distinct and unchanged in this revision.

## A real AI policy bug

The computed-route ambush used a constant-speed *point pursuit* estimate to
revalidate an already selected target. In the recorded failure, the bot was
near its ambush point when the opponent passed just ahead of the bot's current
position. A point interception at equal maximum speed had no future solution,
so the ambush cancelled before evaluating arrival at its selected site.

The reduced test constructs that nearby passing-target state. It proves both
that the point estimate is absent and that the target is otherwise valid. The
old code fails this test. Target validity now checks identity, activity, height
and range. New ordinary pursuits additionally apply the interception admission
limit. Existing commitments retain their pursuit duration and no-progress
bounds; an ambush uses its site-arrival forecast. The original 21/120 Hz ambush
scenario passes without changing its window or configuration.

This belongs to the ordinary Rust AI implementation, not `java_bug_fixes`:
our modular AI is not a direct port of Java's control routine. The simulation
fingerprint/protocol change prevents older AI decision code joining the same
race accidentally.

## Incorrect fixture or measurement contracts

No physics coefficients or tolerances were changed to clear these failures.
The original states, rate ranges and replay assertions remain covered.

| Original failure | Reduced finding and replacement |
| --- | --- |
| Repeated behavior memory | Rebuilding its race discarded the intended 30 Hz rate and selected 120 Hz. Its 24 ticks became 0.2 seconds, shorter than its configured combat commitments. The fixture now carries its original rate. |
| Landing speed retention | The scalar driving setting was 205 while passive forward wheel velocity remained 240. Recovery inputs and later reconciliation can change that setting independently of current momentum. The test now measures horizontal passive motion, retaining the same 95% minimum, upright requirement and exact replay. |
| Equal rotation despite different initial overlap | Initial repair is explicitly an input to the retained compression curve. The replacement computes the expected angle from actual f32 probe geometry and reference-unit shortening, while independently requiring identical normal restitution for the two depths. Near-rest acos magnifies coordinate roundoff, so the independent calculation includes the actual free-edge baseline. |
| Side contact turns toward a mass-offset torque | The chosen Java-style controller measures pair compression, not rigid-body torque. A common anchor translation cancels from the pair edge. The replacement checks the closed-form compression response, equality between common offsets, and zero uncommanded free-flight turn. |
| A separating corner's depth never increases | Its initial channels were negative, but gravity had already made the two front channels positive at the contact decision. One front probe was also inside the five-cm speculative margin, which moves it downward to the plane. The saved state now checks actual arrival, reflection, projection and preservation of the corrected centroid, plus exact replay. |
| Every side receives an impact within half a second | Restitution and replay do not require the opposite side to hit during the same bounce or window. Their assertions remain; the fixture must witness a real impact, rather than every side impacting. |
| Floor impulses inferred from rigid reach, plus complete airborne release | Temporary probes deliberately deform before the body is reconstructed. The new check validates each probe's real eligibility, exact projection and restitution across the same angle/speed/rate cases, with replay on impulse ticks. A separate banked-drop test requires outward momentum and physical centroid rise. |

The banked drop does rise while retaining some contact. Its old requirement
that every contact flag clear within 0.6 seconds conflated a staggered rebound
with a missing rebound. The existing delayed-bounce report retains its contact,
velocity, grip and physical/visual clearance observations; no height target or
extra impulse was added.

## Broader sweeps remain open

The simulation unit suite now reports **307 passes, zero failures and 63 ignored
reports** with `legacy-oracle`. Four Java-reference integration tests, five AI
integration tests, seven rollback/replay tests and strict workspace Clippy pass.
That is not a claim that all content-level physics qualification is complete.

One further content test had two stale assumptions: it expected endpoint
velocity times duration instead of the declared constant-acceleration travel,
and required an outgoing probe never to count as contact even while repairing
actual overlap. It now distinguishes overlap repair from speculative-skin
release and uses `v_end*h - g*h*h/2`. Its original outward-velocity and physical
centroid-motion checks remain, and it passes.

The landing sweep used to stop at the first penetration alarm. It now retains
that failure but continues checking the trajectory for actual motion glitches.
No penetration allowance was changed. The rerun reports:

- Ordinary path: 226 motion alarms now visible after earlier overlap, 304
  incomplete drop fixtures, and 2,979 penetration-first cases.
- Experimental/default path: all 5,208 neutral trajectories complete the motion
  checks without a gross-motion alarm; 4,166 still fail the strict individual
  rigid-corner penetration expectation.
- Content test totals: `landing_sweep` has seven passes, six failures and two
  ignored reports; `landing_matrix` has seven passes, one failure and two ignored
  reports.

Those cases remain active. The next component review should distinguish
projected temporary-point constraints from reconstructed rigid-corner reach,
then examine finite raised-support geometry and complete-bounce termination.
The ordinary-path inversion alarms also retain their first failing tick for
review of the less adapted controller. A corner penetration or incomplete
bounce episode alone is not proof that a new force or rotation cap is needed.

## Reproduce the smaller checks

```sh
cargo test -p nfm-sim --lib a_nearby_passing
cargo test -p nfm-sim --lib route_ambush_approaches
cargo test -p nfm-sim --features legacy-oracle --lib repeated_behaviors_keep
cargo test -p nfm-sim --lib initial_overlap_contributes
cargo test -p nfm-sim --lib side_contact_uses_pair
cargo test -p nfm-sim --lib gravity_reentry_and_speculative
cargo test -p nfm-sim --lib floor_impulses_follow_actual
cargo test -p nfm-sim --lib a_banked_drop_has_outward
cargo test -p nfm-content --test landing_sweep outgoing_rebounds
```

## Follow-up: finite support and incomplete rebound episodes

This pass changes **tests and diagnostics only**, with no runtime behavior,
physics coefficients, gross-motion thresholds or flag-policy changes. No new
tests are ignored.

The finite raised patch was reduced to one movement pass at its first impact.
Across seven configured rates, all four experimental/Java-bug-fix combinations,
and the source step, only the two probes inside the patch are projected to its
height and receive restitution. The outside pair keeps its incoming velocity
and free position. Horizontal coordinates remain unchanged and full contact is
not asserted. Restitution is checked independently from the pre-contact pose.

A new `FinitePatchRunner` executes the pinned, unmodified Java movement code
for six updates. Its checked-in fixture includes physical pose, position,
vertical wheel channels, rebuilt heights and contact flags. The Rust source path
matches it. At the first source impact, the temporary pair projects to -250 cm,
but the rebuilt pair is at **-246.76212 cm**. This is already source behavior:
rebuilding a rigid rectangle discards the temporary deformation. The test's
requirement that those rigid corners stay at or above the projected surface was
not a constraint the solver promises. The content test now checks the independent
corrected-centroid equation, while retaining the outside-pair geometry, opposite
velocity signs and partial-contact checks. The smaller phase test checks exact
projection and absence of out-of-bounds impulses directly.

Two rebound failures had a similar measurement problem. In the 240 Hz, -30-degree
side drop, the rigid wheel centroid rises on 85 observed ticks in the original
one-second window. There are 88 ticks with outward mean vertical momentum, but
complete release is not observed. The test now requires physical centroid rise
and outward mean momentum **on the same tick**, retains first-impact tilt and
partial-contact checks, and reports full release separately. It passes at every
original rate, with no added impulse. This proves ascent, not matching Java's
bounce amplitude or proof that the full contact history is correct.

The combined pitch/roll test is intended to reject multiple uncommanded turns.
It previously failed before evaluating that bound if the first complete airborne
cycle had not finished in three seconds. It now requires a finite state and an
actual impact, and evaluates the original 360-degree travel bound through first
return or the full observation window. A continuing contact episode is not by
itself excessive rotation. The separate abrupt-flip test remains unchanged.

Current results:

- Simulation units: **309 passed, zero failed, 63 ignored reports**.
- Content `landing_matrix`: **8 passed, zero failed, 2 ignored reports**.
- Content `landing_sweep`: **9 passed, 4 failed, 2 ignored reports**.
- Full pinned Java fixture regeneration/verification passes, including the new
  raised patch. Same-rate replay tests in the landing target remain passing.

The four remaining failing tests are the two broad ordinary/experimental sweeps
and their two saved floor-clearance cases. They still report rigid-corner
penetration; the ordinary sweep also exposes actual motion alarms. Their
thresholds have not been relaxed. Next, reduce the all-four-probe projection
case (for example 20 Hz, roll -30, descent 100) and distinguish inherent
reconstruction residual from errors in the extended angular response. This
review does **not** establish that all penetrations or ordinary-path flips are
acceptable Java behavior.

```sh
cargo test -p nfm-sim --lib finite_raised_patch
cargo test -p nfm-content --test landing_sweep experimental_partial_raised_support
cargo test -p nfm-content --test landing_sweep experimental_side_landing_retains
cargo test -p nfm-content --test landing_matrix a_neutral_slanted
cargo run -p nfm-tools -- oracle reference/multiplayer-java
```

## Follow-up: floor reconstruction isolated

The [floor trace and decomposition](contact-reconstruction.md#saved-floor-failures-source-and-high-rate-decomposition)
now reproduces both all-four and staggered probe projection in the independently
executed Java solver. Four additional active component checks verify source
phases, retained tilt, reconstruction residuals, and absence of a second impulse
on separating re-entry. The saved 60 Hz fixture's approximately 2.96 cm overlap
is explained by relative travel, projection and rotation, with no unexplained
centroid movement. No runtime physics was changed and none of the remaining
sweep thresholds was relaxed. The two broad sweeps and two saved floor-clearance
tests still fail; the ordinary motion alarms remain a separate open issue.

## Follow-up: repaired a demonstrated Java contact-direction bug (v75)

The [direction investigation](contact-reentry.md#source-direction-bug-and-independent-flag-v75)
reduces the first ordinary abrupt-flip alarm to one contact pass, reproduces its
wrong-way turn in Java, and repairs direction under `java_bug_fixes`. It preserves
source candidate strength and all impulse/projection arithmetic. The existing
experimental direction policy now follows that same bug-fix flag independently
of its time extension. The exact source path remains unchanged.

All 318 simulation unit checks pass, with 63 ignored observation reports. The
ordinary neutral sweep's 226 motion alarms drop to zero; the saved ordinary
slow side-landing also passes. `landing_sweep` now has 10 passes and 3 active
failures, while `landing_matrix` retains 8 passes and no failures (each target
has 2 ignored reports). The remaining failures cover clearance and incomplete
ordinary drop fixtures. Source/AI integration, exact rollback/replay, protocol
and strict workspace Clippy pass. No motion or clearance thresholds changed.

## Follow-up: removed source-origin drift from the corrected path (v76)

The [missing-contact investigation](contact-reconstruction.md#missing-ground-contact-source-origin-drift-v76)
shows Java's approximate origin inverse moving a tilted car upward and sideways
despite downward-only velocity and an unchanged pose. A frozen Java free-fall
fixture and local derived error equations reproduce that source defect.
The existing exact inverse now follows `java_bug_fixes` on both clocks, preserving
all gravity/contact arithmetic and the strict uncorrected source path.

All 304 incomplete ordinary drops now reach support. Both 5,208-case sweeps
retain zero gross-motion alarms; the remaining three content failures concern
clearance. No threshold or test window changed. The archived probe-intervention
test explicitly enables its required inverse rather than relying on the clock
flag. The source drift test explicitly disables fixes. All 322 simulation units
pass, with 63 ignored reports; Java/source, rollback and broader validation are
recorded in the reconstruction follow-up.

## Follow-up: separate clearance observations from actual contracts

The [current test contract](physics-test-contracts.md#clearance-observations-versus-solver-contracts)
replaces the three unsupported rigid-corner clearance assertions with hard
contact-timing/motion checks and explicit overlap observations. It retains all
10,416 two-second cases and the same motion limits. The former 0.1 cm cutoff
still classifies observations; peak depth and sampled duration remain reported.
The actual probe-response helper now also checks centroid/velocity preservation,
and 84 additional mirrored, overturned and steep cases exercise both clocks.
Strict Java fixtures and replay checks remain. No runtime physics changed.

The landing targets pass (13 sweep checks, 8 matrix checks, two existing ignored
reports each), and all 323 simulation units pass with 63 existing ignored reports.
The broader physics run exposed an active stage-26 Nimi touchdown motion alarm
and an AI finisher failure; these are retained for investigation rather than
masked by changing thresholds. The stale source-recording hash fixture was
refreshed only after a byte-level encoding audit recovered every old hash; no
source-physics or compatibility hashing change was made.

## Follow-up: experimental model following at touchdown (v77)

The [saved Nimi touchdown](contact-reentry.md#timed-body-following-at-touchdown-v77)
revealed physical compression followed by a source near-flat snap which also
reset the visible body before its timed follower ran. Existing road rocking
then pushed the visible jump over the unchanged 90-degree alarm. Java reproduces
the direct visual reset; this is not classified as a Java bug repair.

The experimental path now lets its existing elapsed-time operator own the
visible response, including at rest, while keeping physical stabilization and
impulses unchanged. Ordinary/source behavior remains intact. There are 24 new
strict Java visual-reset cases, 384 follower combinations, stationary convergence
checks, a complete stage trace and exact saved-touchdown replay.

All 328 simulation units, the authored-track continuity sweep, Java fixtures,
rollback and Clippy pass. The full physics check retains only the active
stage-26 AI finisher failure at 120 Hz. No motion threshold, angle cap, bounce
strength or AI timeout was changed.

## Follow-up: stage-26 detour capture tolerance (v78)

The remaining `expanded_driver_finishes_stage_26` failure was an AI navigation
loop, not a physics discontinuity. At 120 Hz the basic driver reached checkpoint
5, then repeatedly braked and reversed at the fenced `cramp35` entrance near
`[-42700, 23000]`. The visibility graph selected corners at x=-42704/-42696:
its preferred 245 cm clearance left only a 10 cm opening between the two
front walls. The controller, however, captured a waypoint within a 65 cm body
radius or one movement step. It could discard the corner before clearing it,
then repeatedly select that same corner again.

The path search now reserves the controller's existing capture distance on top
of its preferred clearance. Both use the same derived radius/travel operator.
This changes only AI routing: no physics flag, source contact rule, collision
margin, car capability, preset, or race timeout changed. The local graph remains
bounded to eight blockers; it is not a full-track navigation guarantee.

A two-wall component test reproduces the unsafe point-sized route and covers
both body-radius and movement-step capture. A short closed-loop fixture loads
the original ramp model, reproduces the old 120 Hz trap without race warmup,
and checks both approach offsets, basic/advanced drivers, six rates (20, 21, 59,
120, 144, 240 Hz), and exact save/replay. The original full-race 30/120 Hz
finisher contract remains unchanged. Model v78 / protocol 125 prevents peers
with different AI decisions from sharing a deterministic race.

The full simulation/content check passes, including all 330 simulation unit
checks (63 existing ignored reports), the original full-race finisher,
continuity, Java fixtures and rollback. Strict workspace Clippy and the four
protocol tests also pass. No acceptance threshold or timeout changed.
