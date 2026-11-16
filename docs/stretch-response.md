# Extending negative compression

**Current v107 calculation:** the [shared strain-response follow-up](unified-wheel-strain.md)
uses the reciprocal-length curve and compression clock to choose strength.
The free-travel calculation below now supplies a geometric/contact limit.
Historical measurements below describe the preceding model, unless noted otherwise.

The latest [rotation playtest investigation](stretch-rotation-investigation.md)
reproduces excessive turning with the optional response. Its diagnostic candidate
was not adopted; the default remains enabled for the requested comparison.

**Restored and enabled by default for playtesting.** The user explicitly chose
this comparison after clarifying that normal menu play had never enabled it.
Set `[race] wheel_rotation = "compression"` for the original compression path.
The implementation uses the later free-motion correction described below;
the separating-car-contact guard remains withdrawn. Historical measurements
below are not a claim that all remaining issues are resolved.

`[race] wheel_rotation = "compression_with_stretch"` keeps the existing
compression response and extends only its negative domain. The default is now
`"compression_with_stretch"`. This supersedes the transverse-only `"motion"` experiment;
that value is removed rather than retained as a compatibility mode. Race
agreement is v107 and wire protocol is 146. The
[contact-projection follow-up](stretch-contact-projection.md) restricts the
additional free turn when contact removes its underlying movement. The historical
measurements below precede that correction.

```sh
cargo run --release -p nfm-game -- examples/races/compression-stretch.toml
```

## The retained geometric/contact limit (v106 calculation)

The rule lives inside the existing four wheel-pair calculations, before their
strongest-pair arbitration:

1. Calculate the original signed compression candidate, including its equality
   guard, minimum response, enabled direction repair and timestep adaptation.
2. Keep it unchanged when the raw compression scalar is nonnegative.
3. When the scalar is negative, calculate a signed turn from the transverse
   free movement beyond the pair's original rigid length. Use it only if stronger
   than the existing minimum.
   Otherwise retain the original response.

For the ordinary source path, the scalar is `1 − length² / rest_length²`.
The experimental path uses its existing normalized squared-shortening scalar,
exactly the value passed to the compression curve before clamping. The extension
does not invent a different clock or classify the pair using a different scalar.
Zero, including negative zero, stays on the existing response.

The geometric part must not count an earlier compressed portion of the same
predictor. Let `d = r' − r`, where `r` is the initial rigid edge and `r'` is the
free predictor before contact projection. Solve `|r + f d|² = |r|²`:

- If `2 r·d + d·d <= 0`, the endpoint has not passed the original length, so
  there is no stretching contribution.
- If `r·d >= 0`, the predictor expands immediately and `f = 0`.
- Otherwise the nonzero crossing is `f = −2 r·d / (d·d)`; the endpoint condition
  guarantees that it lies inside the predictor.

Measure only `d_stretch = (1 − f) d`, about the original rigid tangent
`t = a × r`, using `atan2(d_stretch · t, t · t)`. The body has not been rotated
to the deformed crossing edge; using that edge as a new lever could amplify
motion by shortening the lever along an unrelated axis. A component reproduction
checks this explicitly.

This is a geometric portion of a temporary edge deformation, not an impact time
or a new substep. Pure axial stretching cannot invent a half-turn. Actual travel
already includes time, so the extension receives no second elapsed-time multiplier.

The first implementation gated on negative compression at the endpoint but
measured **all** transverse travel. A component reproduction exposed a finite
jump when a predictor contracted, crossed alignment and only just exceeded its
original length. Restricting the measurement to the stretched portion removes
that double counting. No tolerance, angle cap or fitted gain is involved.

The subsequent implementation also included contact projection in the added
stretch turn. A component reproduction exposes the problem: uniform incoming
wheel motion plus one positional correction produces about 47.7° on both axes
instead of the existing one-degree minimum, although that predictor had no
relative free motion. The current response uses
the free edge for its added turn. The existing source compression/contact rule
still handles projection; this correction changes only the optional response.
It is an extension error, not a newly claimed Java defect.

This is not a sum of two angular corrections applied everywhere. In the source
formula the negative domain has no compression angle, only the weak minimum.
The extension supplies a useful turn there while preserving that minimum as a
floor. It does not reinterpret tension as a spring force.

There are no new wheel positions, channels, timers, dynamic snapshot fields,
impact-grouping rules or landing-state gates. Wheel restitution and impulses,
rigid reconstruction, ground/air control, body following and other enabled
repairs retain their existing code. The optional rule is distributed with race
settings and used by full-physics forecasts.

