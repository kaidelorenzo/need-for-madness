# Partial support: decomposing the hovering-axle failures

Model v72 / protocol 119 corrected grip eligibility. Model v73 / protocol 120
separates that repair into `[race] java_bug_fixes`, enabled by default and
independent of `experimental_scaling`. This is an
intentional repair to inherited source behavior, not a new time conversion.
The exact source-reference step remains unchanged.

## Reduce the failure to one update

Three larger tests failed because a neutral car could remain pitched with one
axle hanging above the floor after several seconds. Their final position alone
could not establish whether projection, reconstruction, grip or rotation caused
the problem.

The component fixture holds pitch at 15 degrees, places the rear anchors on a
smooth horizontal plane, gives every wheel zero velocity and sets Java's
`mtouch` driving latch. The front anchors are outside the contact reach. This
reproduces a state the larger landing tests could reach without requiring the
whole preceding flight.

Four checks separate the contracts:

| Boundary | Contract |
| --- | --- |
| Support query | Exactly the rear pair has support, even though `mtouch` is set. |
| Vertical grip | Unsupported front channels retain the integrated gravity kick. Supported channels retain their source correction toward the road-following target. |
| Traction rate | Supported channels change by the existing grip budget times duration; unsupported horizontal channels remain unchanged too. |
| Source comparison | The ordinary source step still corrects all four channels and retains its equal-channel rotation guard. |

The support test passed before the fix. The gravity test failed: grip changed
the unsupported front channel from `7` to signed zero at one authored update.
The source characterization confirms this is inherited whole-car behavior,
rather than a mistaken port of the source branch.

## Independent Java replication

`PartialSupportRunner` now executes the pinned Java movement function on the
integer-normalized partial patch: pitch 15 degrees, body Y=169, a smooth-road
tracker, zero wheel velocities and the historical driving latch set. Its traced
run is checked against an uninstrumented Java instance. The seven-phase result
is stored in `partial_support.csv` and compared phase by phase with Rust's source
path by `unsupported_axle_gravity_cancellation_is_reproduced_in_java`.

Java's free phase has +7 vertical channels on every wheel. The unsupported front
probes are still at Y=204.27, well above the Y=250 floor, yet the grip phase
zeros all four channels and the equal-channel guard retains the 15-degree pitch.
This independently confirms the local inherited mechanism. It does not claim
that a complete ordinary Java landing reproduces a persistent hover: other
source behavior, including its origin-reconstruction defect, can move the car.
The per-wheel correction remains a deliberate repair verified by Rust contracts.

Before this addition the evidence was source inspection and Rust source-path
characterization; it was not a dedicated independent Java replication.

## The interaction, not an insufficient bounce multiplier

