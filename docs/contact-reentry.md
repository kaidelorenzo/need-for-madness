# Contact re-entry and the saved body pose

Model v71 / protocol 118 corrects an experimental direction-policy mistake that
was already visible near Java's update rate. The ordinary/source path, rebound
strength, compression magnitude, clock conversions and body reconstruction are
unchanged.

## First isolate the low-rate difference

The source step is one authored update (`1100/53` updates per second), not exactly
20 or 21 Hz. The diagnostic compares that source step, experimental motion with
the same authored duration, ordinary 21 Hz, experimental 21 Hz, and experimental
120 Hz, always starting from the same state. This separates deliberate geometric
changes and arithmetic policy from a timestep effect.

In a side-landing re-entry, even a full authored experimental step turned the car
away from the projected target. Temporary travel had carried the probe edge past
horizontal. The old geometric override chose its direction from that deformed
free edge, but applied the increment to the saved rigid orientation.

## The correction needs the orientation it is applied to

An exact isolated example has a 100 cm rigid pair:

```
saved rigid edge: (80,  60), bank +36.87 degrees
free probe edge:  (80, -60), bank -36.87 degrees
projected edge:   (80, -30), bank -20.56 degrees
```

Projection turns the **free probes** positively toward their target, but the
actual body is still at the saved bank. Its direction toward the target is
negative. The compression magnitude is `acos(sqrt(73)/10) = 31.306446 degrees`.
The old override applied `+31.306446`; the corrected override applies
`-31.306446`, agreeing with the source's direction in this case.

The geometric policy now evaluates the tangent from the actual saved rigid edge
to the actual projected edge. It uses neither the deformed free edge nor a
future authored-reference edge as the body's starting orientation. The reference
shortening gate and angle magnitude remain unchanged.

A real schedule regression first performs a side impact, saves the resulting
pose, then restarts its next update identically in each mode. Before the fix,
the native experimental step moved roll from `21.431252` to `30.467228` degrees,
away from the projected bank of `-19.521088`. The source comparison turned
toward the target. The corrected experimental controller also turns toward it
at native duration and at 20, 21 and 120 Hz. This is a direction contract, not
a requirement that all final angles be equal.

The wall-entry unit fixture from the preceding clock audit had explicitly
protected direction from the *free-probe* tangent. Its expectation was therefore
part of the same mistaken policy. It now checks direction from the saved pose;
the independent crossing example and real schedule regression reproduce the
reason for that change. No landing tolerance was increased.

## What the re-entry trace does and does not show

Actual overlap can be projected while its vertical channel is already negative.
The source normal-restitution guard correctly leaves that departing channel
unchanged. A new schedule test observes these repairs after real impacts and
checks that they do not apply another normal velocity impulse, across source,
native experimental, 20, 21, 120 and 240 Hz steps.

This does not establish that every contact side effect is arrival-only. Java
calls its damage/impact-cue routine outside the positive-velocity guard. That
source behavior is preserved here and should be evaluated separately from
reflection or geometric repair. Likewise, an increasing individual corner depth
can result from the angular controller and discarded deformation even if no
second normal impulse occurs.

The trace report records each wheel's initial, free, projected and rebuilt
surface depth, its incoming/outgoing channel, and the tick's physical angles,
damage and tire-cue changes. Damage/cue deltas are per tick and repeated on each
wheel row; do not sum all four rows as independent events. Tick numbers across
rates do not represent equal elapsed time. The ordinary comparison is anchored
by existing Java fixtures; the report does not execute a new Java oracle itself.

```sh
cargo test -p nfm-sim --lib contact_turn_is_directed
cargo test -p nfm-sim --lib post_impact_reentry_turns -- --nocapture
cargo test -p nfm-sim --lib departing_floor_projection
cargo test -p nfm-sim --lib report_contact_reentry -- --ignored --nocapture
```

The report writes `/tmp/nfm-contact-reentry.csv`. It is an observation tool, not
a cross-rate endpoint target. See [test contracts](physics-test-contracts.md)
for why the existing failure count is not a count of Java-parity defects.

Verification: 63 legacy component checks, four Java-reference integration tests,
seven rollback/replay tests, four protocol tests and nine manifest tests pass.
Strict Clippy passes for all simulation/network targets and features. The full
simulation unit suite initially retained the same 18 failing names. After
configuring five wall/ramp checks to use experimental motion and removing their
duplicates, it reports 287 passes, 13 failures and 62 ignored reports with
`legacy-oracle` enabled.

## Source direction bug and independent flag (v75)

