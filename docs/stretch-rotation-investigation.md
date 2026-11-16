# Stretch rotation after the default-on playtest

The playtest reported fewer ghost bounces but excessive rotation when contacting
ramps and the ground. This investigation reproduces stronger physical rotation
with Tornado Shark, neutral landings and throttle-only ramp entries. It does not
change the runtime response or its default. Compression-only remains available
through `[race] wheel_rotation = "compression"`.

## What is different

The optional response turns stretched wheel-pair travel into body rotation where
Java's compression curve supplies only its weak unequal-channel minimum. The
travel already contains the timestep. Adding another timestep multiplier or an
arbitrary angular ceiling would hide this difference rather than explain it.

Two observations matter:

- **Corner warp can become body rotation.** On a flat symmetric wheel layout,
  vertical channels `[80, -80, -80, 80]` are a diagonal twist: their net heave,
  pitch and roll components cancel. The two pairs on each axis ask for opposite
  turns. The source's strongest-pair selection chooses one; adding stretch
  magnifies that choice. At one authored update, compression returns about
  `(-1°, -1°)` while stretch returns `(-38.66°, -38.66°)`. This is an issue in
  our optional angular response, not evidence of a new Java defect.
- **There is also a coherent turning component.** On the centerline of dirt
  ramp object 29, the rough-surface response kicks one wheel upward faster than
  the other three. During free travel that channel difference persists. Stretch
  converts it into substantial accumulated roll even after diagonal warp is
  excluded. The behavior occurs at both 21 and 120 Hz; it is not solely a
  high-rate scaling mistake.

These are physical-angle observations. They do not result from the presentation
angle follower or from interpreting a 360° representation wrap as a spin.

## Matched ramp controls

Each pair starts with the same seed, pose, full power and speed, and holds only
throttle. The observation ends at world Z=14000 or after six seconds. Numbers
below are maximum absolute physical roll; the general report also records pitch,
quaternion rotation increments and whether the car overturns.

| Tick rate | Initial source speed | Compression | Stretch | Outcome with stretch |
| --- | --- | --- | --- | --- |
| 21 Hz | 100 | 28.66° | 90.27° | Overturns |
| 21 Hz | 282 | 20.75° | 90.31° | Overturns |
| 120 Hz | 100 | 3.51° | 90.07° | Overturns |
| 120 Hz | 282 | 20.54° | 90.02° | Overturns |

These are observations of one ramp and seed, not universal limits or targets.
The broader report includes objects 26 and 28, and the landing report uses three
poses and three incoming speeds at both rates. Same initial states make the
comparisons meaningful; entire subsequent trajectories need not match.

A neutral combined-angle landing (40° roll, 20° pitch, incoming source channel
speed 220) also shows the reported increase. At 120 Hz, total physical angular
travel through the first rebound changes from approximately 61° roll / 41° pitch
to 127° / 111°. At 21 Hz that particular fall groups the initial contacts into
one update and both responses have identical observations. This example is a
finite saved fall, not a reproduction of every playtest landing.

## Candidate evaluated, not adopted

A candidate projected the four temporary probes' free displacement onto coherent
pitch and roll motion, removing translation and diagonal warp. It retained the
source compression candidates, equality guard, strongest-pair arbitration,
contact clipping, restitution, impulse channels and rigid reconstruction.
A second variant also restricted the free response by the coherent constrained
motion. Neither used a fitted gain, angular cap, additional clock or persistent
probe state.

The component reproduction passed, and the saved fast-fall tests retained a
single initial rebound instead of the compression-only delayed second reversal.
However, the dirt-ramp controls still overturned: for example, the 120 Hz,
speed-100 case still reached about 90° roll. The first candidate's full simulation
suite also failed the real-input repair run-up test (617 passed, one failed).
That failure alone does not disprove the projection, but removing warp is not
sufficient to resolve the reported handling problem. The runtime candidate was
therefore not adopted as a completed fix.

The next design question is how much sustained wheel-channel differential should
become additional chassis rotation in the stretched domain. It should be answered
alongside the source compression response, using the one-wheel kick and diagonal
warp controls, rather than fitting an angle cap to a particular landing.
The saved delayed-rebound controls remain necessary: removing the unwanted turn
must not silently restore the original ghost bounce.

## Reproducing the observations

```sh
# Paired neutral landings, actual ramps, and per-phase/pair CSV traces in /tmp.
cargo test -p nfm-sim --lib report_stretch -- --ignored --nocapture --test-threads=1

# Saved delayed-rebound controls.
cargo test -p nfm-sim --lib report_mixed_pair_turn_candidate -- --ignored

# Intentionally red regression goals; both fail on the current implementation.
cargo test -p nfm-sim --lib diagonal_probe_warp_does_not_add -- --ignored
cargo test -p nfm-sim --lib straight_dirt_ramp_entry_does_not_roll -- --ignored
```

The last two tests are explicitly ignored known failures, not passing
qualifications or cross-rate equality requirements. The ordinary suite retains
the active ghost-bounce and rollback checks. Runtime race agreement remains v106
and wire protocol remains 146.

## Validation of the diagnostic changes

After restoring the unchanged runtime, all 616 active all-feature simulation unit
tests and 36 integration tests pass. Strict all-target/all-feature simulation
Clippy and workspace formatting checks pass. The paired reports and saved-rebound
report run successfully. Both new known-failure tests were explicitly run and
failed for the documented reasons; they remain ignored in the ordinary suite.
