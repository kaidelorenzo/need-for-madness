# Wheel-pair rotation and the purpose of rebuilding

This audit checks the angular extension without adding persistent probes,
reconciling wheel velocities or changing the runtime response. It follows the
[late-corner investigation](landing-state-handoffs.md).

## What rebuilding does in the source

Functionally, Java's temporary points measure travel and contact. They are not
four independently retained physical wheels. After contact, the source:

1. Measures each front/rear and left/right pair's three-dimensional length.
2. Converts shortening to a turn with `acos(length / rest_span)`, retaining the
   equal-velocity guard, one-degree weak response and integer narrowing.
3. Selects the strongest pair for each axis and updates physical orientation.
4. Reconstructs the model origin from the temporary points, then discards them.
5. Constructs fixed-shape anchors from that origin and orientation next update.

See pinned [pair response](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1274)
and [origin reconstruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1427).

The angular response is not the change in the temporary edge's inclination.
Rebuilding restores the fixed body shape after that response; it does not fit
every point or conserve every point's displacement. With the separately
qualified exact inverse, it preserves the corrected centroid. Java's original
approximate inverse also has its documented coordinate drift.

A simple native fixture makes the distinction clear: pitch 3 degrees, rear/front
vertical-channel difference -185, no ground contact. The free longitudinal span
passes through its shortest point and stretches again. Java chooses its weak
-1-degree turn, ending at pitch 2 degrees. Rebuilding discards over 180 cm of
relative pair travel while retaining the channels. Both axle pairs behave
identically, so there is no four-corner twist. Cancellation is part of this
source response architecture, not sufficient evidence of a defect.

Making channel velocities equal to the derivatives of rebuilt positions would
therefore change more than a numerical inconsistency: it would change the
signals used by subsequent turns and contacts. No such reconciliation is added.

## Angular extension audit

An active test compares the experimental free response over one authored update
with all 60 independent native free-rotation cases. Directions and equal-rate
behavior match; magnitude differences stay within the source's one-degree
integer narrowing. No source-sized sign or missing-factor error was found.

At fractional durations, the current experimental response is a particular
interpretation rather than a unique consequence of Java. If a rigid initial
pair has length `L`, vertical separation `d`, relative vertical channel `u`, and
elapsed authored time `h`, its free squared shortening is:

```
S(h) = -(2*d*u*h + u*u*h*h) / (L*L)
current turn = h * Phi(S(h)/h)
Phi(s) = asin(sqrt(clamp(s, 0, 1)))
```

The source guards and weak-turn minimum surround that curve. Dividing shortening
by time before applying a nonlinear function means that the resulting angular
rate can change with `h` even at a frozen pose and frozen velocities. The
quadratic term becomes `u*u*h`; it does not disappear just because the final
angle also multiplies by `h`.

For a frozen pitch-53-degree pair with channel difference -185, the native turn
is -52 degrees. The unrounded authored response is about -52.18 degrees, while
the current fractional response reaches a rate of -90 degrees per authored
update at `h=1/6`. At pitch 10 degrees, the native response is the weak -1 degree,
whereas the current rate is about -24.98 at `h=1/6`: shorter predictions observe
compression which the source's longer prediction has passed through already.
These are not claims that the car turns 90 degrees in one fine tick, nor proof
that all sampling differences should be removed.

## Narrow rate-only candidate

The diagnostic candidate evaluates the free curve using the authored reference
interval (`h=1` inside `free_pair_shortening`) and then multiplies its angle by
the actual elapsed time. Contact projection, reconstruction, velocities and all
other operators stay unchanged. This tests a simpler clock interpretation; it
does not make temporary probes rigid or add an alternative body solver.

| Same native saved handoff | Current last reflection | Rate-only candidate |
| --- | ---: | ---: |
| 21 Hz | 47.62 ms | 47.62 ms |
| 120 Hz | 441.67 ms | 458.33 ms |
| 240 Hz | 450.00 ms | 470.83 ms |

The candidate also changes ordinary staggered landing timing: the steep contrast
at 120 Hz reflects all initially falling channels at about 125 ms instead of
91.67 ms (native observation: 96.36 ms). These measurements do not decide whether
a clock interpretation is mechanically sound. They do establish that removing
the extra free-rate dependence alone does not remove the late contact.

The candidate was applied temporarily for the reports and then removed. The
existing experimental path remains intact; neither interpretation is presented
as a newly proven solution. The next investigation must distinguish which
compression was sampled from what the arcade angular response is supposed to
represent over time, preserving the source's fixed-shape rebuilding boundary.

## Reproduction

```sh
cargo test -p nfm-sim --lib pair_transfer
cargo test -p nfm-sim --lib report_frozen_pair_transfer -- --ignored
```

