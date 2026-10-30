# Continuing support versus a new impact

The [subsequent isolated analysis](compression-operator.md) qualifies the
interpretation below: virtual-pair deformation carries Java's compression signal.
The [current predictor](virtual-probe-clock.md) therefore restores virtual travel
and removes rigid rate/rebound conversion. The rigidity checks described below
qualified the old predictor's chosen contract; they did not establish that
replacing the source's deforming prediction was the right extension.

## Historical geometry/rate boundary (model v62, protocol 109)

The experimental predictor now uses the same extended authored angular clock for
contact geometry in support and in flight. Continuing support still preserves
the source wheel-rate response channels, and shared rebound translation still
only runs for a new impact. The ordinary Java comparison path is unchanged.

The geometry exception and the rate exception were previously kept together.
Only the rate exception is required to avoid overwriting the nonlinear authored
angular state. The support query already examined the rigid predicted patch,
then the continuing branch discarded that geometry and collided a different,
stretched virtual patch. This was an inconsistency in our extension: the
support classifier and contact solver were observing different trajectories.
The rigid prediction was already computed, so reusing it adds no predictor or
extra simulation work. In one 20 Hz smooth-ramp reproduction, a 202 cm front/rear
span becomes **239.45 cm** in the supported collision prediction. At 240 Hz,
repeated stretch makes both free and projected pairs exceed rest length, so the
compression-angle contribution clamps to zero and the body falls back to its
weak turn while another axle remains unsupported.

The runtime change is deliberately small: always use the already-computed rigid
free patch when it rotates. Continue converting its derived point rates only
outside continuing support. No contact law, restitution, grip strength, source
support band, angular curve or timestep multiplier changed.

Java intentionally uses compliant virtual probes. This is a consistency change
to our existing rigid-prediction/angular-clock extension, **not a claim that Java
used rigid probes**, or that its continuous extension is uniquely defined. The
chosen clock determines the predicted geometry; no constant was fitted to a
jump distance. The native-rate consequences remain visible below.

### Verification of the extension

New actual-simulation tests exercise the two ramps and banked/rear-first
landings on flat and sloped ground at 20/21/60/120/240 Hz. Both fail with the old
geometry exception and pass with the change. They check:

- A continuing-support contact patch has rigid pair lengths, allowing only an
  analytically bounded degree-table interpolation error and f32 roundoff.
- Supported prediction preserves every authored rate bit after the source
  gravity kick; it does not reintroduce the previous velocity-remapping bug.
- The scenarios actually exercise nonuniform supported wheel channels.

Independent Java fixtures and exact rollback remain separate controls. The
shared motion detector moved into `nfm-sim/tests/support` so simulation and
real-content tests use identical alarms and intentional-reset handling.

### Observations, not endpoint targets

First-airborne upward velocities, in authored units:

| Track element | Java | Before 21 / 120 / 240 Hz | Candidate 21 / 120 / 240 Hz |
|---|---:|---:|---:|
| Smooth ramp | 153.50 | 134.37 / 128.30 / 111.62 | 110.07 / 127.15 / 127.22 |
| Dirt ramp | 75.00 | 73.86 / 65.96 / 67.16 | 78.58 / 61.74 / 67.16 |

The smooth-ramp 120/240 Hz difference narrows substantially. The coarse smooth
approach moves farther from Java; the existing coarse probe deformation had
participated in its partial-contact response. We did not compensate with a
force gain. From the same saved fully supported climbing state, one authored
update still gives the same 149.79 mean upward rate before/after; the changed
approach histories involve partial-contact geometry, not a rescaled native
steady-climb impulse. Full launch agreement remains unresolved.

The full suite reports 251 passes, 14 failures and 58 ignored checks. Thirteen
failures predate this change. The additional active regression is described
next; its alarm was not suppressed or its threshold increased. The four Java
reference integration checks, seven rollback checks, four protocol checks and
nine manifest checks pass; strict Clippy passes. Existing active landing-matrix/
sweep failure names are unchanged. The authored-track continuity check fails
only on unchanged ordinary-path cases; its experimental scenarios pass.
Scheduled roughness checks pass.

### Newly exposed coarse edge snap

The descriptive matrix has identical Java and ordinary rows before/after;
7,352 experimental rows change. It retains finite states in all 9,024 experimental cases,
with **one motion alarm**, at 21 Hz: Masheen, inverted, raised edge, descent 10,
gap 35, forward 120. No experimental 60/120/240 Hz case alarms. Java and ordinary
rows are unchanged. There are 7,363 experimental cases above 0.1 cm penetration,
versus 7,428 before; these counts are not acceptance targets.

The bounded phase trace separates two events:

- Tick 52 performs the original scripted self-right operation (cap counter 29
  to zero). The unchanged detector correctly recognizes this explicit reset.
