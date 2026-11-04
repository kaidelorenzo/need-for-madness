# Large-fall landing investigation

## Current evidence (2026-11-04)

The [joint rotation/contact comparison](landing-rotation-comparison.md) now
separates whole-car tilt from pitch alone and confirms that native Java can
flatten physically before the final wheel channel reflects. It does not support
a global physical slowdown; the combined-angle contact sequence remains open.

The previously described rigid-patch replacement below is historical. It was
removed when the experimental solver returned to Java's temporary compliant
probes. Its old measurements do not qualify the current solver or establish that
the latest playtest report is fixed.

The current reproduction drives Tornado through the Garden's first ramp using
normal inputs, then holds Down and trick for several durations, including through
touchdown. It records physical wheel velocities, temporary probes, reconstructed
geometry and source/followed rotation at each solver phase. Several longer flights
land on the next raised deck or downhill ramp; these must be separated from flat
floor landings. A rise after sliding off a ramp is not by itself an unexplained
airborne impulse.

An isolated flat-floor case uses pitch 55 degrees, downward wheel velocity 125,
forward velocity 240 and a 22 cm initial gap. The independent native Java fixture
shows the rear pair reflecting first and the front pair on the following authored
update. Rust's source-step trace matches every recorded solver phase. This is a
source mechanic, **not evidence of a Java bug**.

The first comparison overstated the timing difference by measuring from the
first **observed** contact. That is the end of a 48 ms update in Java but an
8.3 ms update at 120 Hz. Use the common pre-impact state as time zero instead:

| Mode / input | First observed contact | All four wheel rates upward | Mean wheel rate then | Body height then |
| --- | ---: | ---: | ---: | ---: |
| Native Java, neutral | 48.18 ms | 96.36 ms | -43.64 | 80.00 cm |
| Experimental 21 Hz, neutral | 47.62 ms | 95.24 ms | -43.87 | 86.97 cm |
| Experimental 120 Hz, neutral | 8.33 ms | 91.67 ms | -38.95 | 59.11 cm |
| Native Java, Down + trick held | 48.18 ms | 96.36 ms | -46.76 | 116.00 cm |
| Experimental 120 Hz, Down + trick held | 8.33 ms | 108.33 ms | -38.23 | 58.06 cm |

The neutral completion times are close; the old 48-versus-83 ms interval is not
evidence of a doubled delay. Body motion, orientation and retained rebound
velocity still differ. These are observations, not acceptance limits or proof
that every playtest report is this ordinary staged rebound.

The report now records time from the common starting state and separates passive
compression rotation from contact response. At 120 Hz the first contact produces
only a small rotation; the resulting unequal wheel velocities then rotate the
car over subsequent updates. At about 58–83 ms it is nearly flat, with one pair
still descending. The second pair reflects at 91.67 ms. The native coarse update
has already combined substantial projection/rotation into its first sample.

A separate operator test isolates commanded air translation using balanced
Up+Down. It changes body travel, not wheel momentum: Tornado's last eligible
source update adds 70 cm of lift, while one 120 Hz update adds about 12.11 cm.
The latched contact changes trick mode to Recovery on the following update,
disabling further held lift. This is an eligibility boundary sampled at the tick
rate, not stored lift released later. It explains why held-control trajectories
need their own comparison; it does not justify padding high-rate lift to one
source frame.

During this interval, the first pair already has upward wheel velocity while the
other pair is still descending. Body motion is reconstructed from the temporary
patch. The body can keep moving downward until the second pair reflects; this is
not a scheduled delayed force. The next investigation should isolate how contact
projection and the experimental compression-to-rotation response determine that
interval. It should compare pair separation, angular progress and body travel,
rather than adding a bounce gain, cooldown or blanket impulse suppression.

Ramp landings now have a separate native Java phase fixture. The tested slanted
landing remains in contact throughout twelve source updates. Slope response uses
position projection and vertical velocity feedback, unlike the flat floor's
elastic wheel reflection. Rust's source-step trace matches the native fixture.
This supports treating some ramp sticking as source behavior; it does not qualify
all ramp angles or the high-rate adaptation.