Model v75 / protocol 122 takes the first ordinary-path motion alarm from the
neutral landing sweep: Tornado Shark, 59 Hz, initial pitch -60 degrees,
roll zero, downward channel 40, zero horizontal speed and twenty-centimetre
clearance. With Java bug fixes disabled, the actual race schedule produces the
saved uncommanded upright-to-inverted alarm at tick 93. There is no trick input.
The final sequence includes physical pitch 25, 39, 70, 125, 73 and 141 degrees.
Phase tracing locates these turns in the pair-compression calculation, before
snap-to-flat or origin reconstruction.

At tick 89 the rear probes are projected upward from y=269.462 to y=250. Both
front and rear vertical channels are already negative (moving upward). The
front channels are more negative, so Java's velocity-order sign nevertheless
chooses a positive pitch increment: 25 to 39 degrees. That turns the saved rigid
rear edge downward, away from the projected patch. Rebuilding then increases its
penetration, producing more compression and another large wrong-way turn on
the next pass. The source's greater update interval does not make the direction
rule intrinsically correct; higher frequency can visit this feedback state more
often.

### Confirm the local defect in Java before changing it

`ContactDirectionRunner` constructs an integer-normalized version of that reached
state and executes the pinned, unmodified `Mad.drive`. The body is at
`(0,169,1325)`, physical and visual pitch 25 degrees, with `wtouch=true`,
`mtouch=false`, and vertical channels
`[-15.467069,-15.467069,-7.1810207,-7.1810207]`.
The traced runner compares its result with an uninstrumented instance.

At native duration Java projects the rear probes upward from y=270.8214 to 250,
but turns pitch from **25 to 37 degrees**. Its rebuilt rear probe is at
**301.60678**. The checked-in seven-phase fixture matches Rust's exact source
path. This proves the local source sign defect; it does not claim the complete
59 Hz trajectory or its alarm reproduces from the same initial fall in Java.

### Repair direction independently of time extension

With `java_bug_fixes=true`, a contact which shortens a pair chooses the turn
sign toward its projected edge, measured from the saved rigid edge. For angular
axis `A`, saved pair edge `E`, and corrected target `P`:

```
tangent = A cross E
direction = dot(P - E, tangent)
```

This is the first-order direction that reduces edge error. It is not a new
angular magnitude or a guarantee that Java's finite compression response fits
the edge exactly in one step. The existing equality guard, source candidate
narrowing, pair order and strongest-magnitude selection remain intact. No turn
is added when the source guard returns zero. Free motion and contacts which do
not shorten the pair retain the velocity-order sign.

The ordinary path retains its original candidate magnitudes and evaluates
shortening on actual probes. The experimental path retains its reference-unit
angular clock and shortening gate. Both use the same geometric direction helper
when Java bug fixes are enabled. With fixes off, both retain the source
velocity-order sign; the clock flag no longer implicitly enables a Java bug fix.
The default configuration already enables both flags. `Step::SOURCE` keeps them
off, preserving every strict Java fixture.

Tests check native duration and 20/21/59/60/120/144/240 Hz, with experimental
scaling off and on. On the native frozen state, the ordinary corrected turn is
**25 to 13 degrees**, preserving the source's 12-degree strength. Projection and
velocity response are identical. Free-flight direction is unchanged.

An actual-simulation test additionally restores the exact fractional state
before tick 89 into both policies: the source turns **25 to 39**, the corrected
path **25 to 11**, with identical projected points and velocity channels.
Restoring and replaying each policy produces exactly the same complete state.
A separate two-second race-schedule regression catches the original gross-motion
alarm and requires its absence with the repair; this failed before the change.

### Broader result and limits

The same 5,208-case ordinary sweep now has **zero gross-motion alarms**, versus
226 before, with its existing thresholds and observation windows unchanged.
The experimental/default sweep also retains zero gross-motion alarms. The saved
ordinary slow side-landing clearance test now passes. The geometry decomposition
report keeps the old reproducer strict with fixes off; it does not require the
repair to reproduce an overlap that it eliminated.

There are still 304 incomplete-drop cases and 2,968 penetration-first cases in
the ordinary sweep, and 4,166 penetration cases in the experimental sweep. The
content landing targets report three active failing tests, not a fully qualified
physics engine. The repair does not change restitution coefficients, grip rate,
time scaling, contact margins or body reconstruction. Subsequent trajectories
can change because their contact rotation now has a different direction.

```sh
cargo test -p nfm-sim --lib contact_direction_tests
cargo test -p nfm-sim --lib rotation_alarm
cargo test -p nfm-content --test landing_sweep --test landing_matrix --no-fail-fast
cargo run -p nfm-tools -- oracle reference/multiplayer-java
```

## Timed body following at touchdown (v77)