- At tick 63, ordinary contact alignment turns about **88.924°**. [Java's existing near-flat canonicalization](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1369) then adds about **1.892°**, giving a visible total
  **90.816°** and tripping the unchanged 90° alarm. It is not runaway angular
  rate growth or another geometry-to-velocity conversion.

This is an open coarse-step discontinuity, retained as the active
`inverted_masheen_edge_recovery_has_no_uncommanded_rotation_snap` regression.
There is no car-specific exception, angle cap, relaxed motion budget, or
experimental alteration of the source snap rule. A change to that positional
cleanup needs its own justification; it must not be hidden in the timestep
extension to make the matrix green.

```sh
cargo test -p nfm-sim --lib ramp_entry::prediction
cargo test -p nfm-sim --lib report_partial_support_edge_clock -- --ignored --nocapture
```

## Historical investigation

The investigation below records why velocity remapping and shared rebound were
restricted. Its old geometry exception is superseded above; its rate-channel
boundary remains in place.


This extends the retained [coupled contact experiment](coupled-contact-rotation.md).
The subsequent [rebound-rotation correction](rebound-rotation-feedback.md)
separates temporary collision rates from persistent free-flight state. Measurements
and counts below describe this investigation's checkpoint.

The airborne response stays in place. Both changes below use the existing
experimental flag; the ordinary Java-derived path is unchanged.

## Why the airborne fix broke supported motion

Java integrates four virtual wheel points, projects contacts, then reconstructs
a rigid car. The wheel-rate differences are also its compliant settling and
recovery state. They are not simply samples of one rigid angular velocity.

The retained experiment made the free collision shape rigid and replaced its
incoming vertical rates with the corresponding point displacement divided by
elapsed time. This is necessary for coherent airborne contact: a downward
crossing must not use an old upward rate. Applying it throughout continuing
support, however, overwrote the compliant wheel differences with rates derived
from the nonlinear authored angular response. That fed positional corrections
back into the next free angular response.

The saved Tornado bank15/slope15 landing at 21 Hz demonstrated the resulting
feedback. Small alternating pitch corrections grew into 46.29° at tick 16, then
90.83° at tick 24. At tick 24, the selected candidate contained 59.26° free
rotation plus 31.57° contact correction. The point projection itself still left
less than 0.001 cm penetration. This was not a large positional overlap being
repaired: the derived angular/rate feedback was unstable.

Preserving compliant rates during continuing support removes this reproduction
and restores the saved 120 Hz overturned rough-road recovery. The large-fall
clearance and rotation measurements remain unchanged.

## Why the rebound correction prevented settling

The shared floor response computes a translation that satisfies impacted
corners' requested rebound after accounting for angular point motion. Continuing
to apply that translation during supported settling also raised corners that
still needed to descend. A rear-first landing could therefore balance on one
axle, and inverted rough-ground cases could remain in partial support without
completing recovery.

A causal intermediate trial retained compliant wheel motion but still applied
shared rebound during support. It fixed the slope snap and saved rough120 case,
but the 240 Hz oblique settling and broader rough-recovery sweep still failed.
Restricting shared rebound to new impacts restored those tests too. The contact
compression clock, restitution formulas and airborne coupling were not reverted.

## Rule at that checkpoint

A contact continues support only if:

1. The previous update reported wheel contact.
2. The starting rigid patch remains inside an existing source support band.
3. The predicted rigid patch has non-separating support.

Inside continuing support, keep the source's compliant point integration and
wheel rates, and do not apply shared rebound translation. Otherwise, retain the
rigid collision trajectory and shared impact response. Once the patch separates,
it immediately uses the airborne path again. No new speed threshold, grace
period, launch cap or configuration setting is introduced.

The support query shares the original floor/raised-flat 5 cm and slope 30 cm
bands and tracker envelopes with the grip query. These are the source geometric
reaches, not newly fitted tolerances. Unrotated free motion retains its integrated
rates directly, avoiding a subtract/divide round trip through world positions.

This remains an experimental division of compliant support and dynamic impact,
not a complete rigid contact solver. Previous support alone never grants
continued support without the current geometric/non-separating checks.

## Validation and remaining work

The slope motion regression now exercises 21, 60, 120 and 240 Hz. Existing
neutral/oblique settling, side/vertical landing, rough-recovery phase sweep and
same-rate rollback tests retain their assertions. The complete simulation suite
reports **197 passed, 16 failed, 44 ignored**, versus 188/25/44 before this work.
No failing assertions were relaxed. The 20,208-row landing/ramp matrix removes
all 28 experimental motion alarms from the retained checkpoint, introduces none,
and contains no nonfinite states. Ordinary-path rows are unchanged. This bounded
matrix does not establish that every possible landing is glitch-free.

The controlled large fall at 120 Hz retains **736.5 cm** clearance and
**68.0° / 53.0°** whole-rebound roll/pitch travel. The smaller fall still reaches
**222.2 cm**, compared with the source's 82.9 cm. That excess remains unresolved;
this change does not tune it away.

Remaining failures include the free-rotation subdivision clock, old contact-law
expectations, tiny residual supported motion, ramp entries, walls and AI. Some
assert old laws; others represent real motion problems. They remain enabled and
need separate causal investigation. Preserving this improvement does not claim
that those problems are harmless.

Reproduce the causal traces with:

```sh
cargo test -p nfm-sim --lib report_contact_projection_rotation -- --ignored
cargo test -p nfm-content --test landing_matrix a_sloped_landing
cargo test -p nfm-sim --all-features --lib
```

The first command writes `nfm-contact-rotation.csv` under the system temporary
directory, including the bank15/slope15 case through three seconds. Content
fingerprint v46 / protocol 93 require matching builds across multiplayer peers.
