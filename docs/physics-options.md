# Physics option ownership

Model v83 keeps numerical tick-rate adaptation separate from intentional changes
to Java's decisions. Both `experimental_scaling` and `java_bug_fixes` still
default to true. The default combination retains the preceding implementation;
other combinations now select the policies described here. The content
fingerprint changes; the wire format does not.

## Rules

- The base port follows Java's source structure, with deterministic math,
  fractional live coordinates and obvious elapsed-time conversions. A porting
  mistake is corrected directly: the source behavior is the baseline.
- `experimental_scaling` contains additional numerical/time interpretations.
  It must not change contact eligibility, control guards, collision constraints,
  stabilization policy or state-transition rules to improve cross-rate results.
- `java_bug_fixes` is the sole owner of intentional source-rule changes. It
  includes candidate repairs as well as independently reproduced Java defects;
  membership alone is not evidence that Java is wrong.
- `scheduled_roughness` selects the existing authored disturbance clock. It
  does not replace source roughness targets or collision rules.

No third category for extension-specific behavior is introduced. A closer
trajectory is not sufficient justification for a new decision rule.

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
| Equal-mass/equal-momentum collision tie-break | Java bug fixes | `BehaviorPolicyRunner` reproduces neither car acquiring dominance. Stable player ID is our explicit repair policy; determinism alone did not require changing Java's already deterministic no-response result |
| Speculative horizontal contact rejects already-separating probes | Java bug fixes | `candidate_skin.csv` reproduces native rebound recapture with outward velocity unchanged. This may also be an intended low-energy settling skin; the behavior is proven, its bug classification is not |
| Clear historical full-support latch after complete departure | Java bug fixes | `candidate_departure.csv` reproduces grip after complete departure. Per-wheel grip already repairs the velocity change; additional early clearing of the whole-car latch is not separately justified by that evidence |
| Full shared-plane orientation fit | Java bug fixes | `candidate_support.csv` reproduces the already-known floor-rebuild overlap, and Java levels the car by update 8. Minimum floor translation repairs overlap without replacing orientation; no distinct Java defect requiring a full fit is established |
| Reject stale flat-contact counts | Java bug fixes | `candidate_stale.csv` shows a later ramp projection produces non-flat points and a 9-degree turn, then the earlier flat count erases that turn. Gating the snap on the final shared plane is a focused repair |
| Size-relative weak angular fallback | Java bug fixes | `candidate_weak_{zero,small,medium}.csv` confirms Java's explicit one-degree minimum. A discontinuity is characterized, but no source defect is established that requires replacing this mechanic |
| Remaining-grip drive-speed handoff | Java bug fixes | `candidate_handoff.csv` confirms the native update applies one full grip correction and synchronizes demand to wheel speed; the repair produces the same first native handoff. This does not reproduce a Java defect. The finer-step discrepancy belongs to our extension investigation |
| Body following at rest | Java bug fixes | `candidate_rest_follow.csv` reproduces a visual angle frozen at 20 degrees while the physical target changes on a supported slope. This supports reviewing the rest guard; it does not justify unrelated pose policies |
| Nearest-turn body following | Java bug fixes | `candidate_wrap_follow.csv` reproduces the long rotation between equivalent 360/0-degree orientations. This is a seeded representation case, not proof that ordinary racing reaches that mismatch |
| Preserve following across physical snaps | Java bug fixes | `candidate_snap_follow.csv` confirms Java explicitly resets the visual angle during flat classification. Source behavior is reproduced, but no independent defect requiring its replacement is established |

Native characterization does not promote the unproven rows to Java defects or
necessary extension mechanics. The [candidate evidence review](physics-test-contracts.md#native-candidate-review)
separates reproduced failures from intentional mechanics and reviews repair scope.
Unproven policies can be qualified, simplified or removed independently of the
clock conversions.

## Verification

The Java oracle runs pinned original code and retains the previous fixtures.
`behavior_policy.csv` adds direct source observations of air-control release,
growth overshoot and collision ties. Rust's source path must match them.

A before/after comparison of 2,000 simulation ticks for each of the eight
scaling/bug-fix/roughness combinations verified identical per-tick state hashes
for both-flags-off and both-flags-on (including default roughness). Only mixed
scaling/bug-fix combinations changed. Canonical replay tests pin all four main
flag combinations; the original uncorrected golden hash remains unchanged.

Flag-combination tests additionally check actual wall entry, air release,
control bounds, speed handoff and ground-snap following. In particular, enabling
experimental scaling without bug fixes must retain the reproduced source wall
and control defects. Comparisons test local decisions and numerical laws, not
equality of complete trajectories across tick rates.

```sh
cargo test -p nfm-sim --all-features
cargo run -p nfm-tools -- oracle
```