[Mad.drive's grip block](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L702)
uses `mtouch`. That flag can become true after continuing partial contact;
it does not prove that every current wheel is supported. With low driving
speed, vertical grip approaches zero. If its correction rate exceeds gravity,
it erases the gravity kick on all four channels, including the hanging axle.

The source-shaped compression operator deliberately suppresses rotation when
both outgoing pair channels are equal. Zeroing the unsupported channels therefore
removes the signal that would bring the axle down. Increasing restitution,
adding an angular nudge or forcing the pose flat would compensate for the wrong
boundary instead of fixing this interaction.

The source can also remain in this artificial tilted-rest state if supplied
with it directly. Finer ticks can expose it during an otherwise ordinary
landing; correctness does not require pretending it only exists at high rates.

## Follow-up: does Java avoid this, and why?

The frozen-state test identifies a stall mechanism, but does not explain why a
normal Java landing avoids that state. A follow-up traces a source-generated
pre-impact state through actual latch entry, with the per-wheel correction
temporarily excluded for the causal comparison.

For this rear-first landing, the source step, native-duration experimental step,
21 Hz and 120 Hz paths reach full contact and settle flat. At 240 Hz with the
old whole-car grip, the first driving latch instead activates after about
10.03 authored updates of continuing contact, at pitch 11.22 degrees. Only the
rear axle has support; the front channels are still moving upward. The timed
latch then damps those channels toward zero, and the hanging-axle state persists
at about 13.34 degrees. Java's ordinary contact sequence reaches its flat snap
before relying on that timed partial-contact fallback.

The actual 240 Hz latch state was handed to the extracted Java code as well,
with Java's integer fields truncated to valid source values:

| Field | Value |
| --- | --- |
| Body origin | `(-300,185,113)` |
| Heading / roll / pitch | `0 / 0 / 11` |
| Physical roll / pitch | `0 / 11` |
| Vertical channels | `[-53.036377,-53.036377,-0.12701356,-0.12701356]` |
| Driving/touch flags | `mtouch`, `wtouch`, `gtouch` true |
| Contact counter / skid state | `10 / 2` |

The Java movement extraction was checked byte-for-byte against the pinned
`Mad.drive` source. With neutral input, its handed-off case settles at **13
degrees with all vertical channels zero**, remaining there at updates 10, 50
and 100. Java's ordinary launch from pitch 45, y=-800 and vertical channels 80
settles at zero. The ordinary Rust source step reproduces the handed-off stall.
This is stronger evidence than merely prescribing a stationary tilted pose:
the state originates from the actual higher-rate trajectory, and the Java code
can sustain the same failure.

Two exclusions did not resolve the old 240 Hz stall: restoring Java's one-degree
weak fallback (integrated over duration), and delaying the partial-contact latch
until eleven authored updates to examine the source counter boundary. Those
experiments were reverted; they are not additional runtime adjustments.

This supports the per-wheel correction as a **deliberate repair to a fragile
source behavior**, not a mistranslated grip formula or a time-scaling identity.
It does not prove the correction is the only valid option, or that all earlier
contact/rotation adaptations producing the prolonged rear-only history are
correct. That upstream history remains a separate subject for qualification;
passing the five scenarios cannot establish it.

```sh
cargo test -p nfm-sim --lib report_partial_contact_latch -- --ignored --nocapture
```

The report prints latch state and an integer-normalized source handoff. Its
`experimental240` mode leaves `java_bug_fixes` disabled and reproduces the stall;
`experimental240_fixed` enables the fix and eventually reaches full support.
No temporary runtime edits are needed for this comparison.

## Experimental correction

The existing geometric support query now returns a four-element array. The
movement step computes it once when adaptation or bug-fix support is needed,
using the free probe positions and preceding positions. With `java_bug_fixes`
enabled, the existing bounded traction correction applies only to supported,
non-separating wheels. No new reach threshold, weighting factor, rate coefficient,
event schedule or persistent contact state is introduced.

All three channel corrections use the same eligibility mask. This is not a
special downward force or a vertical-only exception. The existing grip strength,
surface multipliers, target calculation and elapsed-time budget are unchanged.
The historical latch still controls whether driving is ready; the local name
`drive_ready` now makes that meaning explicit. It is separate from each wheel's
current support.

Disabling `java_bug_fixes` bypasses the per-wheel eligibility gate, reproducing
Java's whole-car correction independently of the timestep adaptation option.
Source counter updates, rough-road scheduling/random draws,
contact projection, normal restitution, compression and origin reconstruction
keep their existing order and formulas. This does not promise identical random
consumption after a changed contact trajectory. Experimental partial-contact handling
does change intentionally: fewer supported wheels means fewer corrected wheel
channels. It does not preserve source-equivalent traction on a hanging axle.

## Verification and remaining work

All four original component checks pass. A fifth checks all four combinations
of `java_bug_fixes` and `experimental_scaling` at native duration. The unchanged
end-to-end tests now also pass for:

- Rear-first landings that previously balanced on one axle.
- Sustained support after oblique landings.
- Settling from shared landing states across configured rates.
- Angled rebounds clearing the contact margin.
- Recovery from near-vertical pitch landings.

The broad improvements are supporting evidence, not the derivation of the fix.
No gameplay assertion or tolerance was changed. The remaining full-suite failures
still need their own component-level diagnosis; this does not establish complete
Java handling parity or qualify every partial-contact interaction.

```sh
cargo test -p nfm-sim --lib partial_support_tests
cargo test -p nfm-sim --features legacy-oracle --lib
cargo test -p nfm-sim --features legacy-oracle --test physics --test rollback
```

The full simulation unit suite with `legacy-oracle` reports 297 passes, eight
failures and 63 ignored reports, with no new failing names. Four Java-reference
integration checks, seven rollback/replay checks, four protocol checks, nine
manifest tests and strict Clippy for all simulation/network targets and features
pass. See the [remaining test contracts](physics-test-contracts.md) for the next
investigations.