Reproduce the current observations:

```sh
cargo test -p nfm-sim report_down_assisted_large_falls -- --ignored --nocapture
cargo test -p nfm-sim report_isolated_large_fall_rebound -- --ignored --nocapture
cargo test -p nfm-sim large_fall_can_rebound_in_two_wheel_pairs_in_native_java
cargo test -p nfm-sim slanted_ramp_landing_phases_match_native_java
cargo run -p nfm-tools -- oracle reference/multiplayer-java
```

Reports write bounded CSVs under the system temporary directory. The fixtures are
`landing_staggered_large_fall_steps.csv`, `landing_held_down_large_fall_steps.csv`
and `landing_slope_steps.csv`; all run
unmodified, pinned `Mad.drive` through the existing observation-only Java harness.
No production physics behavior was changed in this investigation.

## Longer-delay search (2026-11-04)

The player clarified that the perceived delay exceeds 100 ms. The earlier
roll-zero comparison does not qualify that report. The new search runs 1,584
flat-floor falls for three seconds each: combined roll/pitch, four descent
speeds, unequal front/rear wheel velocities, neutral/held Down/held Up+Down,
and both the original Tornado mesh and empty presentation geometry. The floor
has no trackers, excluding the practice ramp present in `Track::default()`.
Unlike the earlier observer, it continues after the first small upward movement.

A useful reproducible case starts with roll 20°, pitch 65°, forward velocity 240,
front/rear downward velocities 95/155 and 75 cm lowest-probe clearance. Velocities
use source units per authored update, not cm/s. The same source parameters run
through unmodified, pinned Java with observation-only solver instrumentation;
Rust's source-step test matches the resulting fixture at every solver phase.

| Mode | First contact | Last initially descending wheel reflects | First body rise |
| --- | ---: | ---: | ---: |
| Native Java | 48.18 ms | 144.54 ms | 144.54 ms |
| Experimental 21 Hz, bug fixes on | 47.62 ms | 142.86 ms | 190.48 ms |
| Experimental 120 Hz, bug fixes on | 25.00 ms | 433.33 ms | 216.67 ms |

At 120 Hz, two channels reflect by 33 ms. The chassis is nearly flat in pitch at
100 ms, but its front channels still carry downward fall velocity. Another wheel
reflects at 208 ms, producing a small body rise. The last channel continues
accelerating downward until it meets the floor at 433 ms; the next update starts
a larger rise. This is a later real wheel collision, not a timer firing or held
trick input: controls are neutral throughout. The floor-repair translation is
zero at those four impact updates, so this case is not a delayed floor-position
correction either.

This is a **longer multi-contact reproduction**, not yet proof of the exact
playtest symptom. It has a small early rebound, and the search did not find a
20 cm rise following 100 ms of quiet, near-flat, near-ground motion under its
explicit detector. Very fast falls produce last-channel reflections over a
second later, but a channel's first reflection alone must not be mistaken for
an unexplained late kick after the body has already completed a normal flight.

Disabling all Java bug fixes changes this case again (last channel reflects at
about 92 ms at 120 Hz). That is an ablation of several changes, not evidence that
the coordinate correction is wrong or should be reverted. Native Java and runtime
21 Hz must both remain in the comparison. The next component investigation is
how temporary-probe reconstruction and per-wheel velocity differences preserve a
fast descending channel after the visible car has become nearly flat. Do not
replace that investigation with bounce gain, delayed impulses or velocity caps.

```sh
cargo test -p nfm-sim report_long_delayed_rebounds -- --ignored --nocapture
cargo test -p nfm-sim report_long_rebound_phases -- --ignored --nocapture
cargo test -p nfm-sim uneven_wheel_large_fall_matches_native_java_before_comparing_rates
```

The sweep writes `nfm-long-rebound-search.csv` and six bounded histories; the
focused comparison writes `nfm-long-rebound-{uniform,uneven}-{mode}.csv` with every
solver phase. Files go to the system temporary directory. The sweep distinguishes
first body rise, first 20 cm rise, each channel's initial reflection completion,
and a rise after quiet motion. None of those diagnostic thresholds changes
runtime physics or establishes a required cross-rate matching tolerance.