Keeping a positive pair response unchanged does not make whole trajectories
identical: an earlier stretched pair can change the pose, so subsequent impacts
encounter different geometry and the existing angle-dependent restitution.

## Component and recovery checks

Component tests cover both ordinary and adapted paths. A pose/rate/velocity and
projection sweep compares every observed nonnegative-compression pair against
the existing response, **bit for bit**. The additional trace contribution must
be zero there and can be nonzero only for negative strain. Tests also cover the
minimum response, exact zero, equal channels and actual-travel timestep scaling.

The two exact-side/nose recovery regressions introduced during the previous
qualification now pass and are active tests. The six-second sweep over 85°, 89°,
90°, 91° and 95°, both axes, three headings and 21/120/240 Hz settles upright in
**90/90 cases with either compression or compression-with-stretch**. The old
transverse-only model settled in 72/90: all eighteen exact-90° cases failed.
No special angle nudge was added; retaining compression restores its escape.

## Recorded rebounds

At 120 Hz both saved combined-angle falls change from two separated upward
reversals to one. These observations use neutral controls and Tornado Shark:

| Case | Compression | Compression with stretch |
| --- | --- | --- |
| 75 cm start: final initial reflection after first contact | 408 ms | 125 ms |
| 75 cm start: recorded centroid rise | 0.53 m | 3.21 m |
| 20 m start: final initial reflection after first contact | 550 ms | 92 ms |
| 20 m start: recorded centroid rise | 1.79 m | 8.00 m |

The corresponding Java rise observations are approximately 3.1 m and 9.7 m.
Restitution strength was not tuned to obtain these numbers. The recorded rise
metric uses the centroid at the first upward mean-channel sample as its origin;
the plot instead uses the lowest centroid in its displayed window. These zeros
can differ in a multi-rise response.

The [earlier paired trajectories](stretch-response-comparison.svg) show the
preceding corrected-endpoint version. They have not been regenerated for the
free-motion correction.

Physical pitch is unwrapped in this plot so a 360° representation wrap does not
look like an instantaneous turn. The extension retains substantial rotation;
a closer height does not establish equal handling.

## Current free-motion qualification, 2026-11-14

Both models recover in 90/90 exact-side/nose edge controls. Both also regain
at least half a second of supported upright driving in all 54 six-second
rough-road cases (three rates, two inverted poses, three speeds and three seeds).
In particular, the earlier 135° / speed-50 / seed-0 rough-road failure at 240 Hz
now recovers with the optional response.

The full 9,024-case landing/ramp matrix was rerun for each Rust response; the
[paired summary](measurements/stretch-free-motion-2026-11-14.csv) retains both versions.
Every Java, ordinary and default-compression row is identical before and after
this optional correction. All optional rows remain finite and all 384 authored
ramp controls still record landing. The optional response has 30 motion alarms
at 21 Hz versus 21 previously, and none at 60/120/240 Hz. Removing projection
amplification does not solve the entire low-rate slope interaction; these alarms
remain available for diagnosis rather than being hidden with an angle cap.

Saved high-rate combined falls retain one rise instead of two; the current
timing and height observations are in the table above. These specific controls
do not establish that every ghost-bounce report is fixed. The default remains
`compression`; the source compression domain and restitution were not replaced.

Eight additional twenty-second pack controls (stages 7/17, seed 0, 21/120 Hz,
both responses) agree through complete GGRS snapshot replay. Neither response
completes a lap inside that short window, and neither loses a car. These are
replay qualifications, not evidence of better AI pace.

## Earlier corrected-endpoint qualification

The results below predate the free-motion separation and the independently
qualified separating-car transfer repair. They remain historical observations,
not a measurement of the current optional response.

The existing sim/content suite was run with the new option temporarily selected
by the three normal default constructors, then those defaults were restored.
It reports **658 passed, 11 failed, 157 ignored**. Passing independent source
fixtures is not motion-model coverage. Of the failures:

- Two assert that the unmodified default is `Compression`.
- Four assert an old weak/strain clock, fixed source target or historical alarm.
- Five need behavioral review: Lead Oxide takes damage in one pillar-clearance
  approach; a 21 Hz high-speed repair run-up fails; La Vita Crab abandons an
  admitted Garden repair; strong free channels cross flat; and one slow inverted
  rough-road scenario does not maintain half a second of full support. That last
  case starts at roll 135° and ends at 180° at 240 Hz; it needs its own contact/
  self-righting investigation, distinct from the resolved exact-90° case.

