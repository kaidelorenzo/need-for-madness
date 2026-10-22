# Physics port audit

Review against multiplayer Java commit
[`f0874f9`](https://github.com/catb0t/need-for-madness-source/tree/f0874f99c6630085da1d57a51874f68a712a8908),
2026-10-19. The [2026-10-21 follow-up](physics-ai-review.md) records current
measurements and corrects stale completion status. This inventory covers the solver and the content/race boundaries
that can change its inputs. It is a source review with focused executable
comparisons, **not a qualification that every physics glitch is resolved**.

The main remaining risks are combined-angle landings, ramp takeoff at different
rates, the added rough-road model, and configured-step wall response. These are
identified below rather than treated as necessary timestep conversions. The follow-up
[contact review](physics-contacts.md) documents the rough-road and wall changes,
new comparisons, and the still-failing rough-road rate qualification.

## Corrections made during this review

| Difference found | Correction and evidence |
| --- | --- |
| Wheel-velocity alignment ran only during contact. Java runs it unconditionally. | Restored free-flight alignment. Unequal wheel velocities after a jump/collision can rotate a car even without input. New isolated Java pitch/roll cases and complete drop traces cover this. |
| Compression angles retained fractional `acos` results, including before choosing the stronger wheel pair. | Restored Java's integer candidate angles **before** magnitude comparison at every rate. Protocol 50 time-scales the selected angular command in both branches after original pair selection. The accumulated angle remains continuous; see [ramp-entry investigation](ramp-entry.md). |
| `Mad.drive`'s `cn == 8` minimum grip of 5 was absent. | Added validated `CarSpec.minimum_grip`: 5 for built-in slot 8, 1 for other built-ins/custom cars. It participates in content agreement. An extracted Java drive case checks the actual wheel velocities. |
| Elevated horizontal trackers omitted landing-dust random consumption. | Restored the draw at the original point before restitution. A Java case compares all wheel velocities and the next RNG sample. |
| A held ground handbrake automatically rearmed trick control in flight. Java's `pushed` latch requires release. | Restored the original branch and latch. Both a Java fixture and a configured-rate release/repress test cover it. This removes a convenience change rather than a timestep conversion. |
| Separating wheels were released from the five-unit skin on all configured horizontal contacts. | Restored unconditional acquisition on ordinary ground and ordinary horizontal trackers. The exception is now confined to rough-road contact, where its justification remains provisional. |
| Extra rigid-wheel support projection also affected ordinary flat landings. | Confined it to actual contact with the added rough-road mesh. Removing it reduced the combined-angle rebound discrepancy but did not eliminate it. |
| The supposed source-reference path retained continuous target velocities, pose and derived angles. Most fixture tests stopped after frame zero. | Restored Java narrowing at the mapped reference call sites through `MotionStep::source_integer`; movement tests now check complete traces. Configured execution still retains most fractions and is audited separately. |
| The reference convenience entry point discarded elapsed counter state every call. | Seed its adapter from existing Java integer contact/skid/destruction counters. Preserve `cntouch == 10` when stabilization occurs. A Java boundary case checks this. |
| Adapted event probabilities counted decimal doubles rather than the float tenths returned by Java. | Count promoted binary32 bins: `0.8_f32 > 0.8_f64` and `0.6_f32 > 0.6_f64`. Their source probabilities are 0.2 and 0.4, respectively. Added boundary tests. |
| Large collision-radius sums could panic/overflow differently from Java. | Use explicit wrapping multiplication/addition in the broadphase, as Java does. Normal bundled-car behavior is unchanged. |
| Collision distance comparisons omitted `Mad.rpy`'s float-to-integer narrowing. | Restore narrowing before both envelope comparisons, including saturation for large distances. Five independent Java boundary cases check fractional, large and NaN results. |

`stunts.rs` now contains the original post-repair stunt/power/recovery phase;
`movement.rs` retains its drive order. This is an extraction, not a new physics
framework. Java variable names and wheel order remain inside the solver.
Network protocol 26 rejects older solver builds; content fingerprint v11
includes the new handling field. Saved Rust replay hashes are refreshed
separately from Java fixtures.

## Comparison map

All Java links below use the same pinned revision.

| Rust boundary | Java reference | Review scope |
| --- | --- | --- |
| `legacy_physics/movement.rs` | [Mad.drive, L255–1512](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L255) | Inversion flags, contact/control latches, acceleration, steering, wheel construction, grip, roughness, ground/trackers, torque, reconstruction and destruction delay. |
| `legacy_physics/chassis.rs` | [Mad.drive, L1274–1445](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274) | Candidate compression angles, signs/selection, wheel reconstruction; additional fitting and drift integration are marked below. |
| `legacy_physics/stunts.rs` | [Mad.drive, L1703–1849](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1703) | Stunt travel/rewards, ground waiting, capsized recovery, reserve and power decay. |
| `legacy_physics/collision.rs` | [Mad.colide](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L2217) | Directed dominance/caught state, envelopes, wheel pair order, push/lift, damage and effect draws. |
| `legacy_physics/damage.rs` | [Mad.regy/regx/regz](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1887) | Force thresholds/multipliers, affected vertices, orientation classification, alternating squash and hit totals. |
| `legacy_physics/random.rs`, `trig.rs` | [Medium.random and tables](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L219) | Digit cycling, Java LCG replacement, probability adaptation, integer tables and fractional interpolation. |
| `car_stats.rs`, `custom_car.rs` | [CarDefine](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/CarDefine.java) | All 16 built-in records and custom conversion, including source integer divisions and roof selection. |
| `model.rs`, `stage.rs`, `pile.rs` | [ContO](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java), [Wheels](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Wheels.java), [Trackers](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Trackers.java) | Handling geometry, transforms, collision volumes, ground offsets, pile generation, stage boundaries and added rough-road triangles. |
| `race.rs`, `rules.rs`, `legacy_physics/mod.rs` | [GameSparker race loop](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L935), Mad checkpoint/repair blocks | Pair traversal, car order, progress/repair/stunt boundaries and deterministic resets. |

## Time conversions: generally justified

One authored update is `53/1100` seconds. `Step.scale` is elapsed simulation
time in those units, independent of rendering. These conversions preserve the
intended kind of operation; they do not make the nonlinear discrete solver
invariant to timestep.

| Operation | Difference from Java | Judgment |
| --- | --- | --- |
| Acceleration, braking, coasting, wheel grip | Multiply bounded velocity increments by elapsed time; retain input/gear branch order and immediate target clamps. | Appropriate as velocity-rate conversions. Position is advanced before grip in Java; the coupled displacement/force timing remains under review. Gear crossings and clamp/input transitions are still sampled on ticks. |
| Gravity and translation | Integrate `scy += 7; y += scy` as `dv = 7 dt`, `dy = average(v_before,v_after) dt + 3.5 dt`. | Exact for the isolated authored gravity recurrence, not ordinary SI gravity. This does not qualify its composition with grip/contact velocity replacements. Source execution uses the original arithmetic directly. |
| Air-control growth and rotation | Growth scales with time. Increment-then-rotate integration retains the source half-step offset; initial engagement remains immediate. Air-control translation scales with time. | Appropriate. Threshold crossings and changing roll inside a tick remain numerical approximations. The source's unusual `dcomp` decay condition checks `ucomp`; it is retained. |
| Steering, airborne heading and wheel-imbalance yaw | Scale authored angular increments; accumulate fractional angles. | Appropriate for increments. Fractional derived steering formulas need separate qualification below. |
| Skid speed loss | Replace `speed -= speed/100` with retention `0.99^dt`. | Appropriate proportional decay; retain source subtraction/order in reference execution. |
| Heading-dependent grip | Divide adjacent heading displacement by elapsed time before computing grip loss. | Appropriate: faster sampling should not eliminate grip loss during the same turn. |
| Partial-contact traction (protocol 44) | Configured horizontal grip uses any-wheel support; vertical grip, rough bursts and speed reconciliation retain full-support eligibility. Heading samples advance on every motion update, including flight. | Explicit arcade-controller adaptation: partial contact can steer and drive without applying extra vertical settling to departing wheels. No grace period, trajectory multiplier or surface-specific eligibility rule. See [traction and settling](physics-traction.md). |
| Contact/skid, stunt landing/surfing, capsized and destruction counters | Store elapsed authored units and expose legacy integer fields. Skid counter operations remain inside the four-wheel loop, as in Java. | Appropriate time semantics. Discrete transitions can differ by a sampling tick. Source boundary cases now check contact, reward, recovery and reserve behavior. Protocol 52 fixes upright reset of a fractional capsized clock whose integer mirror has truncated to zero; separate short episodes cannot share that remainder. |
| Power loss | Configured execution solves `dp/dt = -p^3/powerloss`; source execution retains the Euler decrement. | Reasonable, but an explicit approximation of Java's discrete decay, not exact recurrence equivalence. |
| Full-power reserve | Decrement its integer authored duration with a fractional elapsed remainder. | Appropriate. The original rule only consumes reserve while its driving/power branch is active. |
| Tilt, pose following and surface rocking | Scale per-update changes by time; body angles remain continuous. | Partly justified. These body angles also affect car collisions and deformation, so they cannot be dismissed as purely visual. See numerical risks below. |
| Probabilistic dust/skid pulses | Use `1 - (1-p)^dt` with the actual float bins and a finer deterministic sample. | Appropriate rate conversion, assuming independent events. The original digit stream is correlated, so identical event histories across rates are not promised. |

## Discrete rules retained

These run every tick and are **not forces to multiply by time**:

- Inversion/capsized classification, input latches, loop transitions, support
  flags and their original branch ordering.
- Velocity-spread clamps around the integer mean, grip target selection and
  the partial-support `skid = 2` trigger. Losing full support still arms speed
  reconciliation even if other wheels remain supported.
- Ground restitution, force/damage thresholds, slope-local projection and its
  angle-dependent softness, tracker bounds and tracker/wheel handling order.
- Compression candidate narrowing, maximum-magnitude selection, minimum
  one-degree response and rotation signs. Protocol 50 scales the selected angular
  command in both branches by elapsed time; source-step arithmetic is unchanged.
- Four-wheel flat-contact angle snapping near 0/180 degrees.
- Pair collision detection, push/reverse-push caps, lift/reverse lift, directed
  dominance/caught state, and deformation. Repeated overlap still invokes the
  response; it is not restricted to first contact.
- Damage accumulation, vertex truncation and alternating roof squash. Generated
  Bevy wheel polygons are outside the damage mesh, corresponding to Java's
  exclusion of generated `wz != 0` polygons.

The Java attacking-car capsized flag is deliberately used for **both** cars'
collision sample heights. This looks suspicious but matches the source and the
mixed-car fixture. Likewise custom air-control integer multiplication, pile
integer division, and reverse/control ordering retain their source quirks.

## Remaining deviations and judgments

“Provisional” means the code currently differs, but this review does not establish
that the change is required or sufficiently faithful.

| Difference still present | Assessment and required evidence |
| --- | --- |
| Continuous chassis coordinates, physical/display angles, heading and target wheel velocities replace repeated Java narrowing. | **Partly justified.** Accumulated pose must retain small updates at high rates. Removing narrowing from every *derived* target/steering denominator is not automatically necessary. Keep the genuine integer reference path; compare individual derived quantities before deciding which further source casts to restore. |
| Fractional trigonometry interpolates between original table entries. | **Justified** for continuous angles; integer entries now compare bit-for-bit against Java. Fractional interpolation itself is new behavior. |
| Chassis angular response is time-scaled after source candidate calculation and pair selection. | **Protocol 50.** Replaces the protocol-33 unscaled compression baseline after reproducing ordinary ramp overturns at high rates. Compression requests an angular step, not an exact geometric projection; see [evidence and remaining cases](ramp-entry.md). |
| Geometric ramp/wall orientation fitting formerly replaced Java compression alignment. | **Removed in protocol 29.** All contact types now use the original candidate calculation, narrowing, pair selection and signs. **Protocol 50:** the selected angular command scales with elapsed authored time in both branches. No geometric fitting is reintroduced; exact cross-rate trajectories are not required. |
| Configured reconstruction time-scales the off-center anchor offset using the average of the previous/current orientations. | **Simplified in protocol 31; endpoint corrected in protocol 32.** The ending sample now includes contact alignment and ground snapping. Removed angular quadrature, inversion-boundary subdivision, and endpoint compensation. Original projection, inversion decisions and source reconstruction remain unchanged. Gameplay checks cover pitched flight, flips, angled landings, half-pipe climbing and AI completion; whole-race equivalence is not claimed. |
| Added rough-road support triangles, selected from every polygon with nonzero projected area on skid-3/4 zero-height-tracker models. | **Not a direct port; unqualified.** Java used impulses over its base plane. This can add a second source of bumps; polygon selection is not limited to authored top/road faces. Compare original rough-road traces before keeping both mechanisms or adding more geometry. |
| Unilateral partial-contact support projection for that added mesh. | **Provisional.** It prevents intersection with the new geometry. It now runs only when that mesh actually supports a wheel, not on unrelated ordinary ground. |
| Configured rough-road contacts release separating wheels within the skin. | **Provisional.** It allows adapted upward kicks to escape at high rates. Ordinary ground/trackers use Java acquisition again. Reassess alongside the rough-road impulse model rather than changing all horizontal contact rules. |
| Rough-road direct assignments run as whole bursts on an elapsed-time cooldown. | **Cadence justified; complete ride unqualified.** Replaces impulse relaxation and per-tick sampling with original-strength assignments at authored event frequency. Six full Java traces cover the source path; free-driving height and speed still differ strongly across rates. See the [contact review](physics-contacts.md). |
| Configured wall impacts reflect every inward normal wheel velocity at first contact; only this tick's actual drive contribution can become resting contact. | **Partly qualified.** Removed the arbitrary speed cutoff. Incoming momentum independent of drive causes damage even at low speed. 84 Java branch cases and equal-time damage/escape tests cover the stated scope. Whole-chassis response remains a model difference; arbitrary corners/grazing remain unqualified. See the [contact review](physics-contacts.md). |
| Continuous pose following/tilt and random surface rocking replace Java's integer display angles. | **Partly justified.** Those angles feed pair collision sampling and damage direction. Rocking's mean/variance and collision consequences have not been matched across rates. Small-error bounds on a display camera do not qualify this. |
| Stunt travel integrates current unprojected control rates times elapsed time, whereas physical air rotation uses the growth half-step correction. | **Provisional.** Source narrowing and reward timing are independently tested. Configured reward totals may still drift with rate during changing controls; add cross-rate reward-boundary scenarios before claiming full stunt equivalence. |
| Global unseeded `Math.random` becomes a seeded Java LCG; presentation cannot consume the physics stream. | **Required** for deterministic rollback. Physics-side dust/spark decision draws are retained, but arbitrary original rendering/recording draws and painter-driven geometry changes are excluded. This is a seeded headless reference, not an unmodified graphical Java replay. |
| Every car applies local damage regardless of original network ownership; per-car wall-contact history is consumed/reset in the post-motion phase. | **Required** for input-only deterministic simulation. The old local/remote damage gate and local-player-only `Control.wall` clearing belong to state replication/controller ownership. No local-player identity may change the shared solver. |
| Exact equal-momentum/equal-mass collision dominance uses lower stable player ID. | **Intentional rule fix**, not required by determinism alone. Java lets neither car resolve the pair; the port chooses one. Existing tests cover the new rule separately. |
| Multiplayer pair envelope/multiplier are always used, including offline play. | **Appropriate** for a multiplayer-edition reference: 28,000 and 1.27 rather than the original offline branch's 7,000 and 1.0. Offline mode does not select different handling. |
| All trackers are scanned in source insertion order instead of `Trackers.sect`. Graphics-detail/decor filtering is omitted. | **Mostly justified** to remove graphics-dependent physics, but not formally equivalent: source sectors select by center distance and append boundary trackers, so giant/off-sector or unusually interleaved custom volumes can differ. Compare candidate lists if a particular stage contact differs. |
| Modern RAD validation, no generated wheel damage mesh, no painter embossing/destruction deformation. | **Appropriate boundary** for malformed content and rendering independence, with a fidelity cost. Loaded body geometry, anchor scales, stats, placement and pile collision conversions have Java fixtures; this is not an exhaustive custom-content parser equivalence claim. Degenerate pile division is guarded instead of throwing Java's arithmetic exception. |
| Pair collisions run before movement, both directed pairs in stable player order. | **Retained ordering.** GameSparker loops all pairs before driving cars. Splitting progress/repair/stunts into ECS phases does not interleave another pair pass. Repair animation timing itself differs as below. |
| Repairs trigger immediately once per entry; damage reset no longer waits for visible painter animation frames 7/8. | **Intentional, justified** for headless/rollback ownership. Original envelopes/reset fields are retained; power and velocity are not replenished. Timing is a gameplay change. |
| More than seven starts; modern progress/results/restarts; finished races continue physics with neutral controls. | **Intentional application rules**, not the vehicle solver. Original seven starts are retained and extended. Same-tick result ties use rollback RNG coin flips, separately from pair-dominance tie breaking. |
| NaN heading guard/clamped inverse trig, pinned `libm`, explicit integer wrapping and canonical world conversion. | **Justified** numeric/determinism boundaries. The zero-motion heading corresponds to Java narrowing NaN to zero. Cross-platform bit identity still needs execution on each target. World conversion never feeds back into solver coordinates. |

## Measured unresolved cases

- At a configured scale of `0.999999` versus the real source step, the
  40-degree roll / 20-degree pitch drop has peak upward mean wheel velocity
  about **56.12 versus 65.26** authored units and rises **110 versus 151 cm**
  after first contact. It settles, but is **not parity**. The extra ordinary
  ground projection previously reduced its rise further, to about 96 cm.
  The 150/20 case rises about 229 versus 228 cm. These cases are recorded
  explicitly in `combined_ground_response_exposes_remaining_java_difference`,
  not hidden under a general widened “near Java” tolerance.
- Six tested single-axis/upright/inverted drops near source cadence stay
  within 0.1 upward-velocity units and 5 cm of Java rebound. Those bounds do
  not apply to every combined rotation, car or configured rate.
- After removing geometric ramp/wall fitting, stage 26's independent full-speed
  approach produces about **5.9% more approach-to-landing travel at 120 Hz than
  at 20 Hz**. Configured 20 Hz is itself adapted; it is not a source oracle.
  The exact source-step path also observes a support-reacquisition reset on
  this ramp. See the [ramp investigation](ramp-speed.md) before changing the
  reset or qualifying a new timestep model.
- Restoring the same stage-26 launch at every rate isolates flight. Pitch at
  one second remains within 0.5 degrees and sampled landing time within one
  20-Hz tick. The range check allows 1% plus that coarse tick's forward travel;
  an earlier strict 1% claim did not account for first-contact sampling.

## Evidence and its limits

`cargo run --locked -p nfm-tools -- oracle` extracts actual methods from the
clean pinned checkout, compiles them, and compares output without rewriting
fixtures. Java's movement and stunt bookkeeping are separate harness entry
points, so movement fixtures continue to isolate damage/stunts as documented.

The Rust reference tests now consume **4,560 movement frames**: all 240 frames
of flat driving, ramp, wall, air controls and rear landing, plus eight angled
drops and six rough-road traces. Pose/physical-angle values must agree within
0.001 source units, scalar speed bits and contact flags must match. This replaces the former frame-zero
checks and broad movement tolerances. Six isolated branch cases also compare
wheel velocity bits and the next random sample. Ten extracted Java stunt cases
check power bits, rewards/reset boundaries, reserve, capsized recovery and surf
bookkeeping. Existing acceleration, RNG, damage, collision, custom handling,
model, placement, pile and rule fixtures remain independent Java checks.

These tests do not compare every internal field through a complete race.
Configured-rate tests exercise elapsed-time behavior and full rollback state
separately. A regenerated Rust replay checksum proves repeatability of the
reviewed change, **not agreement with Java**. Linux results do not establish
Windows/macOS/CPU-architecture determinism. The same Rust simulation/reference
suite should be run on each target; no graphical client or network mocking is
needed for these solver comparisons.
