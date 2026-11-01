# Current Java / 21 Hz / 120 Hz differences

Historical investigation. The [current contract](physics-model.md) defines
the active architecture and complete slope-controller clock. The measurements
and intermediate model descriptions below are preserved for comparison.

Measured at physics revision `ef0be2e`. The subsequent report changes do not
change production physics. These observations identify what to watch during
playtesting; they are not tolerances that declare a large difference acceptable.

Short scenarios should be a useful target for much closer agreement. Start from
the same pose, velocity, power and inputs, find the first differing contact or
angular response, and assess its immediate effect. Long race endpoints are much
less useful for identifying that cause. A difference in which tick detects a
contact can be natural; a large, consistent difference in rebound or rotation
still deserves explanation and possibly another adjustment.

## Which version is which?

- **Java source update:** the Rust source-update path, checked against independent
  extracted-Java fixtures. Its clock is `1100 / 53`, about 20.75 Hz. These are
  controlled simulation measurements, not new recordings of the original game.
- **Baseline 21 Hz:** `[race] tick_hz = 21`, `experimental_scaling = false`.
- **Default 21 Hz:** `tick_hz = 21`, `experimental_scaling = true` (the default).
- **Default 120 Hz:** `tick_hz = 120`, `experimental_scaling = true`.

Default 21 Hz already includes the experimental contact changes. It must not be
assumed equivalent to Java simply because the clock is close. Baseline 21 Hz is
a useful additional comparison, even though it retains known source-style bugs.

## What to notice while playing

| Situation | Current measured difference | What to notice |
| --- | --- | --- |
| Flat, upright hard landing | Default 21 and 120 rebound higher than Java/baseline21. Initial rebound velocity is similar; subsequent support/grip differs. | Does the car leave the ground more readily or remain airborne longer? |
| Banked or nose/rear-first landing | Contact sequence and rotation can differ within 50–200 ms. Some 21 Hz cases differ more than 120 Hz. | Does it keep its angle, rotate toward flat, or rotate past flat? Distinguish that from a different bounce height. |
| Smaller combined-angle fall | Default21 rebounds lower and default120 higher than the source example. | Is a moderate landing too springy at 120 or too dead at 21? |
| Large combined-angle fall | Heights are closer than before, but default120 rotates less over the rebound in the saved example. | Does the bounce carry the car's orientation naturally, or feel unnaturally constrained? |
| Stage-26 first ramp / changes in slope | Immediate pitch, support transitions and forward/upward rates still differ. | Speed loss, premature takeoff, and a different launch angle—before judging eventual jump distance. |
| Rough road and walls | Reachable contacts and recovery tests pass for many experimental cases, but this comparison does not establish Java-equivalent roughness or wall feel. | Recovery reliability, repeated tiny hops, sticking, and excessive or weak wall deflection. |

The recent free-flight feedback fix is retained. Do not reintroduce its artificial
flattening solely to recover one of the source endpoint angles.

## Saved rebound heights

Tornado Shark, neutral input, initial support gap 75 cm, forward rate 282.
"Smaller" and "large" use initial downward wheel rates 80 and 220 respectively,
in authored-update units. Height is maximum clearance under the lowest support
point over the observed rebound, **not** body-origin height or distance travelled
from a ramp. Rows differ in their initial orientation.

| Landing | Java | Baseline21 | Default21 | Default120 |
| --- | ---: | ---: | ---: | ---: |
| Upright, large fall | 69 cm | 67 cm | 126 cm | 138 cm |
| 15° bank, large fall | 249 cm | 253 cm | 253 cm | 213 cm |
| 45° bank, smaller fall | 34 cm | 31 cm | 35 cm | 115 cm |
| 40° roll / 25° pitch, smaller fall | 83 cm | 84 cm | 40 cm | 177 cm |
| 40° roll / 25° pitch, large fall | 846 cm | 855 cm | 650 cm | 722 cm |

The near match between baseline21 and Java in these rows is encouraging.
The experimental differences are substantial and are not explained by the
roughly 1% difference between 21 Hz and the source clock.

The upright example also illustrates why height alone is insufficient. Java's
previous-support flag can apply tyre grip after departure, changing vertical
velocity for another coarse update. The experiment intentionally removes that
airborne grip. It gives a higher bounce even though its initial reflection rate
is almost the same. See [contact phase and support](contact-phase-and-support.md).
Whether the resulting bounce feels appropriate still needs a gameplay judgment.

![Short whole-tick landing trajectories](short-landing-comparison.svg)

Dots are actual complete simulation updates; lines only connect those samples.
No interpolation or short final update is fed back into the simulation. These
plots share the same initial state and time origin, not the tick of first contact.

## Differences within 50–200 ms

The short landing report restores a shared source-generated pre-impact state,
then runs each configuration using whole production ticks. The closest samples
to one source update are 48.182 ms (source), 47.619 ms (21 Hz), and 50 ms (120 Hz).
For four source updates they are 192.727, 190.476 and 191.667 ms respectively.
The small timing offsets remain visible; the report does not secretly introduce
another contact evaluation to hit a timestamp exactly.

Selected absolute angular differences from the source trajectory:

