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
| Speculative horizontal contact rejects already-separating probes | Java bug fixes | Candidate repair to rebound recapture; retains actual overlap repair and the source approach skin. Not merely a change to the five-unit length |
| Clear historical full-support latch after complete departure | Java bug fixes | Candidate support-policy repair; changes eligibility, not a timer multiplier |
| Full shared-plane orientation fit and rejection of stale flat-contact counts | Java bug fixes | Candidate stabilization repairs; fit extends Java's narrower near-flat snap. No claim that the full replacement is required for a tick-rate extension |
| Size-relative weak angular fallback | Java bug fixes | Candidate replacement of Java's fixed minimum turn. Without this flag, experimental scaling integrates the original one-degree fallback as a rate |
| Remaining-grip drive-speed handoff | Java bug fixes | Candidate replacement of Java's immediate speed reset. Fractional grip exposed early loss of driving demand; the saved budget changes the handoff policy and therefore is not classified as scaling alone |
| Continuous body following at rest, nearest-turn handling and preserving the follower across physical snaps | Java bug fixes | Candidate pose-policy repairs. Body angles feed collision/damage geometry, so these are not presentation-only or pure time scaling |

The candidate rows are deliberately marked. They are not silently promoted to
proven Java defects or necessary extension mechanics. They can be independently
qualified, simplified or removed without changing the clock conversions.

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
