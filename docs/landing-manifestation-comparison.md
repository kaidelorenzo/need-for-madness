# How delayed responses manifest in Java, 21 Hz and 120 Hz

The same source mechanism can look substantially different under the current
extension. In the steep/faster landing family, the default 120 Hz path produces
separated, much weaker rises where Java and 21 Hz usually produce a broad rise.
In a different banked family, 120 Hz reduces the repeated reversals instead.
There is no universal “higher rates just expose it more often” result.

![Matched landing trajectories](landing-manifestations.svg)

The blue curves use fresh **Java output**, not inferred Java behavior. Lines
connect simulated samples. This is a comparison of physical anchor trajectories
and stored channel rates, not a screen recording or a rendering test.

## Matched setup and definitions

The measured physics baseline is commit `ca18c24`; this follow-up changes only
diagnostics, source-oracle fixtures and documentation. Java source remains pinned
at `f0874f99c6630085da1d57a51874f68a712a8908`.

All cases use Tornado Shark geometry, flat ground, neutral controls, forward
channels 240 cm/authored update and power held at 98. Damage polygons are omitted
in every mode. Initial angle, channels and floor clearance match across modes;
nothing is edited after contact. Java runs the original pinned `Mad.drive` and
`sourceStunts`, using the project's authored cadence of 1100/53 updates/second.
Rust 21 and 120 Hz use the current defaults: both `experimental_scaling` and
`java_bug_fixes` enabled. Roughness is irrelevant on this flat floor.

The phase grid varies only starting clearance, 1–240 cm in one-centimetre steps,
within each of three fixed angle/channel groups. This is a **bounded sensitivity
study**, not a representative distribution of landings or a normal-play frequency.
A separate 20 m drop retains the previously investigated strong reproduction.

An upward reversal means the *completed-update mean wheel channel* changes from
nonnegative to negative (down is positive). Count these only until every wheel
has had its first negative channel. They are not counts of all contact impulses:
a later impulse can strengthen an already upward mean without another reversal.
Subsequent ordinary landings are outside this initial-response count.

`last_first_negative` is the final wheel's first negative state, **not** a claim
that all four channels are simultaneously negative at that moment. The earlier
per-phase tests identify actual ground reflections in the key reproductions.

## How often the initial response reverses upward more than once

Each cell counts starting clearances with at least two sampled mean reversals,
out of 240. The descent/spread values are cm per authored update; front channels
start at descent−spread and rear channels at descent+spread.

| Roll / pitch; descent / spread | Java | Rust 21 Hz | Rust 120 Hz |
| --- | ---: | ---: | ---: |
| 0° / 55°; 60 / 0 | 0 / 240 | 0 / 240 | 0 / 240 |
| 40° / 25°; 60 / 30 | 44 / 240 | 115 / 240 | 8 / 240 |
| 20° / 65°; 125 / 30 | 0 / 240 | 2 / 240 | 240 / 240 |

The middle family's Java repeats occur in 18.3% of this grid. Calling the
mechanic generically “rare in Java” is unsupported. The 21 Hz middle group
includes seven three-reversal cases; the other repeated cases have two.

The steep/faster 120 Hz group consistently splits into two reversals. Its median
first upward reversal is 175 ms after first contact, versus 48 ms in Java and
95 ms at 21 Hz. Median first-contact-to-final-first-negative time is 400 ms,
versus 96 ms in Java and 95 ms at 21 Hz. Its median largest observed centroid
rise after the first reversal is 63 cm, versus 310 cm and 286 cm respectively.

In contrast, the middle family's median final-channel delay is 145 ms in Java,
190 ms at 21 Hz and 125 ms at 120 Hz. Its direction of change is different.

## What individual matched landings look like

Times below are relative to first contact. “Later reversal” denotes another
nonnegative-to-negative mean transition within the initial response. Rise is the
largest increase in **rigid wheel-anchor centroid height** after the first mean
reversal during the observation window; it is not tire clearance or a fitted
restitution measurement.

| Matched landing | Mode | First upward mean | Later upward mean | Observed centroid rise |
| --- | --- | ---: | ---: | ---: |
| Banked 40°/25°, descent 60, spread 30, clearance 101 cm | Java | 48 ms | 337 ms | 0.23 m |
| Same | 21 Hz | 95 ms | — | 0.48 m |
| Same | 120 Hz | 100 ms | — | 0.36 m |
| Steep 20°/65°, descent 125, spread 30, clearance 75 cm | Java | 48 ms | — | 3.13 m |
| Same | 21 Hz | 95 ms | — | 2.75 m |
| Same | 120 Hz | 183 ms | 408 ms | 0.53 m |
| Same steep channels/pose, clearance 20 m | Java | 48 ms | — | 9.70 m |
| Same | 21 Hz | 95 ms | — | 8.44 m |
| Same | 120 Hz | 108 ms | 550 ms | 1.79 m |

