# Physics scaling audit

The active engine retains Java's source-shaped movement, impact, contact,
compression/alignment and reconstruction rules. The former Revised solver was
removed after playtesting showed that its reduced restitution suppressed too
much side-landing bounce. Source control through `9040afa` preserves the earlier
implementation and investigations; those qualification results do not describe
the current engine.

See [physics.md](physics.md#experimental-scaling) for the complete operation table,
configuration and source links, and [physics-testing.md](physics-testing.md) for
commands and interpreting failures.

## Established elapsed-time adaptations

- Movement integrates velocity over elapsed time; gravity and acceleration change
  velocity over elapsed time, in the source update order.
- Braking, grip, steering buildup/centering, air-control buildup and angular
  control are rates. Their changes use authored elapsed time.
- Stunt/landing bookkeeping, power drain/reserve, destruction, skid duration,
  capsize waiting and support-duration latches use accumulated authored time.
- A repeated proportional speed decay uses exponential retention over elapsed
  time. The authored update retains the original arithmetic for fixture parity.
- Fractional live pose and interpolated degree tables avoid losing sub-unit
  motion. Source-boundary tests retain Java narrowing and the original tables.

## Unqualified experimental scalings

`[race] experimental_scaling = true` opts into all current uncertain trials.
It defaults off. The flag is included in content agreement, the server's race
defaults and P2P room settings; peers cannot mix configurations in one race.

- Scale only the fixed nearly-rigid orientation fallback as an angular rate;
  retain the geometry-derived compression candidate unchanged.
- Extend body/heading relaxation over elapsed time, and scale repeated bank
  additions. Source full-contact resets still run unchanged.
- Normalize the observed inter-update heading difference for the grip penalty.
- Convert slope penetration feedback using the current step duration.
- Reduce repeated one-sided rough kick amplitudes linearly with elapsed time;
  scale zero-mean random rocking by its square root.
- Scale repeated car-to-car push/lift contributions with elapsed time, including
  the corresponding damage-force inputs. New impacts may consequently weaken;
  this is a hypothesis requiring qualification.

These are not presumed correct merely because they are behind a flag.
Compression can already be timestep-dependent, velocity overwrites differ from
forces, and damage thresholds are nonlinear. The flag is an experimental
boundary, not another replacement solver or a promise of closer endpoints.

## Source rules retained unchanged

Ground's five-centimetre contact skin (scaled only experimentally); full/partial support eligibility; airborne
trick/recovery latches; source wall eligibility and ordered projection; speed
reconciliation on contact; angle-dependent ground/wall restitution; geometric
thresholds; discrete state transitions; source reconstruction; and full-contact
orientation resets remain source-shaped. Restitution is not time-scaled.

The added mesh-support collision path, alternative rigid fit, partial-wheel
traction, partial-contact self-righting and velocity-conditioned overlap repair
were removed. Derived track triangles remain available to AI perception and
asset interpretation, not as an added vehicle contact model.

## Verification and remaining defects

- Java fixture data is unchanged. Those fixtures cover extracted routines at
  the source update boundary, not complete-race or cross-rate parity.
- A 300-update ground-control comparison verifies pure scaling identity at an
  authored step, including physics, body, RNG and timing state. Explicit
  source-bug corrections are tested separately at authored time as well.
- Angled impact checks verify the original tilt-dependent rebound coefficient
  with either flag at 21, 60, 120 and 240 Hz.
- GGRS replays compare every snapshot in both configurations at 21, 120 and
  240 Hz. A separate manifest test checks fingerprint isolation.
- Short actual-simulation landing and authored-track motion sweeps retain
  their alarms. Both flag values are measured; neither is declared glitch-free.

Restoring source rules re-exposes landing discontinuities, contact-skin rebound
absorption, difficult rough-ground recovery and wall escape cases previously
handled by Revised. Those gameplay checks remain visible. Tests specific to
removed replacement mechanics were deleted, including the prohibition on
Java's angle-dependent bounce bonus. Do not treat historical Revised test counts
or trajectories as current acceptance targets.


## Initial qualification after removing Revised

The independent Java boundary fixtures pass unchanged. The new experimental
identity, rebound-coefficient and GGRS replay checks pass. The full physics
command remains intentionally non-green: 25 simulation checks fail, and the
content targets report three landing-sweep, four race/AI-loading and two
continuity failures. These include old AI failures and behaviors re-exposed by
restoring source contact rules; they have not been relabeled as acceptable.

The 10,416-case landing sweep includes 5,208 cases per flag. Its first alarm
per case yields 3,205 penetration alarms with scaling off and 4,068 with scaling
on, plus 304 no-contact fixture alarms in each configuration. These are probe
observations, not counts of established visible glitches. They do **not**
qualify the combined experimental scalings as an improvement. In particular,
scaling the complete compression correction can double-count timestep effects
already present in the point movement. Further analysis should isolate these
rules rather than add correction factors to obtain a preferred endpoint.


## Isolated contact-reach update

The next qualification isolates one impact and its following update, rather
than requiring unrelated race/AI behavior to pass. A flat Tornado Shark impact
leaves every stored wheel velocity pointing upward, yet at 120/240 Hz the
baseline's five-unit contact reach projects the actual body back to its prior
height and reacquires support. A passing reproduction test records that defect.

The experiment now interprets this reach as a per-authored-update allowance:
`5 * dt` on both the base floor and raised horizontal trackers. This is a scaling
hypothesis, not a claim about the original author's intent. Restitution, damage,
projection, and contact eligibility remain unchanged. No velocity-direction
exception or alternative contact solver is added.

Two-update impact tests check actual body movement and support release at 20,
21, 59, 60, 120, 144 and 240 Hz on both kinds of support. A two-second grounded
throttle check retains stable support at all those rates. These local checks,
not whole-race outcomes, qualify this change. Broader failures remain independent
investigations; the earlier aggregate sweep records the pre-change experiment.

```sh
cargo test -p nfm-sim contact_scaling_tests
```


## Isolated compression and fallback update

The initial experiment multiplied the complete source alignment candidate by
`dt`. That mixed a clock-driven constant with a geometric angle. The source's
`acos(axle_length / authored_length)` already consumes the moved/projected point
geometry. Identical compression must produce the same correction independently
of the fallback clock. A 150/200 span produces Java's narrowed 41-degree candidate;
scaling it again at 240 Hz reduced that candidate to about 3.5 degrees.

The experiment now supplies `1 * dt` only to the almost-rigid branch that otherwise
returns one degree every update. The compression branch retains its source
arithmetic, integer narrowing, sign selection and strongest-pair rule. This is
not a new alignment model, a cap or a trajectory fit. Unit function-analysis
checks cover both identical-compression geometry and equal-time fallback
accumulation at 20, 21, 59, 60, 120, 144 and 240 Hz. The existing actual-simulation
free-flight rebound-rate check remains a separate angular observation.

This local correction is retained without requiring complete-race or unrelated
landing/AI regressions to pass. It does not qualify the rest of the source
compression heuristic or all angled landings.


An actual one-tick side-contact regression constructs the same moved wheel
patch at each rate by choosing the incoming velocity for a twenty-centimetre
step. It verifies partial contact, mixed incoming/rebounding wheel velocities,
and a nontrivial compression correction. The experimental correction must match
the baseline geometric correction for that same patch. Reintroducing the old
whole-candidate multiplier fails already at 20 Hz (physical roll 9.245283 instead
of 10 degrees); the corrected implementation passes at all seven rates. This
isolates a dimensional error, not a requirement for matching whole trajectories
or proof that every small angular difference is a gameplay glitch.


Post-change one-second side-drop observations (Tornado Shark, seed zero,
neutral input) are recorded below. Baseline is the source-shaped Rust path at
21 Hz, not an independently executed complete Java drop. These were collected
after choosing the local rules; they are observations, not fitted targets.

| Initial roll | Baseline 21 Hz clearance | Experimental 21 Hz | Experimental 120 Hz |
| --- | ---: | ---: | ---: |
| 20 degrees | 100.30 cm | 100.30 cm | 92.50 cm |
| 45 degrees | 145.65 cm | 145.74 cm | 142.27 cm |
| 60 degrees | 192.41 cm | 192.51 cm | 162.73 cm |
| 90 degrees | 302.18 cm | 302.26 cm | 179.38 cm |

The remaining side-on difference and tumble/rotation behavior still need their
own short investigations. A smaller endpoint difference does not qualify them,
and a regression in another aspect does not veto the isolated fixes above.


## Air-control rate-boundary audit

Additional inspection found a source typo and finite-step boundary errors:

- Down release checks `ucomp > -2` while updating `dcomp`. If Up has already
  settled, Down can stay stuck. If Up is zero, Down can instead decay without
  bound after crossing zero, accelerating pitch with no input.
- Left/Right release and recovery controls subtract a timed increment while
  positive, but do not clamp its final step. A small remaining value can become
  negative and stay there, producing permanent uncommanded rotation.
- Growth tests the upper bound before adding the increment, allowing the final
  value and angular rate to exceed the existing limit by a tick-sized amount.

The experimental path checks Down's own state and clamps already-integrated
changes to the bounds already present in Java: growth from below to 20,
Left/Right/recovery release to zero, and trick pitch release to -2. It adds no
new rate multiplier or tuned bound. Initial car-specific control impulses above
20 are preserved; only growth that starts below the limit is clamped. Java's
small negative pitch-release allowance remains; the claim is bounded release,
not complete elimination of all post-release angular motion.

These changes deliberately fix behavior at low rates and at an authored update,
so they are exceptions to the scaling-only identity property. The baseline
remains source-shaped and Java fixture data is unchanged. A separate authored
step test verifies the intended Down guard difference using actual pitch.

Before the fixes, the short free-flight tests fail already at 20 Hz:
held Up reaches 20.418867; Down remains stuck at 4 after Up has settled;
released Down reaches about -21.17 degrees per authored update after two seconds;
a small released roll input leaves about 1.975 degrees per authored update of
permanent rotation. Tests verify actual car rotation, not only component values.

The corrected scenarios pass at 20–240 Hz, including combined Up+Down and GGRS
rollback of active airborne controls. They are retained independently of broader
ramp, wall, race-completion or recovery results.

## Hardest remaining failures after the air-control audit

The full simulation/content run remains non-green. The following ranking weighs
visible severity and how often a problem occurs, not merely the number of red
test names. Baseline-only tests are identified separately from experimental
results. This run predates the final additional airborne replay test; runtime
physics is the same.

| Priority | Test / configuration | Observed failure |
| --- | --- | --- |
| 1: most abrupt visible failure | `experimental_standard_and_table_ramp_entries_remain_upright_and_clear_the_obstacle`, experimental on | 12/84 approach cases overturn: 2 at 120 Hz, 4 at 144 Hz, 6 at 240 Hz. Worst observed body rotation is 145.39 degrees in one tick on `dramp15` (object 28), 240 Hz, speed 100, approach phase 70. Baseline has 34/84 failing cases. |
| 2: most widespread consistency alarm | `neutral_landings_have_no_motion_or_penetration_alarms` | Experimental: 3,426/5,208 cases first fail support-point penetration, plus 318 no-contact fixture alarms. Baseline: 3,205 penetration and 304 fixture alarms. These are first-alarm observations, not counts of established visible glitches; the 0.1 cm numerical tolerance is unchanged. |
| 3: recovery still breaks down | `slow_inverted_landings_recover_across_rough_contact_phases`, experimental on | The 240 Hz, 180-degree, zero-speed, seed-1 drop never regains half a second of upright support within six seconds. Its largest recovery clock is only 0.08648 authored updates; it ends about 22.85 m above the ground, rather than settling. |
| 4: wall traversal can block a race | `a_resting_car_can_drive_along_a_wall_instead_of_jittering_in_place` and `separating_wheels_do_not_let_the_chassis_drift_through_a_wall`, baseline | At 120 Hz full throttle/steering produces only 9.05 cm of travel along a wall in three seconds, versus a 130 cm car width. The separating-contact test already observes 45.70 cm penetration at 20 Hz. Nimi also fails its full Stretch wall-exit scenario. |

The authored-track continuity sweep reports seven failing baseline scenarios
and four experimental scenarios. Race-completion and AI failures are useful
end-to-end signals, but should not gate isolated control/geometry corrections.
The next strongest local investigation is the table-ramp rotation step, followed
by reconstruction/contact consistency and rough support/recovery. Low-rate
wall failures remain in scope; they are not dismissed as Java behavior.