## Visible rotation speed follow-up (2026-11-04)

The previous per-simulation-update follower policy was an incorrect time
interpretation. At fine rates the saved body pose approached the physical target
many more times per second than in Java, so the visible car flattened too early.
For a fixed target, Java's unrounded signed-error recurrence is
`e_next = sign(e)*max(abs(e)/2-2,0)`. Shifting its magnitude by four gives a
half-retention recurrence. Its fractional iterate is therefore
`e(h) = sign(e)*max((abs(e)+4)*2^(-h)-4,0)`. No response constant is fitted.
The source comparison path keeps its original integer narrowing. Runtime uses
the elapsed-time expression with and without experimental scaling or Java fixes;
the existing nearest-turn/rest-guard fixes remain separate.

In the uneven neutral landing, pitch first enters the ±5° band at:

| Mode | Physical pitch | Followed model pitch |
| --- | ---: | ---: |
| Native Java | 144.54 ms | 192.72 ms |
| Runtime 21 Hz, before | 190.48 ms | 238.10 ms |
| Runtime 21 Hz, after | 190.48 ms | 238.10 ms |
| Runtime 120 Hz, before | 75.00 ms | 83.33 ms |
| Runtime 120 Hz, after | 75.00 ms | 208.33 ms |

These are pitch crossings in one constructed landing, not whole-car flatness
or a universal landing tolerance. The new native `landing_long_rebound_visual`
fixture directly observes physical and body angles from unmodified Java. The
original complete solver-phase fixture remains independently checked.

Every recorded non-visual field in the 21/120 Hz isolated phase traces is
unchanged by this correction, including probe positions, origin, wheel velocities,
and physical rotation. The last channel still reflects at 433 ms in the 120 Hz
case. Correcting visible follow speed does not solve that separate physical
contact sequence. Body angles feed collision and damage geometry in populated
races, so this is deterministic simulation state, not a render-only toggle;
the content fingerprint advances to v87.

Tests check the authored recurrence against native Java, equal elapsed duration
under subdivision, small-error settling, zero duration, shortest-turn handling,
and independence from experimental/Java-fix flags. The old tests intentionally
requiring one full smoothing correction per fine tick were replaced with these
authored-time contracts. Bevy interpolation and physical compression rotation
are unchanged.

There is a known display-depth qualification: a neutral ±60° side landing from
high above the floor produces about 1.46 cm of displayed hull overlap for one
120 Hz update, and 6.82 cm for two 240 Hz updates, while the physical hull is
clear. These frames are airborne, so the existing contact-only decorative
clearance offset does not apply. The strict visual-clearance test remains as an
explicit ignored failing qualification; a separate active test keeps the
physical-origin/velocity/rotation and rollback invariants. The mathematical
follow-duration correction is not reverted to satisfy that graphics test, and
no new display lift or collision response is added to hide it.

Validation: 612 active simulation/content tests pass serially, three existing
Bevy ground-presentation tests pass, the native Java oracle verifies all fixtures,
and strict Clippy passes for simulation/content/tools/game with all targets and
features. The explicit visual-clearance qualification above remains failing.

## Why a nearly flat car can have a late rebound

The long case does not establish that the car is motionless on the floor. Its
body starts rising at 217 ms, falls again, then starts a larger rise after the
last channel reflects at 433 ms. "Flat" describes orientation, not full support
or zero velocity. The report must keep these separate.

A phase trace identifies the mechanism between impacts. At tick 36 (300 ms), the
remaining front wheel channel is still descending at 138.6 source units while
three channels point upward. Its rebuilt anchor starts at y=190.3 cm. Free travel
moves its temporary probe to y=214.2, short of the source contact band starting at
245 cm, so no floor reflection occurs. Reconstruction puts the rigid anchor back
at y=190.6. The corner's separate ~24 cm displacement is not persistent geometry;
its downward velocity is still saved. Gravity continues increasing that velocity
on later updates. At tick 52 its probe finally reaches the contact band and
reflects. The body responds on the following movement update.

