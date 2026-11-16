# Stretch rotation after the default-on playtest

This records the v106 baseline research. The subsequent
[shared strain-response model](unified-wheel-strain.md) changes the optional
response magnitude; the dirt-ramp and warp goals below remain unresolved.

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

## Narrowing the purpose: unresolved rebound rather than general stretch

The intended correction is to let opposing wheel channels turn the chassis so a
remaining descending wheel can reach the surface and rebound. It is not a
request for more turning from every stretched pair. The current implementation
is broader: negative shortening and unequal channels suffice, even when both
channels are rising together or all four have already rebounded.

A new active component reproduction,
`mixed_rebound_minimum_turn_can_reverse_an_uncontacted_corners_descent`, isolates
this boundary without terrain, impulses or the presentation follower. On a
symmetric flat layout, channels `[109, -90, -90, -90]` predict corner 0 descending
while their mean rises. Under compression-only, reconstruction moves that corner
upward instead, despite preserving the free centroid. Stretch retains its
descent, but does so through much greater rotation. This is a small example of
the existing temporary-probe architecture, not a newly alleged Java bug.

### Temporary candidates evaluated

All candidates below were applied temporarily and removed after measurement.
The original compression operator, restitution, impulse channels and source
reconstruction were retained. No angle ceiling or fitted gain was added.

| Candidate | Saved 120 Hz rebounds | Dirt-ramp control |
| --- | --- | --- |
| Add stretch only for an opposing pair | Both retain one initial rise | Excessive rotation remains, including 21 Hz overturning |
| Use only the mutually cancelling portion of opposing channel motion | Both retain one rise; completion is slower | Excessive rotation remains |
| Add stretch only for the last descending channel among three rising channels | Both retain one rise | Both 120 Hz cases stay upright; both 21 Hz cases still overturn |
| Add stretch only when same-state compression reconstruction reverses a still-descending corner's motion | Both retain one rise | Excessive ramp rotation remains |

The mutually cancelling portion was calculated as
`(|a-b| - |a+b|) / |a-b|` of the free relative edge displacement, only for opposed
nonzero channels. This tests a continuous cancellation decomposition rather than
a tuned multiplier. Its results do not establish that this decomposition is the
right angular response.

For the last-descending-channel candidate, eligibility used outgoing channels
**after** contact processing, so an already-completed reflection did not qualify.
At 120 Hz on dirt ramp 29, speed-100 maximum roll fell from 90.07° to 35.15°;
speed-282 fell from 90.02° to 32.52°. Maximum pitch matched compression-only in
both controls. This is useful evidence for narrower scope, not a completed fix:
the same candidate still overturned both 21 Hz controls.

In the saved 75 cm and 20 m falls, the last-descending candidate's final initial
reflections occur 208 ms and 133 ms after first contact, with one initial rise.
Compression-only takes 408 ms and 550 ms and has two rises. The broad current
stretch rule takes 125 ms and 92 ms. Recorded centroid rises for the narrower
candidate are 2.22 m and 7.09 m, versus 3.21 m and 7.99 m for broad stretch. These
figures describe the existing saved cases; they are not acceptance thresholds.

### Why a sign filter is not the final design

A rising channel is not proof that a particular wheel has already reflected:
roughness and other motion can also produce that sign. Counting three rising
channels is therefore a useful controlled experiment, not sufficient contact
provenance. It also cannot distinguish a needed correction from unnecessary
continued rotation or satisfy a contact constraint by itself.

The new `report_stretch_rebound_scope` runs both natural trajectories. At each
saved state it compares compression-only and stretch for one identical update,
including the RNG state. It records free and outgoing channel signs, source
inverse and final rebuilt corner displacement, and the stretch result. The
contact-pass channels must match exactly between the two one-step comparisons.
Running both trajectories matters: an intervention that changes an earlier
contact can prevent the later cancellation state from arising at all.

For example, along the current 120 Hz stretch trajectory of the 20 m fall,
only 7 of 221 nonzero **pair candidates** have opposing outgoing signs. Along
the compression trajectory, 231 of 493 hypothetical stretch candidates do.
These are pre-arbitration candidate counts, not percentages of visible rotation
or proof that each excluded candidate can be removed independently.

The next geometric candidate should address the discarded descent directly:
retain the original response, then investigate the least extra rotation needed
to retain a pending corner's predicted downward progress, constrained by actual
contact surfaces. This would make the correction depend on the reconstruction
error it is intended to resolve, rather than applying the full transverse turn
to every stretched pair. The target height and treatment of an unreachable
rigid-corner target still need explicit qualification; this is not an implemented
or proven solver. No persistent probes, extra restitution or grouping deadline
are justified by the current results.

```sh
cargo test -p nfm-sim --lib mixed_rebound_minimum_turn
cargo test -p nfm-sim --lib report_stretch_rebound_scope -- --ignored --nocapture
```

The report writes `nfm-stretch-rebound-scope.csv` under the system temporary
directory. Runtime physics, defaults, race agreement v106 and wire 146 remain
unchanged.

Validation of this follow-up: 617 active all-feature simulation unit tests and
36 integration tests pass. The new attribution report completes along both
natural trajectories at both rates, and strict all-target/all-feature simulation
Clippy, formatting and whitespace checks pass. The known-failure warp and ramp
goals remain explicitly ignored and unresolved; they were not weakened.