| Shared starting case | Window | Default21 | Default120 |
| --- | --- | ---: | ---: |
| Upright | ~48 ms | 0° | 0° |
| 20° bank | ~48 ms | 0° roll | 2.6° roll |
| 45° pitched | ~48 ms | 0.004° pitch | 14.9° pitch |
| 40° roll / 20° pitch | ~48 ms | 24.8° roll / 1.0° pitch | 5.7° roll / 2.9° pitch |
| 20° bank | ~193 ms | 0° roll | 5.6° roll |
| 45° pitched | ~193 ms | 11.0° pitch | 20.6° pitch |
| 40° roll / 20° pitch | ~193 ms | 30.8° roll / 3.0° pitch | 0.2° roll / 9.9° pitch |

These short cases use the existing `contacts::before_contact` fixture setup,
which differs from the fixed-gap rebound table above. Do not combine the two
as if they were samples from the same landing.

Stage-26 ramp windows start from 21 source-generated snapshots (seven positions
and three approach phases). After about one source update, mean pitch difference
is 2.0° at default21 and 8.4° at default120; after four updates it is 5.5° and
11.0°. These averages identify a useful investigation area, not a promise that
every ramp will have that difference.

## Follow-up: why the 25° first-update difference happens

The first-update trace now isolates this particular discrepancy. The source's
48.182 ms step moves corner 2 to Y=245.689; the 21 Hz step moves it to Y=244.019.
The floor is at 250, with Java's strict contact test `Y > 245`. Source therefore
handles three corners while baseline21 and default21 handle only two.

With three contacts the rear pair has equal reflected vertical rates, so Java's
equal-velocity guard suppresses its large compression candidate. With two
contacts that candidate remains enabled and becomes the strongest pair. Source
ends the update at roll28°, baseline21 at roll3°, and default21 at roll3.184°.

As a diagnostic only, shift the source initial height by the calculated 1.669 cm
free-displacement difference. It now gets the same two contacts and also ends at
roll3°. That leaves about 0.184° between the contact-matched source and default21.
No initial-height correction or altered contact threshold is added to gameplay.

So the large difference in **this** first update is primarily contact-phase
sensitivity already present in Java, rather than a 25° error in a rate coefficient.
The earlier suggestion that the small clock difference could not explain it was
too strong. This does not explain away the other systematic rebound differences.
It tells us to compare equal contact sets and nearby phases before choosing a
purposeful improvement to contact response.

```sh
cargo test -p nfm-sim --lib report_combined_landing_first_update -- --ignored --nocapture
```

The green rough-road report also has a concrete follow-up:
[velocity targets and sampling frequency](rough-road-velocity-clock.md). Its
incorrect strength scaling is fixed; high-rate rough-road behavior is still not
qualified as close to the source.

## Next investigation priorities

1. Extend the contact-phase check to nearby angles and initial heights. The
   first combined-angle fork above is explained; determine whether its sensitive
   pair selection causes a gameplay problem that needs a general adjustment.
2. Trace the excess smaller-fall rebound at 120 using incoming normal motion,
   impulse, angular response and shared translation together. Preserve the
   free-flight feedback fix and the improved large-fall response.
3. Isolate one ramp transition over one to four source updates, including support
   flags and speed reconciliation, before comparing complete jumps.

Keep useful adjustments while investigating their interactions. Do not tune a
bounce multiplier to one height, weaken a motion alarm, or discard a coherent
change simply because another endpoint worsens.

## Reproduce

```sh
cargo test -p nfm-sim --lib report_high_fall_rebound -- --ignored
cargo test -p nfm-sim --lib report_short_landing_rates -- --ignored --nocapture
cargo test -p nfm-sim --lib report_short_ramp_rates -- --ignored --nocapture
```

The first command writes the high-fall summary and per-tick phase CSVs under the
system temporary directory. The short reports print target and actual sample
times along with errors. `LANDING_COARSE` uses default21 as its comparison;
`LANDING` and `LOCAL` compare against the source trajectory. `MEAN` aggregates
ramp windows, and `APPROACH` prints independently driven approaches with actual
time and position at each landmark.

The older `run_window` helper still serves its existing bounded settling check;
its clipped final step is not used by these production-tick comparison reports.
No production behavior or test acceptance threshold changes in this report update.

## Flat rebounds are not automatically a bug

Playtesting confirmed that Java also commonly turns a car toward an upright or
inverted flat pose after contact. Selected neutral Tornado drops compare as
follows at the first departure after the initial impact sequence (degrees):

| Initial pose | Java roll/pitch | Rust 21 Hz | Rust 120 Hz |
| --- | --- | --- | --- |
| Side 90° | 10 / 0 | 10.2 / 0 | 4.7 / 0 |
| Combined 40° / 20° | 30 / 22 | 1.4 / 20 | 2.8 / 1.7 |
| Pitch 60° | 0 / 1 | 0 / 1.1 | 0 / 2.1 |

The combined case still differs substantially. These observations do not prove
that flattening itself is incorrect or establish how often it happens in races.
No landing change was made from this report. The first bounce in these cases
contains no full-support positional fit; the near-flat stabilization rule also
isn't responsible for the 120 Hz combined case's rotation. The descriptive
`report_touchdown_flattening` test preserves phase traces, outgoing-contact
angles and apex observations for a more specific future playtest report.