The frozen report writes `nfm-frozen-pair-transfer.csv` under the system temporary
directory. It records native and unrounded authored turns, current rate and turn,
the reference-rate candidate turn, and initial/free/rebuilt vertical pair spans.
These are frozen component observations, not cross-rate trajectory assertions.
The full candidate measurements additionally use `report_saved_landing_handoffs`
and `report_long_rebound_phases` with only the free curve's interval held at one
as described above. Native source replay does not use that experimental curve.

Validation: all 471 simulation unit tests pass, including the two focused checks.
Strict all-target/all-feature simulation Clippy, formatting and whitespace checks
pass. The existing pinned native fixtures are reused; Java and runtime physics
source are unchanged in this follow-up.

## Why one probe moves upward during rebuilding

The reconstruction origin is derived from the average temporary position and
an orientation already chosen by the pair controller. It is not an instruction
to keep a particular corner fixed. Even in the source, a reconstructed anchor
can move upward relative to that corner's temporary prediction.

For a flat chosen orientation, consider temporary heights above the floor of
`[0, 100, 100, 100]` cm. Their average is 75 cm. Restoring a flat rigid shape at
that average puts all four anchors at 75 cm: the first rises 75 cm while the
other three descend 25 cm. Keeping the first at the floor with the same flat
orientation would instead put all four at zero, lowering the whole car by 75 cm
and changing the average motion. Changing orientation to retain a chosen corner
would instead replace the source pair controller's turn decision. Neither is
just a more accurate execution of the existing reconstruction rule.

An isolated test gets the same result from the original Java-shaped origin
formula and its corrected inverse. It does not invoke contact projection,
rendering, floor repair or an integration clock.

"Moved back upward" also needs a reference point. At the first saved-handoff
120 Hz update, the pending probe predicts about 19 cm of downward travel, but
the rebuilt anchor moves down only about 4 cm from its previous position. It is
higher than the temporary prediction; it did not jump upward from its previous
position in that update. Later updates can move it upward with the rising body.

## The actual compression window and causal order

For the frozen native handoff (roll 10 degrees, pitch 7 degrees), the relative
vertical channels of pairs 0–1 and 0–2 are about -165.60 and -199.20. With a
starting vertical edge component `d` and relative channel `u`, the free squared
length is `L² + 2*d*u*h + u²*h²`. Its minimum is at `h=-d/u`, and it returns to its
starting length at `h=-2*d/u`:

| Frozen pair prediction | Shortest span | Returns to starting span |
| --- | ---: | ---: |
| Lateral pair 0–1 | 6.52 ms | 13.04 ms |
| Longitudinal pair 0–2 | 5.95 ms | 11.91 ms |

A 120 Hz prediction ends at 8.33 ms, inside both compression windows. A source
prediction ends at 48.18 ms, after both pairs would stretch again. These are
frozen free-prediction curves, not persistent physical wheel paths: the next
actual update starts from the rebuilt pose. The window test independently
checks the roots against three-dimensional pair lengths.

Crucially, actual contacts run **before** angular response. In the identical
saved state, the source's first free prediction already crosses the floor;
the first fine prediction is still about 48 cm above it. The respective turn
calculations have not run when those decisions differ. An active phase test
checks the predicted points, reflection, absence of fine contact and unchanged
orientation through projection. Subsequent rotation can affect the next contact,
but cannot retroactively explain that first shorter prediction missing the floor.

Thus the compression-window difference is real and can change subsequent
settling. It does not establish an omitted angular multiplier as the cause of
the delayed rebound. The current evidence supports preserving reconstruction
and separating its expected loss of temporary deformation from any future
angular-clock adaptation. No runtime adjustment is made by this follow-up.

Validation for this follow-up: all 474 simulation unit tests pass, including the
three new focused checks. Strict all-target/all-feature simulation Clippy,
formatting and whitespace checks pass. Java and runtime physics remain unchanged.

## Modal motion audit: no missing roll–pitch term found

The next component investigation freezes the verified partial landing's physical
pose (roll 10°, pitch 7°) and vertical channels
`[109, -56.59578, -90.20001, -90.20001]`. The car is moved clear of all surfaces
to isolate free motion. The channel pattern is decomposed into common motion,
front/rear (pitch), left/right (roll) and diagonal deformation. Controls retain
the same common motion and pose while enabling pitch only, roll only, both
without diagonal deformation, or the full original pattern. "Pitch only" means
the roll channel pairs are equal, suppressing its response; it does not mean
changing the incoming bank angle to zero.

The diagnostic advances exactly one authored interval with 1, 6, 12 or 24
subdivisions, with both current physics options enabled. These are subdivisions,
not literal configured refresh rates. There are no contacts or inputs, and the
stored channels receive only common gravity.

Every step separates relative corner motion into:

```
relative_y(roll,pitch) =
    (keyx0 - mean(keyx))*sin(roll)*cos(pitch)
  - (keyz0 - mean(keyz))*sin(pitch)

pitch-only change: hold old roll, apply new pitch
roll-only change:  hold old pitch, apply new roll
cross term:       combined change minus those two changes
```

