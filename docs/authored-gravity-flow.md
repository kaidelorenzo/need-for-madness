# Fractional flow of the authored gravity update

**Retired experiment:** the authored gravity interpolation was removed during the
[physical-state audit](physics-model.md). Current motion has no velocity offset.
The formulas, API names and results below describe the older revision, not
requirements for the current runtime. Reproduce them from the corresponding
source-control revision.

This experiment follows the [scheduled rough-road traction investigation](scheduled-rough-traction.md).
The subsequent [contact-rate correction](gravity-contact-velocity.md) completes
the velocity convention at impacts and stationary support. The measurements and
qualification below record the earlier position-only experiment.

It is part of `experimental_scaling`; disabling that setting preserves the
ordinary source-derived integration. Scheduled roughness remains independently
configurable.

## Why not add partial-wheel traction first?

The existing support query is now observable per wheel. It retains the same
geometric reaches, tracker envelopes, separating-motion rejection and early-exit
behavior as its previous boolean query. No traction rule changes in this refactor.

In the unchanged five-second, eight-seed scheduled grade-3 trajectory:

| Rate | Grip-enabled fraction | Mean supported-corner fraction | Supported-corner fraction with grip disabled |
| --- | ---: | ---: | ---: |
| 21 Hz | 23.57% | 47.62% | 26.19% |
| 120 Hz | 14.35% | 26.25% | 12.38% |
| 240 Hz | 13.85% | 23.27% | 9.65% |

These are geometrically eligible, non-separating probes, including speculative
contact reaches; they are not measured tyre loads. The last two columns count
corner-time divided by four times total car-time. A per-wheel force model would
change feedback and thus change the trajectory. In particular, there is more
unused partial contact at 21 Hz, so enabling all of it is not an established fix
for the rate discrepancy. No new partial-contact force is introduced here.

## Preserve a discrete map, rather than fit a bounce

Java's gravity/translation map for one authored update is:

```
v_next = v + g
y_next = y + v_next
```

Here `g = 7` and downward is positive. Simply doing this at a fractional elapsed
update `h` gives `v_next = v + g*h`, followed by `y_next = y + v_next*h`.
Composing many such semi-implicit steps changes the trajectory relative to one
source update: the coarse map has an additional half-update gravity drift.
Small upward kicks can therefore produce hops only at the finer rate.

The simple constant-acceleration flow that agrees with the authored map is:

```
v(h) = v + g*h
y(h) = y + v*h + g*h*(h+1)/2
```

Composing steps of duration `h` and `k` gives the same position and stored
velocity as one step of duration `h+k`, in flight without other interactions.
At `h=1`, it is exactly the source kick-then-drift map. This is a deliberate
choice to preserve the source trajectory, not a claim that it is the only
physically correct interpretation of the original velocity field. A midpoint
integrator with ordinary instantaneous velocity would choose a different native
trajectory.

The implementation retains the source gravity increment and adds
`g*h*(1-h)/2` to the existing displacement. That coefficient follows from the
map; it is not selected from a speed, bounce-height or car-specific measurement.
No force, restitution multiplier, contact threshold, kick strength or roughness
cadence is changed. It applies to all experimental gravity motion, not just
rough ground or a particular landing.

Rigid collision prediction sometimes reconstructs wheel rates from the fitted
point displacements. It must subtract the interpolation offset before dividing
by `h`; otherwise the position convention would create additional velocity on
each update. The contact solver continues to receive rates in their original
source convention. Contacts, grip and impulses interrupt free flight, so exact
subdivision equivalence is not claimed for an entire race.

## Narrow checks and results

New production-solver tests verify:

- Native gravity samples agree after dividing an update into 2/4/8/16 steps,
  across upward, stationary and downward initial velocities over 16 intervals.
- Configured 20/21/60/120/240 Hz free flight follows the derived authored curve.
- Rigid prediction does not turn the extra displacement into stored velocity.
- Per-wheel support distinguishes approaching, resting, separating and distant
  corners without changing the boolean support decision.

The orientation-independent free-fall regression now checks this authored curve
with its original tolerances. The separating-patch penetration regression starts
from the actual saved partial-contact pose and wheel rates, instead of requiring
a changed integrator to revisit that state during a three-second landing. Its
penetration limit and replay assertion remain unchanged. The ordered rough-burst
regression explicitly disables scheduling: it tests every-update assignments,
whereas the game now defaults to scheduled groups.

The controlled all-wheel upward kick of 12 produces a peak of about 5.16 cm at
120 Hz, previously 9.26 cm. The independent Java reference records 5 cm. A kick
of 6 produces about 0.45 cm at 120 Hz, previously 2.06 cm; Java's coarse samples
record no rise. Fine interpolation can still resolve an apex between authored
samples, which is expected.

On scheduled grade-3 ground, five seconds from rest over eight seeds:

| Rate | Before physical speed | After | Before grip-enabled fraction | After |
| --- | ---: | ---: | ---: | ---: |
| 21 Hz | 198.86 | 198.64 | 23.57% | 23.69% |
| 120 Hz | 156.23 | 177.34 | 14.35% | 18.71% |
| 240 Hz | 158.18 | 178.98 | 13.85% | 18.13% |

Those are observations of coupled contact feedback, not acceptance targets or
proof that all rough-road differences are resolved. The source fixtures and the
native-update equivalence remain separate checks.

## Broader qualification

The 20,208-row landing/ramp matrix has identical Java and ordinary-path rows
before and after this change. Its 9,024 experimental rows have zero motion alarms
and zero nonfinite states in both runs. Penetration above 0.1 cm occurs in 7,558
experimental rows, previously 7,456; this remains an investigation rather than
an endpoint to tune. The matrix's existing neutral-slanted rebound classifier
still fails at 21 Hz.

The default-feature simulation unit suite retains 13 pre-existing failures after
fixing the ordered-burst test's stale default assumption; with `legacy-oracle`,
217 pass and 14 pre-existing failures remain (including an older AI behavior
scenario, independently reproduced before this change). The broader landing sweep retains
six pre-existing failures and gains a failing 59 Hz side-landing outward-rebound
check. A bounded trace shows that the old path raised the model origin by about
0.69 cm in its first unsupported update after impact. The new path moves the
origin downward on that update; it still has three unsupported updates, so this
is not a car permanently acquiring ground contact. The original assertion is
not weakened or skipped.

The next question is the consistency of contact response with the gravity-flow
velocity convention. A small negative stored source rate can correspond to net
downward displacement in the following interval. The contact response still uses
source rates, while position includes the native gravity drift. Analyze those
conventions together rather than tuning restitution to recover a particular
sub-centimeter rise. The free-flight subdivision proof does not resolve this
contact/rebound interaction.
The gravity change should not be presented as completed landing parity.

The baseline canonical replay now explicitly disables both experiments. Its
expected digest includes the roughness-phase snapshot field introduced earlier;
the old golden value had not been updated for that field. Source reference and
same-input rollback checks remain strict.

All peers must use matching builds: content fingerprint v52 / protocol 99.

## Reproduce

```sh
cargo test -p nfm-sim --lib gravity_tests
cargo test -p nfm-sim --lib report_partial_support_opportunities -- --ignored --nocapture
cargo test -p nfm-sim --lib rough_diagnostics::scheduled -- --include-ignored --nocapture
cargo test -p nfm-sim --features legacy-oracle --test physics
```
