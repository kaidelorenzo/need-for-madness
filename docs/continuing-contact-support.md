# Continuing support versus a new impact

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

## Current rule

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