Model v77 / protocol 124 resolves the remaining stage-26 Nimi motion alarm at
21 Hz. It corrects an inconsistency in the experimental presentation response,
**not a newly classified Java bug or a change to bounce strength**. Ordinary and
exact-source behavior remain unchanged.

### Separate the stages before changing a coefficient

With seed 0 and throttle only, the saved incoming state before update 206 has
physical and visible pitch about 89.4977 degrees. Both pairs are falling fast;
all four free probes cross the horizontal floor in this update. The actual
stage trace separates these operations:

| Stage | Physical pitch | Visible pitch before road rocking |
| --- | ---: | ---: |
| Before impact | 89.4977° | 89.4977° |
| After compression response | 1.3825° | 89.4977° |
| Physical near-flat classification | 0° | Previously forced to 0° |
| Existing timed follower, after this correction | 0° | 43.1289° |

The compression contribution is -88.1152 degrees; it is not changed by this
correction. The physical target still settles from 1.3825 to 0 by the original
near-flat rule. Floor projection remains y=250 for all four probes. The same
outgoing channels are approximately -160.824 and -164.437 for the two pairs.
Reconstruction and following do not alter them.

Previously the flat-ground branch overwrote the lagging body angles before the
experimental follower could act. It also set full driving support. The followed
pose could therefore jump straight from 89.4977 to zero. Existing sampled road
rocking then added approximately -0.9941 degrees, producing the reported
**90.4919-degree visual jump**. There is no new slope impulse or second bounce
behind this particular alarm.

### Java does snap the visible body

The new `GroundSnapRunner` executes the unmodified pinned `Mad.drive` on 24
reduced states: both angular axes, physical angles 5/175/185/355 degrees, and
visible angles 5/89/135 degrees. All four probes contact the floor with equal
outgoing channels, isolating flat classification from compression. Java snaps
physical and visible orientation to 0 or 180 even when the visible error is
large. Rust's source path matches the physical/visible angles, contact latch
and outgoing vertical channels. This establishes source intent; it does not
claim Java uses the experimental timed response.

### One owner for the experimental visual response

The experimental path keeps the source physical stabilization event. That event
now supplies a target instead of overwriting the visible pose. The existing
body-following operator advances toward that target over elapsed authored time:

```
remaining_error = max((abs(error) + 4) * 2^(-h) - 4, 0)
```

The response curve and its coefficients are unchanged. No angle ceiling,
velocity scaling, penetration correction, added delay or new flag is used.
The experimental follower also runs while stopped with full support; otherwise
a lagging body could remain stranded by Java's old speed/support execution guard.
Small near-flat visual errors now use this same response rather than a separate
instant reset. Full-turn normalization still preserves equivalent orientations;
its existing float rounding is covered explicitly by the saved-state test.
Ordinary motion retains Java's visual resets and original execution guard.

On the saved touchdown the model follows to 43.1289 degrees before the unchanged
road rocking, and ends the update at **42.1347 degrees**. This value is a result
of the existing time law, not a calibrated limit chosen to pass the alarm.
The 90-degree discontinuity bound has not changed.

The followed angles are already saved simulation state. Source car collision
geometry and damage also read them, so this is not a client-only render effect:
all peers must agree on the experimental policy. The model/protocol revision
rejects earlier builds. No additional state field or alternate contact geometry
was introduced. The physical and visible orientations can differ while following;
this change does not add an artificial height correction to conceal that lag.
Car contacts, damage appearance and landing feel still deserve playtesting.

### Verification

- 24 native source cases verify Java's unchanged resets and impulses.
- 384 configured/native-duration combinations verify the declared follower on
  both axes, both Java-bug-fix choices and supported representative rates.
- Seven stationary/full-support trajectories verify continued convergence.
- The real stage-26 scenario now passes the original motion detector through
  touchdown and rebound, with no threshold change.
- The saved touchdown checks projection/impulse preservation, independently
  evaluates the follower in f64, and exactly replays the contact plus the next
  21 updates from its full saved state.
- The complete authored-track throttle sweep passes. All 328 simulation unit
  tests, strict Java fixtures, same-rate rollback and workspace Clippy pass.

The full physics check still fails `expanded_driver_finishes_stage_26` at
120 Hz. Its end state remains at checkpoint 5 with low power after the unchanged
600-second window. No AI tuning or timeout extension was made here.

```sh
cargo test -p nfm-sim --lib ground_snap_tests
cargo test -p nfm-sim --lib touchdown -- --nocapture
cargo test -p nfm-content --test physics_continuity
cargo run -p nfm-tools -- oracle reference/multiplayer-java
```


The v77 continuous-time follower described above is superseded by the
[v80 per-update pose-following policy](body-pose-smoothing.md). The protection
against bypassing that follower and its stopped/full-support execution remain.
