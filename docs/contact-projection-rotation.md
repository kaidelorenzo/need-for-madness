# Contact-projection rotation after the angular-rate change

This investigation adds test-only observations. It changes no production physics,
coefficients, defaults, simulation fingerprint or protocol. It follows the
[authored angular-rate fix](authored-angular-rate.md).

## Question and observation boundary

Does splitting one landing into more updates cause the geometric contact term
to accumulate excessive rotation? A different final trajectory, penetration
maximum or settling time does not establish that defect.

The ignored `report_contact_projection_rotation` runs actual Tornado simulations
for approximately 0.6 seconds from five controlled initial states: upright flat,
45-degree bank, side-on at 90 degrees, combined 40-degree roll/25-degree pitch, and that combined pose
onto a 15-degree slope. All start with a 75 cm normal gap and downward speed 80
source units. The slope also has forward speed 120; the flat cases have none.
These are controlled landing fixtures, not complete authored ramp jumps.

It records the original source path at its authored interval, ordinary 21 Hz,
and the experiment at 21, 120 and 240 Hz. The source fixtures have an existing
2,160-case Java comparison; the combined case also has an independent
[Java phase trace](slanted-landing-step-trace.md). There is no new independently
instrumented Java free/contact decomposition here.

The test-only observer records each nonzero experimental wheel-pair candidate:

- Free response integrated over this tick.
- The difference in compression response caused by actual projection.
- Applied candidate after the minimum response and direction selection.

The report selects the same strongest pair/tie for each physical axis and
compares its result with the observed before/after alignment angle. The
remaining amount is the minimum-response adjustment, not a second contact
impulse. A separate column records full-support pose snapping after alignment.
Ordinary/source free/contact columns are blank, since that path does not split
its original calculation. No-contact/equal-velocity experimental candidates
contribute zero.

## Results

To compare the same event rather than arbitrary ending times, the table stops
when all four probes have produced an outgoing velocity during the initial
impact sequence. Values are sums of absolute pitch and roll alignment changes,
in degrees, before the separate full-support snap. They describe these examples;
they are not acceptance thresholds or a quaternion measure of body rotation.

| Case | Java-reference Rust path | Ordinary 21 Hz | Experimental 21 Hz | Experimental 120 Hz | Experimental 240 Hz |
|---|---:|---:|---:|---:|---:|
| Upright flat | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |
| Bank 45 | 35.00 | 36.00 | 35.98 | 30.47 | 37.37 |
| Side 90 | 90.00 | 90.00 | 89.30 | 75.03 | 81.95 |
| Combined pose | 64.00 | 64.00 | 62.44 | 60.87 | 61.48 |
| Slope 15 | 75.00 | 77.00 | 92.38 | 93.48 | 85.63 |

For the combined pose, the selected contact contribution is 56.77 degrees at
21 Hz, 46.00 at 120 Hz and 46.76 at 240 Hz. Free contributions are 5.67, 14.17
and 14.55 degrees; minimum-response adjustments add 0.00, 0.69 and 0.17 degrees.
The contact contribution does not grow with the larger number of updates.
The slope's corresponding contact totals also decrease: 55.84, 41.25 and
37.90 degrees. Upright flat landings produce no angular response at any rate.
The 240 Hz bank and side cases separately snap another 7.63 and 8.05 degrees
during the initial wave; do not misattribute that source full-support rule to
contact compression.

There is no evidence in these cases for adding a timestep multiplier to the
contact term. This is not a proof of convergence for every landing. In
particular, the slope differs from the original at low rate too, so its angular
travel difference cannot simply be called high-rate amplification.

## Reconstruction observation, not yet a gameplay defect

The combined 120 Hz trace confirms that projected points are outside the flat
floor, then the reconstructed rigid shape penetrates it again. At tick 9 the
maximum depth changes from zero after projection to 17.62 cm after reconstruction;
by tick 14 it reaches 23.71 cm, then clears at tick 15. Contact angular corrections
continue over that interval, but do not cause excessive cumulative rotation in
this example. Original Java reconstruction also approximates a rigid body from
the independently corrected probes; penetration alone does not prove a port bug.

No reconstruction fix or extra angular scaling is justified by this observation
alone. If playtesting shows a snap, snag or visibly sunk car, this trace can
identify the update and separate projection, alignment, full-support snap and
reconstruction before changing their rules.

## Put the previous aggregate warning in context

The earlier angular-rate report compared the experiment against its previous
version. The same matrix against Java and ordinary low-rate Rust gives:

| Controlled cases (2,160 each) | Java | Ordinary Rust 21 Hz | Experimental Rust 120 Hz |
|---|---:|---:|---:|
| Median maximum penetration | 19.06 cm | 19.29 cm | 12.63 cm |
| 95th percentile maximum penetration | 198.96 cm | 198.73 cm | 50.73 cm |
| Stable upright/full-contact observations | 1,275 | 1,279 | 1,316 |

The aggregate includes slopes, edges and rough surfaces. It is not a visual
clipping measurement. On flat ground, the median increases from Java's 1.42 cm
to 9.90 cm, but the 95th percentile falls from 76.00 to 38.42 cm.
Stable recovery means at least a quarter-second continuously upright
(`up > 0.95`) with full contact during the three-second observation period,
not necessarily the pose at the end or permanent recovery ability. A larger
bounce can delay this observation. Authored-ramp recovery counts are lower at
120 Hz, but there is no independent Java reference for those authored cases.
These metrics are diagnostic observations, not reasons to undo better bounce
behavior or add a corrective coefficient.

## Reproduction and validation

```sh
cargo test -p nfm-sim --lib report_contact_projection_rotation -- --ignored --nocapture
```

The bounded CSV is written to the system temporary directory as
`nfm-contact-rotation.csv`. It includes per-tick times, selected pairs, signed
angular contributions, snapping, projected/reconstructed maximum penetration,
support flags and outgoing-velocity mask. Axis 0 is pitch; axis 1 is roll.
Summaries above accumulate each axis until the union of outgoing masks reaches
15. The ledger checks selected applied candidates against actual pose changes
within 0.001 degrees; no cross-rate trajectory bounds were added.

The full simulation suite retains its existing failures; this diagnostic is
ignored by default. The recommendation is to retain the angular-rate fix and
leave contact strength unchanged, then use playtesting to select a concrete
remaining defect.
