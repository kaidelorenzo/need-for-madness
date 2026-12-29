# Physics option ownership

`experimental_scaling`, `java_bug_fixes`, `scheduled_roughness`, and
`contact_history` default to true. Race agreement is v116 and wire protocol 150.
The server or P2P room host owns these settings; clients receive them with race
content. No compatibility is retained for the retired `wheel_rotation` option.

`[race] contact_history = true` enables bounded collision-trajectory memory.
Each fine step retains `max(0, 1-h)` of the previous centered probe residual,
where `h` is elapsed authored updates. This is an intentional model choice;
it does not add negative-compression rotation or change restitution.
Set `contact_history = false` for fresh probes. The source oracle always uses
fresh probes. See [contact history](contact-history.md) for constants, state,
lifecycle, qualification and limitations.

## Car separation

With `[race] java_bug_fixes = true`, the simulation checks the net horizontal
response after the original wheel transfers. It limits inward acceleration
and protects a small region around each car when those transfers fail to
separate them. This includes equal wheel momentum and cases where power
gives the slower car dominance. The correction changes wheel velocities
without moving the cars directly, adding damage or spending impact load.
See [car separation](separating-car-contact.md) for the rule and its limits.

## Repeated car impacts

With `[race] experimental_scaling = true` (the default), repeated shoves
during one proximity encounter do progressively less damage. The first
directed pass keeps full strength across every wheel. Each later pass
scales deformation above the original threshold by `0.95^load`. The load
sums absolute horizontal velocity changes applied to both cars at each
wheel pair, divided by 600 (two capped changes). The dominant car stores
one value per opponent in rollback state until Java's `caught` flag clears.
A brief gap between wheel contacts preserves the load.

This adjustment leaves the velocity exchange, lift and collision eligibility
unchanged. It applies only to car impacts. Turning off `experimental_scaling`
also disables the other timestep adaptations controlled by that option.

## Rules

- Preserve Java handling unless a demonstrated timestep-dependent problem needs
  adaptation or an intentional gameplay change is explicitly requested. Physical
  plausibility and closer endpoint metrics alone do not authorize replacements.
- Reproducing behavior in Java establishes its origin, not that it is a defect.
  The game keeps the original wheel exchanges on separating contacts.
  The [approach guard](separating-car-contact.md),
  [single-impact](single-impact.md) and [repeated-impact](repeated-impacts.md)
  prototypes are confined to simulation unit tests.

- Speculative handling alternatives belong in temporary experiments or explicit
  demo builds, not permanent selectable race features.
- The base port follows Java's source structure, with deterministic math,
  fractional live coordinates and obvious elapsed-time conversions. A porting
  mistake is corrected directly: the source behavior is the baseline.
- `experimental_scaling` contains additional timestep adaptations: numerical
  clock conversions and discrete-operator changes justified by subdivision.
  The contact capture adaptation has a component reproduction, explicit native
  behavior differences and unchanged source comparison path. This does not
  authorize unrelated handling replacements merely to improve a trajectory.
- `java_bug_fixes` repairs independently reproduced source defects. An operation
  can need adaptation at small timesteps without being a demonstrated Java bug.
  The removed unsupported fitting, grip-budget and weak-turn policies stay removed.
- `contact_history` is the explicitly approved collision-history extension.
  Its state is per car, snapshotted and hashed. It retains the existing free
  angular law; query-history and rigid wall constraints have distinct prior
  geometry. It is independent of experimental scaling and Java bug repairs.
- `scheduled_roughness` selects the existing authored disturbance clock. It
  does not replace source roughness targets or collision rules.

The retained-body contact-model experiment was removed: it did not resolve the
reported delayed bounce, and disagreement between temporary probes and rebuilt
geometry does not itself establish a bug. Its [archived findings](retained-contact-prediction.md)
remain available. A closer trajectory is not sufficient justification for a new
decision rule.

## Audit