This does not lose the centroid's movement. All four probe positions contribute
to reconstruction; the rising channels offset the remaining falling channel.
Rigid rebuilding discards only their relative deformation. The source weak
compression response can retain a nearly flat orientation despite large velocity
differences; it does not require velocity channels to agree with the rigid pose.
See [the free-rotation operator tests](../crates/nfm-sim/src/legacy_physics/free_rotation_tests.rs).

A new small equal-duration test removes the original fall entirely. Start flat,
with anchors about 56 cm above the floor, one channel at +140 and the other three
at -40. Over one authored interval, a single coarse step reaches the floor and
reflects the falling channel. Dividing the same interval into 6, 12 or 24 steps
produces no contact: the individually falling probe is reconstructed before its
fall can accumulate. The body stays nearly flat, the centroid follows its mean
motion, and every velocity channel receives exactly the expected gravity. This
isolates the contact/rebuild dependence without trick controls, slopes, prior
overlap, visual interpolation or numerical timing tolerances. It characterizes
the current mechanism; it is not an assertion that this mismatch is desirable.

This is why increasing a force multiplier or removing an otherwise correct time
conversion is not yet a justified fix. Probe travel already includes elapsed time
exactly once. Preserving separate probe positions, coupling the velocity channels
to the rigid pose, or changing collision lookahead would change the contact model;
none should be slipped into an acceleration/movement scaling correction.

The effect is conditional. In the sweep, with the same forward speed, mean descent
125, 75 cm starting gap and neutral controls:

| Roll / pitch | Front/rear velocity spread | First body rise | Last initial reflection |
| --- | ---: | ---: | ---: |
| 0° / 0° | 0 | 41.7 ms | 33.3 ms |
| 40° / 25° | 30 | 91.7 ms | 100.0 ms |
| 25° / 55° | 30 | 100.0 ms | 216.7 ms |
| 20° / 65° | 0 | 133.3 ms | 175.0 ms |
| 20° / 65° | 30 | 216.7 ms | 433.3 ms |

The sweep now retains every case, including prompt rebounds, rather than just
long-delay candidates. These constructed cases explain intermittent behavior;
they do not estimate its frequency in ordinary play.

```sh
cargo test -p nfm-sim rigid_probe_rebuilding_can_postpone_a_remaining_corner_contact_under_subdivision
```

## Immediate versus delayed landing contrast

The paired cases keep Tornado's downward wheel speed (125), forward speed (240)
and lowest-wheel gap (6 cm) fixed, changing only pitch from 5 to 55 degrees.
Both neutral source paths match independent native-Java phase fixtures:
`landing_near_flat_contrast_steps.csv` and `landing_steep_contrast_steps.csv`.

| Neutral case | Mode | First contact sample | Mean wheel motion upward | Body first rises |
| --- | --- | ---: | ---: | ---: |
| 5° | Java | 48.18 ms | 48.18 ms | 96.36 ms |
| 5° | 120 Hz | 8.33 ms | 8.33 ms | 16.67 ms |
| 55° | Java | 48.18 ms | 96.36 ms | 96.36 ms |
| 55° | 120 Hz | 8.33 ms | 91.67 ms | 100.00 ms |

The near-flat first impact reflects all four wheel channels; the steeper one
reflects only the lower pair. The other pair retains downward velocity, so the
body keeps settling until a later contact reverses its mean motion. At 120 Hz the
steep body descends about 84 cm after the first reported contact before rising;
with Down/trick held that case descends about 94 cm and first rises at 108 ms.
Java's coarser first sample already includes much of that contact/rotation/body
reconstruction, so its sampled post-contact descent looks very different.

This reproduces immediate and delayed-looking rebounds rather than assuming
all falls share one symptom. It does not prove the reported playtest event is
this case, or establish that the difference is acceptable. The whole-contact
sequence, support geometry and followed body angles are retained for subsequent
component investigation. No bounce-strength change, synthetic impulse delay or
settling clamp was added.

