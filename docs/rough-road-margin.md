# Testing a timestep-scaled contact margin

Baseline: `ae7fae1`, protocol 43. **No production physics change was adopted.**
This tests the simple margin proposal from the [single-burst investigation](rough-road-cycle.md).
Closer agreement with a source trajectory is evidence to examine, not a sufficient
reason to change a formula. Existing rough-road release remains provisional too.

## Hypothesis and variants

Java captures wheel points above `surface - 5` and projects them to the surface,
even when their velocities point away from it. This is not just a collision
detection tolerance: the projection can erase upward movement. At smaller
timesteps a fixed margin captures more kicks because they move less each step.

The candidate interprets the margin as an allowance for movement **per authored
update**, using `5 * d`, where `d = authored_hz / configured_hz`. That interpretation
is a hypothesis; Java does not label the constant as a time-dependent quantity.

| Measurement label | Margin | Capture of separating points within margin |
| --- | --- | --- |
| `current` | 5 cm | Java on ordinary ground; released on configured rough ground |
| `fixed_java` | 5 cm | Java on all horizontal contacts |
| `scaled_java` | `5 * d` cm | Java on all horizontal contacts |
| `scaled_release` | `5 * d` cm | Current release rule |
| `scaled_java_rough` | `5 * d` on rough ground, otherwise 5 cm | Java on all horizontal contacts |
| `scaled_release_rough` | `5 * d` on rough ground, otherwise 5 cm | Current release rule |

The last two are exclusion experiments to distinguish effects on rough roads
from changes to ordinary driving and landings. They are not proposed permanent
surface-specific fixes. Both global-ground and elevated-horizontal-tracker call
sites receive the same variant; slope/wall responses are unchanged. At `d == 1`
all variants retain the source rule and margin.

## Measurements

The real movement solver runs one-wheel, diagonal and uniform upward kicks of
6/12/20/32/40/80 authored velocity units, on ordinary and grade-3 rough ground.
Each case starts flat at forward speed 200 with full support and held throttle.
Subsequent random bursts are suppressed, isolating contact/grip behavior.
Source and configured 20/21/59/120/144/240 Hz clocks run for exactly 16 authored
intervals (770.909 ms), clipping only the last measurement step. Peak body rise
and angle are sampled after each update, so coarse clocks can miss extrema.
`hz = 0` labels source execution, not a supported game setting.

We also rerun the existing three real asymmetric burst cases, five-second
eight-seed rough-road ensembles for grades 3/4, nine-pose short landing reports,
and the non-ignored simulation library suite for each variant. The synthetic
kicks and asymmetric cycles isolate motion; the ensembles run the full simulation.

Raw data:

- [1,512 controlled kick cases](measurements/rough-road-margin-kicks-2026-10-21.csv)
- [126 single-burst cycle endpoints](measurements/rough-road-margin-cycles-2026-10-21.csv)
- [72 full-simulation ensemble summaries](measurements/rough-road-margin-feedback-2026-10-21.csv)

The retained ensemble rows keep normal power decay and speed reconciliation.
Cycle endpoints are at 16 authored intervals; earlier investigation data retains
the current/fixed-margin shorter windows. `-1` means an event was not observed.

### Scaling allows a bump but does not preserve its response

For a uniform upward kick of 32 on grade-3 ground:

| Clock/rule | Peak body rise (cm) | First full-support return (ms) | Final forward wheel velocity |
| --- | ---: | ---: | ---: |
| Source, all rules | 25.00 | 192.73 | 242.00 |
| 20 Hz, current | 25.81 | 200.00 | 242.29 |
| 120 Hz, current | 45.38 | 341.67 | 225.86 |
| 120 Hz, fixed Java | 0.00 | never lost support | 240.05 |
| 120 Hz, scaled Java | 45.38 | 350.00 | 225.43 |
| 240 Hz, current | 51.34 | 362.50 | 223.06 |
| 240 Hz, scaled Java | 51.34 | 370.83 | 222.54 |

The scaled margin prevents fixed-margin capture from swallowing this kick, but
does not remove the high-rate excess rise or delayed traction recovery. Retaining
the separating-point release produces almost the same result for this kick.

For actual asymmetric seed 0 at 120 Hz, current and both scaled rules return to
full support at 225 ms with forward wheel velocity 234.416. Source returns at
144.545 ms and reaches 244. Scaling therefore does not address this contact cycle's
main deficit. Fixed Java keeps support throughout, hiding it by capturing the bump.