An active test independently computes that scalar expression and checks it
against the actual reconstructed point arrays. It also checks centroid
preservation, unchanged channels through reconstruction and the independent
relative free-travel equation. The scalar expression uses the same deterministic
lookup trigonometry so lookup interpolation is not mislabeled as a missing
Euler contribution.

All pitch/roll/cross contributions are present. The largest cross term in this
batch is about **0.021 cm**, much smaller than the discarded relative movement.
The large loss also occurs with a single active axis and no diagonal deformation.

### Measured transfer over one authored interval

All distances below are corner 0's movement **relative to the anchor centroid**,
not body translation or bounce heights. Common motion is preserved separately.

| Channel control | Free relative travel | Rebuilt relative travel, one step | Rebuilt relative travel, six subdivisions |
| --- | ---: | ---: | ---: |
| Common motion only | 0 cm | 0 cm | 0 cm |
| Pitch only | 58.20 cm | 1.73 cm | 8.91 cm |
| Roll only | 41.40 cm | 1.11 cm | 8.88 cm |
| Pitch + roll, no diagonal component | 99.60 cm | 2.84 cm | 17.87 cm |
| Original pattern | 141.00 cm | 12.49 cm | 16.76 cm |

For the single-axis one-step controls, the pair is stretched and Java's original
angular function returns exactly -1°. The current authored response does too.
The other axis is suppressed by its equal-channel guard. This is source behavior,
not a combined-axis omission introduced by the extension.

With six subdivisions, the pitch-only control enters the minimum-valued turn on
step three. In that step its relative prediction is 9.70 cm, while reconstruction
retains 0.29 cm. The roll-only control enters it on step four (6.90 cm predicted,
0.19 cm retained). These steps explicitly apply `1° * h`, not an unscaled degree.
The branch is a source angular heuristic; it is not a requirement to reproduce
the full channel gradient as a rigid rotation. Increasing its strength to retain
that motion would be a different response law.

### Actual pre-impact approach, without mixing in the impulse

The full-model high combined fall at 120 Hz now records endpoint channels,
free-probe travel, rigid-anchor travel, centroid travel and angular increments.
The **preceding contact-free step**, ending at 1116.67 ms, gives:

| Quantity, downward positive | Speed |
| --- | ---: |
| Incoming channel 0, interpreted in m/s | 53.388 m/s |
| Free probe's average step travel | 53.262 m/s |
| Mean incoming channels | 6.231 m/s |
| Anchor centroid's average step travel | 6.105 m/s |
| Rigid corner's average step travel | 6.702 m/s |

Both physical angular increments are -0.172956°, the minimum authored turn
scaled to this tick. The rigid corner's angular contribution is about 0.596 m/s
on top of centroid travel. The approximately 0.126 m/s endpoint/step-average
difference is the expected constant-gravity half-step term. The approximately
47.16 m/s difference between channel 0 and the mean channels persists across
this contact-free interval because common gravity does not change channel
differences. It is not missing translation or a second collision impulse.

These numbers compare a source response channel with finite-difference rigid
anchor movement; they are not a claim that the engine defines an instantaneous
physical-wheel incident velocity. They confirm the large mismatch **before**
the later contact and avoid measuring motion across the rebound itself.

### Scope of the result

No missing geometric cross term, sign or weak-turn duration multiplier was
identified in these controls. This does not establish the uniqueness of the
experimental nonlinear clock or qualify all angles, cars and contact types.
The source minimum-turn behavior and retained differential channels already
permit large discarded movement. The remaining boundary is how those channels
are subsequently used for contact prediction and impulses after the rigid
motion has retained much less of their travel. A replacement there would need
an explicit model rationale; this investigation adds no reconciliation, damping,
velocity cap, new Java-bug claim or runtime behavior change.

```sh
cargo test -p nfm-sim --lib rotation_transfer_tests -- --include-ignored
cargo test -p nfm-sim --lib report_landing_solver_layers -- --ignored
```

The modal report writes `nfm-post-impact-modal-transfer.csv` under the temporary
directory, recording every selected pair, shortening, minimum-valued turn and
motion component. The solver-layer report adds the pre-impact speed components
to its existing rows. Structural tests do not assert a desired retained-motion
fraction, rebound height or trajectory agreement across rates.


Validation for this modal follow-up: all 479 simulation unit tests and strict
all-target/all-feature simulation Clippy pass. The modal and expanded full-fall
reports run successfully. Only test/diagnostic code and documentation change;
runtime physics, option ownership and content fingerprints remain unchanged.


The [initial-contact compression follow-up](initial-landing-compression.md)
now isolates the strong-turn phase from identical post-impact state. It finds
more early pitch under subdivision, followed by a stretched-pair weak-turn phase;
it does not support a general lack-of-compression diagnosis or restore the
removed contact-model experiment.