The previous transverse-only qualification had 24 failures. The first-checkpoint
and checked-jump maximum-power regressions now pass. The corrected stretched-
segment calculation exposes the pillar-clearance regression again; that remains
listed rather than reverting the geometric correction to hide it. This is better
local coverage, not proof of better overall AI performance.

### Landing/ramp matrix

The descriptive matrix still has 9,024 cases for each Rust response: four cars,
ten poses, five surface types and 21/60/120/240 Hz, plus medium/table-ramp entries.
There are no nonfinite states or missing authored-ramp launch/landing contacts.
The extension produces **21 motion alarms at 21 Hz**: nineteen controlled slope/edge
cases and two authored ramp cases. There are none at 60, 120 or 240 Hz in this
matrix. Most affected cases involve Nimi.

A saved example is Tornado Shark, 21 Hz, 15° bank, descent 220, clearance 75 cm,
forward channels 120, on the 15° slope. The shared alarm observes a 98.8° combined
physical turn in one update. Over its window the per-axis peaks are 82.8° and
63.5°, versus 14.4°/14.9° on compression alone. The paired trace is reproducible
below. No angular cap or case-specific exception has been added. These alarms
need analysis before deciding whether they are acceptable hard-impact motion
or unwanted amplification.

The three-second stable-upright observations improve over the transverse-only
model, but remain below compression: controlled cases settle in 4,303/8,640,
versus 5,296/8,640; authored ramp cases settle in 275/384, versus 384/384.
These are observation-window metrics, not universal requirements for rebounds.

### 192 paired AI races

The same checked-in suite runs two seeds, three rates, eight mixed-pack stages
and eight solo car/stage combinations, with both responses, for sixty seconds
each. This is 3.2 simulated race-hours. Every compression control's per-car
results match the preceding qualification exactly. The physics default did not
silently change.

Each pack row covers 96 bot observations per response:

| Hz | First lap completed, compression → extension | Total laps | Wasted | Active time below 90% power |
| --- | --- | --- | --- | --- |
| 21 | 62 → 60 | 96 → 96 | 5 → 3 | 52.4% → 58.6% |
| 120 | 62 → 52 | 89 → 76 | 12 → 21 | 55.2% → 55.6% |
| 240 | 39 → 38 | 65 → 54 | 44 → 9 | 51.9% → 41.2% |

This is not a consistent gameplay improvement. In particular, the 120 Hz pack
casualties warrant investigation; the counts alone do not distinguish attacks,
stunt failures and subsequent crashes. At 240 Hz fewer are wasted but lap progress
and some solo outcomes are worse.

All sixteen solo observations per response complete a lap at 21 Hz. At 120 Hz
compression completes sixteen and the extension fifteen; at 240 Hz the counts
are sixteen and ten. None of these solo cars is wasted. Among paired solo
completers the median first-lap change is −1.00 s, +3.88 s and +2.46 s at the
three rates respectively. The latter two comparisons omit incomplete pairs.

The initial whole-predictor attempt had 50 wasted bots at 120 Hz; restricting
its response to the stretched segment reduces that count to 21. The correction
was derived from geometry, not fitted against that score. Remaining casualties
and low-rate angular alarms still need investigation.

Eight additional thirty-second pack controls on stages 7/17 at 120/240 Hz use
`verify_replay = true`; every complete snapshot agrees through GGRS replay.

The experiment remains available for deliberate playtesting. Preserving the
source compression domain is structurally narrower than replacing it, but its
interaction with the rest of the solver and AI still needs work.

## Reproduce

```sh
cargo test -p nfm-sim wheel_rotation
cargo test -p nfm-sim compression_with_stretch_exact_
cargo test -p nfm-sim manifestation::candidate -- --include-ignored
cargo test -p nfm-sim report_wheel_rotation_edge_recovery -- --ignored
cargo test -p nfm-content --test landing_matrix report_landing_comparison_matrix -- --ignored
cargo test -p nfm-content --test landing_matrix trace_compression_with_stretch_low_rate_slope -- --ignored --nocapture
cargo run -p nfm-tools -- ai-eval examples/ai/wheel-rotation.toml > ai-results.toml
```

The ordinary compression acceptance suite remains unchanged in meaning; source
checksum fixtures have not been refreshed. The prior [transverse-only study](wheel-rotation-qualification.md)
is retained as historical evidence, not a description of the current option.