| Operation | Owner | Reason / qualification |
| --- | --- | --- |
| Movement, gravity, acceleration, braking, grip, steering/control rates and elapsed timers | Base | Explicit rates and durations; retains the source decisions |
| Fractional state and deterministic arithmetic | Base | Numerical representation; does not authorize different collision rules |
| Vertical constant-acceleration travel | Experimental scaling | Numerical integration using the same endpoint velocity and acceleration |
| Compression squared-shortening clock | Experimental scaling | Converts the existing nonlinear response to authored rate units; retains pair arbitration and equal-channel guard |
| Heading relaxation, grip sample normalization | Experimental scaling | Retention and sampled angular-rate conversion; unsupported gaps retain the source finite heading error |
| Bank additions, random rocking, sustained car-contact lift | Experimental scaling | Repeated increments, noise variance and continuous contact load; conditional collision impulses stay unscaled |
| Per-wheel traction support, contact-turn direction, exact origin inverse, rebuilt-floor clearance | Java bug fixes | Independently reproduced source defects; see the [evidence table](physics-test-contracts.md#independent-evidence-for-the-java-bug-fix-branches) |
| Wall geometry, whole-patch projection, pressure/impact separation and mean rebound | Java bug fixes | `WallMotionRunner` reproduces Java's separating-velocity, radius exception and inward-mean defects. The replacement policy still needs gameplay qualification; source failure evidence does not prove every detail of the replacement |
| Down-release guard and integrated air-control bounds | Java bug fixes | `BehaviorPolicyRunner` reproduces the wrong-component guard, release overshoot and growth overshoot in original Java. Bounds use existing source limits |
| Car separation | Java bug fixes | Apply the [net response correction](separating-car-contact.md) after a directed pass with wheel contact |
| Equal-mass/equal-momentum collision tie-break | Java bug fixes | `BehaviorPolicyRunner` reproduces neither car acquiring dominance. Stable player ID is our explicit repair policy; determinism alone did not require changing Java's already deterministic no-response result |
| Separating car-contact transfers | Source behavior preserved | The native fixture establishes the exchange; the withdrawn approach guard is not part of `java_bug_fixes` |
| Reverse-travel angle roundoff | Java bug fixes | `CarContactEpisodeRunner` reproduces an out-of-range cosine narrowing to a forward heading. Clamp only under this flag; unmodified source comparisons preserve Java’s finite zero result |
| Five-unit horizontal contact skin | Base / experimental adaptation | Source retains original capture. Experimental contact preserves the spatial band but excludes exterior departing probes, so smaller outward steps accumulate. Penetration, resting/approaching capture and impulse magnitude remain unchanged. This is justified by subdivision, not classified as a Java defect |
| Historical whole-car support latch | Base | Original lifetime retained. The qualified per-wheel grip guard prevents unsupported-channel correction without prematurely clearing this latch |
| Full shared-plane orientation fit | Removed | Native evidence establishes rebuild overlap, not a need for an orientation replacement. Keep the focused floor-clearance repair |
| Reject stale flat-contact counts | Java bug fixes | `candidate_stale.csv` shows a later ramp projection produces non-flat points and a 9-degree turn, then the earlier flat count erases that turn. Gating the snap on the final shared plane is a focused repair |
| Weak angular minimum | Base / experimental clock | Original one-degree unequal-channel minimum retained; experimental motion integrates it as a rate. The size-relative replacement is removed |
| Drive-speed handoff | Base | Original immediate synchronization retained. The saved grip budget, lifecycle rules and snapshot field are removed; short-step demand loss remains an extension investigation |
| Body-follow duration | Base time extension | Extend the half-error-plus-two-degrees recurrence in authored time; retain its native-step response and original source fixture path. This does not alter physical compression rotation or add angular inertia |
| Body following at rest | Java bug fixes | `candidate_rest_follow.csv` reproduces a visual angle frozen at 20 degrees while the physical target changes on a supported slope. This supports reviewing the rest guard; it does not justify unrelated pose policies |
| Nearest-turn body following | Java bug fixes | `candidate_wrap_follow.csv` reproduces the long rotation between equivalent 360/0-degree orientations. This is a seeded representation case, not proof that ordinary racing reaches that mismatch |
| Visual reset during physical snapping | Base | Original Java visual reset retained. The follower-preservation replacement is removed |

The [native evidence review](physics-test-contracts.md#native-candidate-review)
records both positive and negative findings. A rate-dependent symptom is not
sufficient evidence of a Java bug. No new substitute rule or compensating
coefficient is introduced by these removals.

The [contact-skin clock investigation](contact-skin-clock.md) isolates a concrete
subdivision failure in the geometric projection. Model v86 addresses that
specific operator under `experimental_scaling`; it adds no third flag, persistent
contact geometry, residual accumulator or tuned bounce coefficient.

## Verification

The Java oracle runs pinned original code and retains the previous fixtures.
`behavior_policy.csv` adds direct source observations of air-control release,
growth overshoot and collision ties. Rust's source path must match them.

Native Java phase fixtures remain unchanged. Tests retain contact projection,
source impulses, actual rate conversions and deterministic replay. Old targets
requiring the removed fitting, minimum-turn replacement or unconditional rebound
escape are no longer baseline contracts. Open gameplay diagnostics are listed in
the current work plan instead of being used to justify replacement mechanics.

```sh
cargo test -p nfm-sim --all-features
cargo run -p nfm-tools -- oracle
```