A bounded sweep also varies gap, fall speed, pitch, held controls and timing mode.
Even at the same 5° pose and downward speed 220, a 6 cm versus 40 cm initial gap
changes the first 120 Hz impact from all four wheels to one pair. In that example
the extra delay is one fine update; it is distinct from the longer steep settle.

Rust 21 Hz and 120 Hz use the same current flags in these comparisons. The raw
Java source control has its fixes disabled, so Java-versus-Rust differences must
not automatically be attributed to timestep alone. For example, the near-flat
peak body heights are about 70/109/104 cm for Java/Rust21/Rust120, while the steep
case reaches about 194/210/158 cm. These are body-origin heights, not invariant
rebound-energy or wheel-clearance measurements. The remaining angular/body
reconstruction and contact-policy differences need separate analysis.

```sh
cargo test -p nfm-sim near_flat_and_steep_landings_match
cargo test -p nfm-sim report_paired_landing_phases -- --ignored --nocapture
cargo test -p nfm-sim report_immediate_and_delayed_landings -- --ignored --nocapture
```

Reports write a summary sweep and per-phase paired CSVs in the temporary directory.
The paired files include followed visual angles as well as physical geometry.

## Historical rigid-patch investigation


The larger-fall reproduction establishes a real physics defect. It is not a
shadow animation: the simulation applies another upward impulse while its
reconstructed rigid car remains above the floor. The experimental path now fixes the inconsistent airborne contact geometry.
The ordinary source path remains available for comparison.

## Reproduction and evidence

Tornado starts with physical roll 40 degrees, pitch 25 degrees, a 75 cm normal
gap, downward wheel velocity 220 source units and forward velocity 282. It runs
neutral inputs at 120 Hz with experimental physics. The high initial velocity
isolates a large fall's contact state without requiring a long flight or a
particular ramp. The same case at downward velocity 80 did not expose this
remote final impulse; the earlier investigation stopped too low in the range.

| Event | Time | Mean vertical velocity after contact |
|---|---:|---:|
| First corner impact | 16.67 ms | +135.95 |
| Next pair impacts; initial rebound begins | 41.67 ms | -30.07 |
| Delayed last-corner impulse | 366.67 ms | -67.27 |

Velocities use the original units and sign: positive is down. The delayed event
changes mean velocity by -84.42, from +17.15 immediately before collision to
-67.27. It is large enough to reverse the car into a second upward flight.

At this last event, the closest rigid support point starts **50.68 cm above the
floor**, and ends **46.36 cm above it**. The origin moves only 3.97 cm downward.
The entire measured angular path plus origin travel and the original 5 cm
speculative reach permits less than **9.98 cm** of vertical approach. A real
rigid support point cannot reach this floor during that update. Restoring and
replaying the saved pre-step snapshot reproduces the identical result.

The 240 Hz version also shows a late impulse, at 300 ms with the nearest rigid
point still 25.64 cm above the floor before the update. This is not a claim that
every large fall or landing angle fails. The diagnostic covers five angles,
three descending velocities (80/220/600), two forward velocities and original,
ordinary and experimental timing paths.

## Where the inconsistency comes from

`Mad.drive` builds a rigid four-point patch, then advances each point vertically
using its own stored `scy[k]`. Ground response changes only the impacting point's
velocity. Alignment chooses an angle from that deformed patch, and reconstruction
rebuilds a rigid car; the point positions become rigid again next update, but
the independent velocities are retained.

In this case three points have already rebounded. The fourth retains a large
downward velocity from the original fall even while the actual car has bounced
upward. Every update puts that virtual point back onto the rigid car, then
lets it fall independently again. Eventually its single-update excursion reaches
the floor from well above it. Its reflection then changes the mean velocity
and launches the whole car upward: the reported delayed kick.

The authored angular-rate adaptation makes this coupling failure visible. The
ordinary 120 Hz path rotates quickly and completes its initial corner impacts
by 33.33 ms; the experimental path retains the unreflected corner velocity
until 366.67 ms. The authored/source path completes the corresponding impacts
in two updates (96.36 ms). Thus this is not established as an original-Java bug;
it is a mismatch between the adapted angular response and the retained source
point integration. An isolated angular-rate regression cannot qualify that
coupling by itself.