Java's 101 cm case consists of comparatively small nudges. That does not justify
equating its perceived appearance with the two stronger, separated arcs in the
120 Hz steep cases. The matched trajectories show a material handling difference
in the latter family, beyond more frequent sampling of the same motion.

The window is 42 authored updates (about 2.024 seconds), rounded up to the next
configured tick for Rust: about 2.048 seconds at 21 Hz and 2.025 seconds at
120 Hz. All initial responses complete within it. The rise is a bounded
observation and may include subsequent motion; it is not a universal bounce apex.
Both physical angles and followed-body angle targets are retained in the data.
Actual presentation additionally applies interpolation and model clearance.

## Why the strong high-rate response is weaker

The impulse-budget report checks the actual floor responses in the selected
cases. Every rate retains the same unscaled source restitution law:

```
e = max(1.1, car_bounce + min(0.4, (abs(sin(roll))+abs(sin(pitch)))/3)) - 1
outgoing_channel = -e * incoming_channel
```

For the 20 m case, rear channels rebound with e=0.600 in all three modes.
The front contacts occur at different poses:

| Mode / front contact | Physical roll / pitch at impact | Effective e |
| --- | --- | ---: |
| Java, both front channels | 20° / 73° | 0.600 |
| 21 Hz, both front channels | 20° / 26.24° | 0.461 |
| 120 Hz, first front channel | 21.56° / 5.91° | 0.357 |
| 120 Hz, remaining front channel | −0.07° / −7.16° | 0.242 |

The remaining 120 Hz channel actually arrives faster (+258.44) than the Java
front channels (+172), but reflects to only −62.54 rather than −103.20 because
it uses the flatter-pose coefficient. Together with staggered contacts and the
mean-channel interaction, this explains why merely recognizing the Java mechanic
does not qualify the high-rate handling. No missing impulse timestep multiplier
was found, and no multiplier is added to match a height.

## Source-fix and clock controls

The comparison includes exact authored-step controls and flag ablations. Existing
source repairs change trajectories too; the primary Java/default-Rust difference
must not all be attributed to tick rate.

| Mode | Banked moderate grid: repeated reversals | Steep/faster grid: repeated reversals |
| --- | ---: | ---: |
| Java / source step | 44 / 240 | 0 / 240 |
| Authored step, Java fixes only | 84 / 240 | 0 / 240 |
| Authored step, fixes and experimental scaling | 112 / 240 | 1 / 240 |
| 21 Hz defaults | 115 / 240 | 2 / 240 |
| 120 Hz defaults | 8 / 240 | 240 / 240 |
| 21 Hz experimental scaling, Java fixes disabled | 101 / 240 | 0 / 240 |
| 120 Hz experimental scaling, Java fixes disabled | 175 / 240 | 0 / 240 |

Disabling repairs is not a proposed fix: that restores independently reproduced
source defects, including the origin drift which accumulates more often at high
rates. In the last row, the steep group's final-channel delay still reaches
875 ms in some phases and its median observed rise is about 6.05 m, versus
0.63 m with repairs. A reversal count alone is insufficient to judge handling.
These bundled controls do not attribute the change to a particular repair.

## Evidence, commands and scope

`LandingManifestationRunner` generates 721 independent Java summaries and 129
selected timeline samples. Active Rust tests match every summary and every
selected native frame, with exact event counts and the usual 0.002 float
observation tolerance. The reports compare 5,047 runs across seven modes.

```sh
cargo run -p nfm-tools -- oracle reference/multiplayer-java
cargo test -p nfm-sim --lib manifestation -- --include-ignored
```

The second command writes these temporary CSV files:

- `nfm-landing-manifestations.csv`: all matched phase-grid runs and controls.
- `nfm-selected-landing-trajectories.csv`: physical/followed targets and channels.
- `nfm-selected-landing-impulses.csv`: actual incoming/outgoing floor responses.

This investigation changes no runtime physics or options. It supports preserving
legitimate staggered responses while concentrating further extension work on the
steep/faster family, where the current 120 Hz response consistently loses the
large coherent rebound. It does not establish a new Java defect, justify a
contact deadline, or prove that one particular new solver rule is appropriate.


Validation: the complete Java oracle verifies, all 490 active simulation unit
tests and the simulation/tool integration suites pass, and strict all-target/
all-feature Clippy passes for `nfm-sim` and `nfm-tools`. Existing fixtures remain
unchanged; the new native summaries/timelines are additional evidence.
