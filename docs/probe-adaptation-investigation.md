# Probe adaptation before adding a new solver model

The [candidate-diligence follow-up](probe-candidate-diligence.md) adds steering,
wall/platform and replay controls, compares frame transport and actual-probe
angular geometry, and reviews channel reconciliation and rigid-body alternatives.
It keeps all candidate behavior test-only.

This follows the [bounded-history study](probe-reset-clock-investigation.md).
All interventions remain test-only, compression-only controls. Runtime physics,
defaults, agreement (v107 / wire 146), network state and production dependencies
are unchanged.

## What could be missing?

The predictor starts with rigid corners, adds common horizontal travel and
independent vertical travel, resolves contact, then reconstructs a rigid body.
The individual channels survive reconstruction; individual probe positions do
not. Previous component checks establish the units of travel and gravity and
the exact inverse's centroid contract. The independent Java phase fixture also
reproduces a downward free probe being rebuilt upward without a velocity reset.

This follow-up did not find an omitted multiplier in probe travel. It does not
prove that every part of the angular adaptation is correct. In particular,
normalizing squared shortening and integrating its nonlinear angular response
remains an explicit experimental interpretation of Java's finite update.

To distinguish lost angular motion from other deformation, split the centered
reconstruction residual `d_i` at the rebuilt rigid corners `r_i`:

```
omega = argmin sum_i |omega cross r_i - d_i|²
angular_residual_i = omega cross r_i
deformation_i = d_i - angular_residual_i
```

The test helper solves the three-dimensional normal equations in f64. This is a
linear tangent projection for diagnosis, not a replacement pose fit, angular
impulse or production rigid-body solver. Its remainder is orthogonal to all
infinitesimal rigid rotations. It includes axial strain and nonplanar warp;
calling all of it "missing rotation" would be incorrect. Finite rotation also
has second-order components outside this tangent space.

## Same state, different step sizes

Use naturally reached saved states after three initial reflections, translate
them away from the floor, and verify no projection or contact velocity change.
At 120 Hz, the pending corner's movement budget is:

| Saved state | Free travel | Rebuilt travel | Angular-tangent residual | Nonrigid remainder |
| --- | ---: | ---: | ---: | ---: |
| 75 cm fall | +129.5 | −7.0 | +93.5 | +43.0 |
| 20 m fall | +196.1 | −1.1 | +128.0 | +69.2 |

All entries are centimetres per elapsed authored update, positive downward.
The residual columns are **linear displacement rates**, not angular velocities
or evidence of a missing force. Rounding accounts for small sum differences.
The nonrigid remainder stays approximately 43/70 across 20–240 Hz in these
same-state controls. The angular response does vary: the smaller state's two
axes remain in the source weak branch through 120 Hz, while one becomes strongly
compressive at 240 Hz. The larger state's response also grows under subdivision.
This is consistent with the earlier [compression-clock analysis](compression-clock-factors.md),
not a new finding of a missing time factor.

Multiplying every probe's travel to overcome the rigid rebuild would also
multiply common descent, alter first-contact time and change source-rate travel.
The residual is not a uniform timestep error. A different angular law could
retain more of its representable part, but no rotation can preserve the entire
four-corner deformation. That does not rule out a better angular extension; it
does rule out treating all discarded movement as insufficient angular amplitude.

## Component interventions

Carry only one residual component using the same six-update reset policy as the
prior study. All source movement, angular response and restitution remain active.
This changes collision-probe starts, not the physical body's angular increment.

| Whole fall at 120 Hz | Retained component | Last initial reflection after first contact | Mean-channel rises |
| --- | --- | --- | --- |
| 75 cm | None | 408 ms | 2 |
| 75 cm | Full residual | 125–158 ms | 1 in every phase |
| 75 cm | Angular tangent only | 317–383 ms | 2 in every phase |
| 75 cm | Nonrigid remainder only | 233–267 ms | 1 in every phase |
| 20 m | None | 550 ms | 2 |
| 20 m | Full residual | 67–92 ms | 1 in every phase |
| 20 m | Angular tangent only | 75–108 ms | 1 in every phase |
| 20 m | Nonrigid remainder only | 142–192 ms | 1 in every phase |

Both components affect contact timing. No single component consistently provides
the full benefit. These ablations do not prove that every possible angular-only
model fails: retaining angular residual in probes is different from rotating the
car by that amount. They do show that the full-history result is not simply a
measurement of "correct rotation restored."

Continuous component carry also drifts in the one-second unsupported control:
about 32 m for the angular tangent and 16 m for the deformation remainder, versus
47 m for full carry. Removing one component does not establish a stable general
probe lifetime. Six-update nonrigid-only carry stays upright in the 36 ramp
controls but reaches about 44 degrees roll and 54 degrees pitch, versus about
30/33 for full carry. Smaller state is not automatically gentler handling.

