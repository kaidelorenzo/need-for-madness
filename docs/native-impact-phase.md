# Native impact phase and corrected authored-rate controls

Original Java can produce delayed, phase-sensitive corner rebounds at its native
update rate. The behavior is not unique to the high-rate extension. A source
coordinate defect also sometimes groups contacts together, masking the split
response. This investigation adds native fixtures and controls, not runtime
physics changes or a new Java-fix branch.

## Independent native sweep

`LandingTimingSweepRunner` runs unmodified pinned `Mad.drive` and `sourceStunts`
for 42 updates per fall. There are 5,760 cases: four roll/pitch pairs
(0/55, 20/65, 40/25, -30/30), initial mean descent 60/125/220, front/rear spread
0/30, and initial clearance 1 through 240 cm in one-centimetre increments.
Forward channel is 240, input neutral, power held at 98, and the floor has no
trackers. Model geometry comes from the checked-in Tornado. As with the other
native movement fixtures, polygon damage is omitted.

Only initial clearance changes within each 240-case group. There is no teleport
or state edit after contact. The fixture `landing_timing_sweep.csv` records the
24 group summaries, not thousands of new fixture rows. All cases reach first
contact, upward mean channels and a first negative value for every channel
within the observation window.

Across this bounded set, mean upward motion begins at most two authored updates
(96.36 ms) after first contact. The last initially falling channel can turn
negative seven updates (337.27 ms) after first contact. These are distinct
measurements; the latter must not be described as waiting that long for the
first rebound. Summary sign changes alone are not treated as proof of which
controller acted; the selected phase fixtures identify actual contact impulses.

## One centimetre changes contact grouping

The selected 40° roll / 25° pitch, descent 60, spread 30 falls differ only in
initial gap:

| Gap | First contact | First upward mean | Last channel first negative |
| --- | ---: | ---: | ---: |
| 101 cm | Update 1 | Update 2 | Update 8 |
| 102 cm | Update 2 | Update 2 | Update 5 |

The last-channel delay relative to first contact changes from seven to three
updates: 192.73 ms. The first upward mean remains at update two in both cases.
The table does not imply a 193 ms difference in their first rebound.

The independent phase trace exposes the initiating branch. On update one,
corner 3's free Y is 245.53949 in the 101 cm case and 244.53949 in the 102 cm
case. Java's five-cm floor band uses `y > 245`. The former is projected to 250
and reflected; the latter is not. On update two the former reflects the other
rear channel separately, while the latter reflects both rear channels together.
The resulting channel order and angular response diverge.

That is a real source discontinuity, but not sufficient evidence that the floor
band is a coding defect. Moving or removing the band would move a contact
boundary; it does not by itself eliminate finite-step grouping. No arbitrary
skin scaling, bounce multiplier or grouped-impact deadline is added.

The 101/102 fixtures include all solver phases through 12 updates. Their traced
Java runs cross-check final state against an uninstrumented copy every update.
Their 21-update angle/channel/origin timelines, plus the longest-delay 96 cm
case, match Rust's source-step path.

## An existing coordinate bug helps hide the problem

In the 102 cm case, the contact-free first update produces identical physical
angles and channel state with and without the existing origin correction.
Java's approximate inverse nevertheless puts the origin about 20 cm farther
downward. Tornado's longitudinal anchors average to -46 cm; its source Y
reconstruction omits the rotated contribution of that offset.

A counterfactual test transplants **only the corrected origin** into the source
snapshot after update one, then runs update two with every source contact and
rotation rule still unmodified. Incoming channels remain identical. Without the
origin correction, both rear channels reflect and the mean becomes upward;
with that origin alone corrected, only one rear channel reflects and the mean
remains downward. This establishes causality rather than attributing the
aggregate Java-fix effect to one flag by inspection.

This coordinate defect is already independently qualified and corrected under
`java_bug_fixes`; its isolated coordinate contracts remain valid. Its incidental
extra downward motion can group contacts together. Restoring that drift to match
one bounce would conceal a different problem. No correction is reverted here.

## Compare clocks with the same model options

The report separates unmodified source stepping, authored stepping with only
Java fixes, authored stepping with all current adaptations, and configured
21/120 Hz with matching flags. An authored step has h=1 (48.18 ms); runtime 21 Hz
has h≈0.9883. Power is held at 98 in every mode for this movement comparison.

For the 102 cm case, first upward mean is observed at 96.36 ms in unmodified
Java, 192.73 ms in the corrected authored model, 190.48 ms at corrected 21 Hz,
and 175 ms at corrected 120 Hz. It would be incorrect to attribute the whole
Java/120 difference to tick frequency.

Two controls also retain the original open problem:

| Case | Corrected/adapted authored first up / last negative | Same-option 120 Hz first up / last negative |
| --- | ---: | ---: |
| Original combined, meshless | 144.55 / 144.55 ms | 208.33 / 433.33 ms |
| High combined, full model | 674.55 / 674.55 ms | 683.33 / 1125 ms |

Thus the high fall's **first** upward channel response is close to the same-option
authored control, while its late corner remains far apart. The lower combined
fall also retains a first-response difference. These controls narrow the
remaining adaptation problem; they neither qualify the full solver nor reveal
a single new arithmetic error that would remove it.

## Reproduction and interpretation

```sh
cargo run -p nfm-tools -- oracle reference/multiplayer-java
cargo test -p nfm-sim --lib native_phase -- --include-ignored
cargo test -p nfm-sim --lib the_existing_origin_correction
```

The ablation writes `nfm-native-phase-ablation.csv` in the temporary directory.
Its full-model authored control is a Rust comparison, not a newly qualified
native-Java damage fixture. First negative channels are recorded separately from
first contact and mean motion; the detailed phase traces establish the selected
late impacts.

No hidden low-rate loop, persistent probes, velocity reconciliation or extra
runtime setting is introduced. A smoother model remains a design possibility,
but these results do not justify calling a geometry/response replacement a
minimal Java bug fix. Continue from the reduced combined-angle case with matched
options, retaining the independent native baselines.

Validation: 477 simulation unit tests pass. All pinned native fixtures verify,
including the new sweep summaries and selected complete timelines. The expanded
same-options ablation runs successfully. Strict all-target/all-feature Clippy for
simulation/tools, formatting and whitespace checks pass. Runtime physics and
configuration defaults are unchanged.
