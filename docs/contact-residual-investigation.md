# Does reconstruction residual provide a clean contact-response signal?

The [short reconstruction-progress investigation](rebuild-progress-investigation.md)
now isolates the loss over 25 ms and checks the same mechanism in pinned Java
phases. A bounded test-only geometry handoff restores the pending contact,
without introducing a runtime residual state or declaring a new inverse bug.


This v107 investigation tests the proposed separation of free motion from
contact-induced deformation. It changes no runtime physics, configuration,
snapshot fields or network agreement.

Two direct substitutions are insufficient in the saved controls:

1. The discarded reconstruction residual is not, by itself, a signal of the
   **current** contact response. It can be large when the contact pass changes
   neither points nor channels.
2. Restricting the existing extension to updates where that pass does change
   something loses most of the delayed-rebound improvement at 120 Hz.

The useful response carries between contacts. That does not yet establish that
additional state is necessary: the existing virtual wheel channels already carry
earlier impulse effects. Their mechanical interpretation remains the question.

The [subsequent upward-translation gate investigation](upward-translation-gate-investigation.md)
tests a different approach: withholding shared ascent instead of adding rotation.
It removes an early separate rise, but leaves a late rebound and can pause free
flight. It is retained only as a diagnostic candidate.

## Distinguish deformation from contact contribution

At the current angular/reconstruction boundary, define the residual for each
corner as:

```
residual_i = projected_temporary_point_i - rebuilt_rigid_anchor_i
```

Use the exact inverse's rebuilt anchors **before** the separate floor repair.
The residual includes the temporary shape discarded by reconstruction and the
chosen angular response. It is a displacement, not an impulse, force or stored
elastic-energy quantity. In the contact-free controls its sum is zero within
floating-point roundoff: reconstruction preserves the centroid while changing
the individual corner positions.

A current support/projection contribution can separately be observed through:

- Start points versus the initial geometric repair.
- Free points versus projected points.
- Free velocity channels versus outgoing velocity channels on all three axes.

The experiment uses exact source-value equality for this classification. An
approximate threshold could silently omit a real correction; an active check
verifies detection of even a one-ULP change. These observations concern the
single-car flat-floor controls inside the movement pass. They are not claimed
to classify every vehicle collision or possible support force in the game.

## A discarded descent exists without a current contact contribution

On the unchanged compression path at 120 Hz, locate a saved update after three
channels have reflected but before the remaining channel reflects. Choose an
update with no current support/projection change and with clearly resolved
opposing directions: the free probe descends while its rebuilt anchor rises.
Only numeric roundoff bounds, not a gameplay-distance threshold, select the sign.

Repeat that exact update with the same dynamic state translated upward by
4096 cm. Both updates have identical channels and no current contact response.
The original and translated residuals agree within float roundoff.

| Saved control / response | Pending corner's free descent | Rebuilt anchor's descent | Discarded vertical displacement |
| --- | ---: | ---: | ---: |
| 75 cm fall, compression | 22.40 cm | −1.22 cm | 23.61 cm |
| 75 cm fall, stretch | 22.40 cm | +7.13 cm | 15.26 cm |
| 20 m fall, compression | 33.92 cm | −0.19 cm | 34.11 cm |
| 20 m fall, stretch | 33.92 cm | +5.12 cm | 28.79 cm |

Negative descent means the rigid anchor actually moves upward. At the selected
updates, the pending probes are about 50.59 cm and 63.95 cm above the source
contact skin before travel. They do not reach that skin during the update.
The translated controls have those gaps increased by 40.96 m and retain the
same residual and angular response within roundoff.

The translated copy still contains the state created by the earlier contacts;
it does **not** erase their history. This experiment establishes that the local
residual is not ground-coupled or specific to a current collision. It does not
prove that all of the carried motion is physically unwanted, or that the full
existing state contains insufficient information. Position and surface geometry
still distinguish the two situations.

Calling this residual `contact_deformation` without a further definition would
therefore hide an important semantic difference behind a tidy interface.

## Controlled current-pass-only experiment

Start each policy from the same compression-only snapshot immediately before
first contact, including pose, channel rates and RNG. This removes the changed
free approach as a confounder. On every update:

1. Run compression and stretch independently from that identical saved state.
2. Verify that their free and projected points and outgoing channels agree
   before the angular stage.
3. In the diagnostic policy, retain the complete stretch result only if the
   current support/projection pass changed something; otherwise retain the
   compression result.

This is deliberately generous to a current-contact-only interpretation: it
admits the whole existing extension on affected updates, not just a residual
term. It is not a production setting, a new landing phase or a proposed runtime
filter. It also does not rule out a differently designed contact solver.

| Matched approach, 120 Hz | Policy | Last initial reflection after first contact | Initial upward reversals |
| --- | --- | ---: | ---: |
| 75 cm fall | Compression | 408 ms | 2 |
| 75 cm fall | Continuous stretch | 142 ms | 1 |
| 75 cm fall | Current-pass-only | 383 ms | 2 |
| 20 m fall | Compression | 550 ms | 2 |
| 20 m fall | Continuous stretch | 108 ms | 1 |
| 20 m fall | Current-pass-only | 525 ms | 2 |

At 21 Hz all three policies retain one initial rise in these two matched-approach
controls, and the final initial reflection occurs about 95 ms after first
contact. As elsewhere, literal 21 Hz with current adaptations is distinct from
Java's authored-update comparison.

The current-pass-only experiment restores the late, separate mean-channel rise
at 120 Hz. A simple extraction or relocation of the existing correction to the
current contact term is consequently insufficient. The later free updates still
contain the virtual rates produced by earlier contacts, even though their current
projection/change term is zero.

## What this means for the engine boundary

Keep the source-shaped sequence: free prediction, contact response, angular
response, rigid reconstruction. Distinguish its inputs accurately:

- Current positional correction is different from a velocity response.
- A velocity response can continue influencing stored channels on later updates.
- Discarded temporary deformation is not automatically a contact impulse or a
  physically defined elastic state.

The next bounded model investigation should trace how a normal impulse changes
the carried relative-motion modes and how those modes contribute to rigid
rotation versus temporary deformation. Existing channels already retain these
signals. Adding another angular state prematurely could double-count them;
merely tagging their origin would not define their dynamics either.

No new state is justified by these experiments alone. A coherent solution might
use the existing state with explicit contact geometry, or it might require a
physically defined carried rotational/elastic quantity. That choice needs an
evolution/transfer law rather than a "recently landed" flag, an age window or
an angle correction fitted to a saved fall.

## Reproduction and qualification

```sh
cargo test -p nfm-sim --all-features --lib a_cancelled_pending_descent
cargo test -p nfm-sim --all-features --lib current_pass_classification
cargo test -p nfm-sim --all-features --lib report_reconstruction_residual_scope -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib report_current_contact_pass_residual_ablation -- --ignored --nocapture
```

The reports write `nfm-reconstruction-residual-scope.csv` and
`nfm-current-contact-pass-ablation.csv` under the system temporary directory.
The translation check and pass-classification check are active tests. All 632
simulation unit tests, 36 integration tests, strict all-target/all-feature
simulation Clippy, formatting and whitespace checks pass. This diagnostic-only
work does not change the three recorded real-content AI regressions or the
runtime/default comparison model. Agreement remains v107 / wire 146.