Weak kicks also expose branch sensitivity: a diagonal kick of 12 produces a
3 cm rise in source execution, 2.53 cm at configured 20 Hz with the current rule,
but **no rise** at 20 Hz with the scaled margin. The slightly wider margin at
20 Hz changes acquisition. A successful strong-kick example would miss this.

### Repeated roughness does not improve

Mean horizontal wheel velocity over five seconds, eight seeds:

| Rule | Grade 3, 20 / 120 Hz | Grade 4, 20 / 120 Hz |
| --- | ---: | ---: |
| Current | 184.51 / 109.01 | 165.67 / 87.26 |
| Fixed Java | 188.82 / 133.38 | 163.34 / 103.19 |
| Scaled Java | 188.12 / 107.50 | 166.12 / 85.53 |
| Scaled with release | 187.14 / 102.64 | 163.52 / 83.33 |

Rough-only variants give the same ensemble values as their global counterparts
because these tracks contain only the selected rough surface. None resolves the
physical speed deficit. Fixed Java's better speed is insufficient evidence of a
better ride: the controlled kicks show it can absorb the motion entirely.

### Other behavior changes

Ordinary flat driving and the nine-pose eventual landing-settling checks pass
for all variants. Average short-landing position error against source is 29.53 cm
at 120 Hz with the current rule and 29.81 cm with global scaling; at 240 Hz it is
32.06 versus 32.97 cm. These aggregate errors are descriptive, not acceptance limits.

The 104 non-ignored library tests pass with the current and rough-only variants.
Fixed Java fails the existing requirement that rough-road bumps remain observable.
Both globally scaled variants fail three checks:

- A mixed-angle AI landing loses more forward speed than its existing limit.
- The half-pipe case at 120 Hz fails to climb (height about -179, distance -19
  authored units).
- A stage-26 jump changes its recorded 59 Hz landing position by about 68 cm
  over roughly 414 m (0.16%). This recorded-output mismatch alone does **not**
  demonstrate a meaningful gameplay regression.

Passing the rough-only checks does not qualify a physics adaptation, just as
failing a recorded endpoint does not automatically refute it.

## Interpretation

Follow-up: [grip and support purposes](grip-and-support.md) separates the controller's
traction and vertical-settling roles and checks contact stability at edge poses.

Scaling this margin is **not established as a justified time conversion**.
It replaces the fixed-margin escape threshold
`5 / d + 3.5 * (d + 1)` with `5 + 3.5 * (d + 1)`. The high-rate divergence is
reduced in that particular threshold, but this still is not an invariant contact
rule and says nothing by itself about the subsequent grip/contact composition.

The controlled uniform kick makes the remaining mechanism especially clear.
The previous-support latch permits one grip update before losing support. Source
execution gets roughly 20 units of vertical grip in that update; 120 Hz gets
roughly 3.46. Once support is lost, that grip stops. Rate-scaling grip is sensible
for sustained contact, but a different duration under this sampled gate changes
the total impulse before flight. Moving the contact boundary does not fix that.
This does not establish which replacement, if any, is best for gameplay.

Keep the production baseline for now. Further work should explain the interaction
between previous support, vertical grip and contact acquisition before adding a
correction. Do not tune the margin, kick strength or traction bonus against these
tables. In particular, the existing rough-only separating-point exception should
remain explicitly unqualified rather than becoming the presumed correct reference.

## Reproduction

```sh
cargo test -p nfm-sim --all-features --lib report_contact_margin_kicks -- --ignored --nocapture --test-threads=1
cargo test -p nfm-sim --all-features --lib rough_diagnostics -- --ignored --nocapture --test-threads=1
cargo test -p nfm-sim --all-features --lib report_short_landing_rates -- --ignored --nocapture
cargo test -p nfm-sim --all-features --lib
```

The committed diagnostic runs the current production rule. To reproduce each
alternative temporarily, pass an extra margin scale to `touches_horizontal_surface`
at its two call sites in `legacy_physics/movement.rs`; replace
`surface - 5.0` with `surface - 5.0 * margin_scale`. Use `d` everywhere for global
scaling, or `d` only for skid grades 3/4 for the exclusion. For Java capture, pass
`true` instead of each call site's existing `source_skin` expression. Restore the
file after each experiment. No test-only switches were added to the production
solver, and all temporary solver changes were removed before final verification.

Final unchanged-baseline verification: all 137 simulation tests pass (11 optional
diagnostics ignored), all six rough-road diagnostics pass when explicitly run,
and strict simulation-crate Clippy plus workspace formatting checks pass. The
reports assert finite execution, not qualified cross-rate gameplay equivalence.
