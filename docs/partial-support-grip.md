# Partial support: decomposing the hovering-axle failures

Model v72 / protocol 119 corrects experimental grip eligibility. This is an
intentional repair to inherited source behavior, not a new time conversion.
The ordinary source path remains unchanged.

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

## Experimental correction

The existing geometric support query now returns a four-element array. The
movement step computes it once, using the free probe positions and preceding
positions. It applies the existing bounded traction correction only to supported,
non-separating wheels. No new reach threshold, weighting factor, rate coefficient,
event schedule or persistent contact state is introduced.

All three channel corrections use the same eligibility mask. This is not a
special downward force or a vertical-only exception. The existing grip strength,
surface multipliers, target calculation and elapsed-time budget are unchanged.
The historical latch still controls whether driving is ready; the local name
`drive_ready` now makes that meaning explicit. It is separate from each wheel's
current support.

The ordinary comparison supplies all four eligibility bits, reproducing Java's
whole-car correction. Source counter updates, rough-road scheduling/random draws,
contact projection, normal restitution, compression and origin reconstruction
keep their existing order and formulas. This does not promise identical random
consumption after a changed contact trajectory. Experimental partial-contact handling
does change intentionally: fewer supported wheels means fewer corrected wheel
channels. It does not preserve source-equivalent traction on a hanging axle.

## Verification and remaining work

All four component checks pass. The unchanged end-to-end tests now also pass for:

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

The full simulation unit suite with `legacy-oracle` reports 296 passes, eight
failures and 62 ignored reports, with no new failing names. Four Java-reference
integration checks, seven rollback/replay checks, four protocol checks, nine
manifest tests and strict Clippy for all simulation/network targets and features
pass. See the [remaining test contracts](physics-test-contracts.md) for the next
investigations.