## A simpler alternative to periodic resets

Test treating source regeneration as an explicit relaxation step instead of
introducing a second clock:

```
h = elapsed time in authored updates
next_probe_start = current_rigid + max(0, 1-h) * previous_centered_residual
```

At exactly `h=1`, no residual is applied: this is exactly the original fresh-probe
boundary. At smaller steps, discarded motion is removed gradually instead of
being lost in full on every fine tick or cleared at a periodic phase boundary.
There is no phase, landing age, fourth-wheel condition or fitted strength. This
still introduces persistent probe geometry; it is not a state-free correction.

The interpretation is an explicit-Euler relaxation over one authored update.
For fixed relative-motion forcing, residual follows a contractive recurrence
when `0<h<1`, unlike indefinite accumulation. **Java's immediate regeneration
does not uniquely imply this relaxation law.** An exact zero-retention source
projection has no finite exponential relaxation constant. Choosing to interpret
that projection as a coarse relaxation step is an intentional numerical model
change, not a proven missing conversion or Java bug fix.

Full-residual relaxation gives:

| Physics rate | 75 cm fall: delay / rise | 20 m fall: delay / rise |
| --- | --- | --- |
| 21 Hz | 95 ms / 275 cm | 95 ms / 844 cm |
| 60 Hz | 150 ms / 220 cm | 67 ms / 747 cm |
| 120 Hz | 158 ms / 205 cm | 83 ms / 656 cm |
| 240 Hz | 158 ms / 201 cm | 88 ms / 616 cm |

Both saved cases have one mean-channel rise at every tested rate. Height still
varies; no impulse gain was adjusted to fit it. The 721-case 120 Hz matrix has
12 multiple-rise cases and zero existing motion alarms, compared with 249/0 for
fresh probes, 22–53/0 for periodic six-update resets, and 95/54 for continuous
carry. Multiple rises are descriptive, not an error count or optimization target.

All 24 throttle-only ramp approaches at 21/60/120/240 Hz remain upright. Maximum
roll is about 29–30 degrees; maximum pitch ranges about 29–38 degrees. The
one-second unsupported control has about 226 cm maximum full residual, rather
than continuous carry's 47 m, with no contacts or angular difference from the
baseline body and less than 0.01 cm body-origin difference. That retained shape
is still substantial and needs real geometry-boundary checks.

## Recommendation and open boundaries

Keep auditing angular adaptation where independent component evidence points to
it; do not assume probe history is necessary because a counterfactual helps.
The current evidence provides no justified simple travel multiplier. A purely
geometric replacement angular law would be a different handling model, as the
earlier motion/stretch experiments already demonstrated.

If pursuing retained probes, source-step relaxation is a cleaner candidate than
the periodic reset clock: no extra scheduling phase, gradual removal and an
exact fresh-probe boundary at one authored update. Its full residual performs
more consistently here than either filtered component alone. It still needs
steering-frame transport, wall-sweep previous geometry, platform-edge tests,
repair/teleport/support-offset resets, and deterministic snapshot/hash state.
The prototype remains single-car and world-aligned. None of these reports
qualifies multiplayer, AI behavior or production collision continuity.

## Reproduction and verification

```sh
cargo test -p nfm-sim --all-features --lib probe_modes
cargo test -p nfm-sim --all-features --lib probe_history_every_tick_reset
cargo test -p nfm-sim --all-features --lib report_probe_history_components -- --ignored
cargo test -p nfm-sim --all-features --lib report_probe_component -- --ignored
cargo test -p nfm-sim --all-features --lib relaxed_probe -- --ignored
cargo test -p nfm-sim --all-features
cargo clippy -p nfm-sim --all-targets --all-features -- -D warnings
```

Reports write `nfm-probe-history-components.csv`,
`nfm-probe-component-loss-rates.csv`, `nfm-probe-components-*-{flight,ramps}.csv`,
`nfm-probe-relaxed-rates.csv`, `nfm-probe-relaxed-rate-ramps.csv` and
`nfm-probe-grid-relaxed.csv` under the temporary directory.

Active component tests verify angular tangents, rejection of axial/diagonal
strain, orthogonal completeness, and invariance under orientation and origin
changes. The snapshot control also checks exact fresh-probe behavior for a whole
authored relaxation step. All 656 active unit and 36 integration tests pass,
with 165 ignored; strict simulation Clippy passes. Explicit reports above pass.
A broader exploratory `probe_ --include-ignored` invocation also executed the
already documented, deliberately ignored diagonal-stretch failure. It still
fails for the unchanged stretch response; its threshold and ignored status were
not changed to make this investigation pass.