## Regression and fix

The active test computes a conservative rigid-motion bound:

```text
maximum point height change <= abs(origin delta Y)
                            + maximum anchor radius * total angular path
```

It includes every observed solver phase and the final physical pose, then adds
the existing 5 cm contact reach. If the rigid car cannot reach the floor and
remains clear afterward, a floor collision impulse is a failure. The tolerance
only covers numeric noise; there is no cross-rate height target or fitted limit.
The preceding engine fails at tick 44; the fixed path passes.

The experimental solver now predicts its passive angular increment with the
same authored response function used by final alignment. When no rigid support
point is inside an existing source support band, it constructs the free contact
patch from that predicted orientation and the integrated patch centroid. A
virtual wheel can no longer reach the floor independently of that airborne
shape. Final alignment still commits the free increment and observed contact
correction once, in the original solver order.

Near support, retain Java's compliant wheel patch. The boundary uses the existing
5 cm floor reach, 30 cm sloped-plane reach and authored tracker envelopes;
there is no new fall-speed threshold, timer or fitted distance. Applying the
rigid predictor even to supported wheels caused recovery and settling failures
in an earlier candidate, so it was rejected. A previous-contact flag alone was
also insufficient: a banked 60 Hz case retained that flag after its rigid
geometry had left the support band.

Stored wheel velocities, impact restitution and damage calculation are retained.
An earlier candidate derived impact velocities from rigid-point motion too;
it removed the ghost contact but nearly erased legitimate rebound, so that
candidate was rejected. The selected fix changes collision geometry, not bounce
strength. It introduces no additional rollback state or internal substeps.

For the saved large-fall case at 120 Hz, impacts now occur on ticks 2, 5 and 6
(16.67, 41.67 and 50 ms), with no remote tick-44 kick. The initial rebound reaches
mean upward velocity 83.99 source units, versus 103.00 in ordinary 21 Hz Rust;
this is an observation, not a new acceptance target. At downward velocity 80,
the corresponding initial upward rate is 22.04 versus 29.36 in ordinary 21 Hz
Rust: bounce parity remains unfinished. The regression also covers five poses, three fall
velocities, two forward velocities and four rates (21/60/120/240 Hz), requiring
both a real rebound and geometrically reachable floor impulses. Snapshot replay
checks the same state after restoration. Later genuine recontacts remain legal.

A before/after 20,208-row descriptive matrix covers four cars, five support
surfaces and authored ramps. Ordinary-path rows are unchanged. No new motion
alarms or nonfinite states appear. Rebound completion within the report window
changes in both directions (including fewer completed cycles overall), so this
is not a claim of improved aggregate bounce parity or recovery. Those reports
remain observations; the acceptance test targets the reproduced unreachable
floor impulse. The original Java fixture tests and GGRS replay test pass.

## Reproduction commands

```sh
cargo test -p nfm-sim --lib a_high_fall_cannot_rebound -- --nocapture
cargo test -p nfm-sim --lib floor_impulses_remain_reachable
cargo test -p nfm-sim --lib report_delayed_bounce_contacts -- --ignored --nocapture
```

The first two commands run the regressions. The last writes the bounded
`nfm-delayed-bounce.csv` in the system temporary directory.
It now includes high fall speeds, ordinary high-rate controls, physical/visual
angles, mean collision/grip/post-solver velocity changes and car height.
The simulation library reports 197 passed, 12 pre-existing failures and 42
ignored; its failing names match the preceding revision after excluding the
now-fixed ghost-contact regression. Content fingerprint v43 and protocol 90
prevent mixing physics builds. This qualifies the reproduced remote kick, not
every possible delayed bounce or all cross-rate landing behavior.

## Whole-rebound qualification

The [height/rotation/velocity follow-up](high-fall-rebound-analysis.md) measures
the remaining large-fall gap and identifies a smaller-fall regression caused
by the geometry fix (73 cm to 34 cm). Passing the reachability test did not
qualify preservation of the earlier bounce-height improvement. See that
follow-up before treating this landing change as ready for general acceptance.
