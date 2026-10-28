# Landing comparison matrix

The broader comparison confirms that high-rate landing differences are not
confined to the original side-drop fixture. It also separates bounce-height
differences from actual unstable motion. No production physics changed in this
initial matrix investigation. The subsequent [contact-direction fix](contact-rotation-direction.md)
resolves the two saved motion regressions and reports the broader before/after results.

## Coverage and reproduction

The controlled set contains 2,160 Java cases: Tornado Shark, La Vita Crab,
Stretch Nimi and MASHEEN; ten upright, tilted, side, roof and vertical poses;
three initial downward speeds; three initial surface clearances; and flat,
rough, sloped and finite raised-edge contacts. Flat cases run with and without
forward speed. Original model wheel anchors and handling records are used.

Each case runs through the actual Rust simulation and rollback boundary at
21/60/120/240 Hz with experimental scaling off and on. Another 768 runtime
cases drive the real `ramp30` and `dhilo15` table-ramp models, varying car,
speed, approach offset and approach phase. Including Java, the report has
20,208 rows. Simulation seed is 0 throughout.

```sh
# Regenerate/check Java fixtures using the pinned decompilation.
cargo run -p nfm-tools -- oracle

# Check all 2,160 source-schedule cases against those Java observations.
cargo test -p nfm-sim source_controlled_landing_matrix_matches_java

# Descriptive full matrix; writes TSV and a grouped Markdown summary in /tmp.
cargo test -p nfm-content --test landing_matrix report_landing_comparison_matrix -- --ignored --nocapture

# Small saved motion reproducers (currently fail at 120 and 240 Hz).
cargo test -p nfm-content --test landing_matrix

# First motion-alarm history for the saved coupled-axis landing.
cargo test -p nfm-content --test landing_matrix trace_combined_landing_alarm -- --ignored --nocapture
```

Set `NFM_LANDING_REPORT` to change the TSV destination. The Markdown summary
uses the same path with `.md`. The large runtime table is generated locally,
not stored as a repository fixture.

## Consistent patterns

Existing motion alarms, rather than Java endpoint differences, flag the
following experimental runs. A count is a scenario's first alarm, not a count
of individual bad ticks.

| Set | Cases per rate | 21 Hz | 60 Hz | 120 Hz | 240 Hz |
|---|---:|---:|---:|---:|---:|
| Controlled contacts | 2,160 | 0 | 116 | 205 | 331 |
| Authored ramps | 96 | 0 | 3 | 25 | 37 |

The ordinary path also has many high-rate alarms: 385/2,160 controlled cases
and 45/96 authored-ramp cases at 120 Hz. Experimental scaling improves some
outcomes but has not resolved the general contact instability.

At 120 Hz, experimental controlled-contact alarms occur in all four cars:
31 Tornado, 24 Crab, 46 Nimi and 104 MASHEEN cases, out of 540 each. Raised
edge contacts account for 112 of the 205 alarms. Flat tilted landings also
fail, so this is not exclusively a finite-platform problem. Most first alarms
across both paths are rapid uncommanded inversions.

Smaller steps help a different problem: maximum measured in-envelope slope
penetration falls from roughly 22.6 m at 21 Hz to 33 cm at 120 Hz and 19 cm at
240 Hz in the experimental set. The Java set also has deep coarse-step slope
penetration. These are deliberately extreme drops onto an isolated plane;
they demonstrate missed collision windows, not typical race-track depths.
They should not be addressed with the same adjustment as escalating rotation.

All 18,048 runtime observations remained finite. That does not imply acceptable
motion: neither repeated flips nor penetration needs NaNs to occur.

## A small independent reproducer

Tornado starts at pitch 25 degrees, roll 40 degrees, downward speed 80 source
units, 75 units of normal clearance, no forward speed, and neutral input on
flat ground. It has no imposed initial angular motion.

| Path | Peak minimum-probe clearance | Physical roll travel | Physical pitch travel | Contact runs in observation |
|---|---:|---:|---:|---:|
| Java source | 82.94 cm | 50.00 degrees | 36.00 degrees | 2 |
| Experimental 21 Hz | 81.35 cm | 53.96 degrees | 39.36 degrees | 2 |
| Experimental 60 Hz | 62.14 cm | 61.41 degrees | 41.63 degrees | 4 |
| Experimental 120 Hz | 31.91 cm | 401.53 degrees | 641.72 degrees | 7 |
| Experimental 240 Hz | 38.37 cm | 45.60 degrees | 30.78 degrees | 8 |

Travel and clearance stop at the first completed rebound; contact runs cover
three seconds. The apparently modest 240 Hz first-rebound travel therefore
hides a later failure: the saved motion trace catches an uncommanded inversion
within 125 ms. Immediately before that inversion, pitch and roll deviations
approximately double on successive supported ticks. At 120 Hz, cumulative
first-rebound rotation already exceeds a full turn on both axes.

The two active regression tests originally retained these separate failures;
they now pass with the [contact-direction fix](contact-rotation-direction.md). Their motion
checks do not require matching Java's bounce height. The trace points to a
contact/rotation feedback problem; it does not yet prove which equation is
responsible. The staged follow-up isolated this growth across
projection, pair compression, orientation reconstruction and the next tick's
support geometry. The full matrix remains a check against fitting one landing.

## Measurement limits

- Java uses extracted original movement plus original stunt/recovery logic.
  All 2,160 cases match the Rust source schedule's 24 recorded metrics within
  the documented test tolerances. This validates this harness, not all physics.
- The Java/source-control cases omit deformation panels; public-runtime cases
  retain real panels and damage. Source cadence is `1100/53` Hz, not exactly
  21 Hz. Source runs 63 updates, runtime runs three seconds.
- Peak clearance is the minimum support-probe distance to the arrival plane,
  not center-of-mass height. It is only a first-rebound result when `returned`
  is true. Otherwise it covers the remaining observation window.
- Travel sums wrapped absolute Euler increments separately for pitch and roll.
  Motion alarms also inspect orientation, so Euler travel is not treated as
  a complete measure of physical rotation.
- A first rebound completes only after all probes have had upward velocity,
  support has been lost, and contact returns. Some trajectories do not qualify.
- Penetration checks reconstructed support probes inside tracker collision
  envelopes and against the base floor. They can miss tunneling outside an
  envelope, and do not measure rendered-body intersections. A point below a
  finite platform is not automatically counted as penetrating its top.
- Raw maximum angular steps can include intentional automatic self-righting.
  Existing motion alarms exempt that mechanic; raw maxima alone are not bugs.
- Rough-ground results use one seed; authored ramps have no independent Java
  whole-ramp reference here. Cases that never launch or land are labeled rather
  than silently counted as successful bounces.
- Initial clearances vary contact phase and also change impact speed. They are
  not identical-impact-velocity experiments. No Java range is a hard acceptance
  band for other tick rates.

## Verification

The Java oracle and the 2,160-case source comparison pass. Clippy passes for
the changed Rust test targets. The new test target has four passing helper
tests, two ignored diagnostic reports, and two saved motion regressions
that exposed high-rate behavior. Both pass after the contact-direction fix. The existing landing sweep remains
at seven passing, six failing, two ignored tests. No thresholds were relaxed.

The later [authored angular-rate investigation](authored-angular-rate.md) records
the current free-response change, improved isolated rotation and bounce, and
worse penetration/recovery across this matrix. Earlier tables remain historical.
