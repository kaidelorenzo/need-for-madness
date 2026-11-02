# Grapefruit Power: takeoff height and visible ground clipping

The initial investigation below reproduces the playtesting reports on model
v78 / protocol 125. The [retained v79 follow-up](#retained-squared-shortening-clock-v79)
implements a consistent squared-shortening clock on the experimental path.
Passing the active suite does not qualify every remaining visual defect.

## Reproduce

```sh
cargo test --locked -p nfm-sim --all-features --lib report_grapefruit_power_first_jump -- --ignored --nocapture
cargo test --locked -p nfm-sim --all-features --lib report_landing_visible_pose -- --ignored --nocapture
```

Reports write bounded CSV files in the platform temporary directory:

- `nfm-grapefruit-phases.csv`: actual stage-4 first-jump phases, physical and
  followed angles, wheel channels, driving speed and contact flags.
- `nfm-grapefruit-slopes.csv`: per-wheel slope response, including depth before
  travel as well as observed depth. This distinguishes existing overlap from
  movement-generated contact.
- `nfm-landing-visible-pose.csv`: three-second flat-floor drops at 30, 60 and
  120 degrees, with physical/visible anchors and actual visible body-panel
  clearance. The independent height transform uses source roll/pitch order.

The ramp setup starts at x=0, z=7000 with full power and the selected car's top
gear speed, holding throttle. It loads stage 4 and the original car models.
The printed downstream air sample is **not** the first contact-release event:
it is taken after z=13200. Peak height uses the existing origin-minus-wheel-offset
convention, not a rigid-body terrain clearance measurement.

Source rows execute Rust's source-step path. Existing independent Java fixtures
qualify that port's covered operations; these new full-scene reports are not
independently executed Java recordings.

## Observations on the unchanged model

| Car | Source-step first peak | Experimental 21 Hz | Experimental 120 Hz | Experimental 240 Hz |
| --- | ---: | ---: | ---: | ---: |
| Tornado Shark | 12.06 m | 14.56 m | 7.12 m | 5.80 m |
| Lead Oxide | 17.31 m | 14.01 m | 7.32 m | 5.75 m |

Initial approach phase matters: the isolated small dirt-ramp report produces a
different source peak. Do not mix that isolated result with this actual-track
setup or fit a launch multiplier to either endpoint.

At z approximately 11000, Tornado's physical pitch is about 32 degrees on the
source step, 30 degrees at experimental 21 Hz and 8 degrees at 120 Hz. Mean
upward channels are approximately 134, 125 and 58 authored units respectively.
The discrepancy develops while climbing, before the ballistic portion.

The 60-degree flat-floor drop exposes a second defect. Maximum visible body
panel intrusion is about 48 cm at experimental 21 Hz, 39 cm at 120 Hz and 14 cm
at 240 Hz. Source and ordinary 21 Hz have no visible panel intrusion in this
specific setup. At the worst experimental point the physical and followed roll
agree: visual lag alone does not explain it. The still-descending pair and its
later reflection must be traced, rather than lifting the rendered car.

## Initial v78 trial (superseded below)

The experimental response evaluates virtual chords extrapolated over an entire
authored update. During a shorter tick, a wheel pair can genuinely compress,
while that extrapolated chord has already crossed its shortest length and
stretched again. The authored-length endpoint then selects a weak response
despite the current compression. Reflection, pair rotation and the second
contact interact, so this affects both ramp ascent and staggered landings.

A trial normalized the **observed squared shortening**, rather than extending
the displacement vector before measuring its length. For a free pair with
vertical separation `dy`, relative vertical channel `u`, rest span `L`, and
elapsed authored time `h`:

```text
observed squared shortening = -(2*dy*u*h + u*u*h*h) / L²
normalized shortening       = -(2*dy*u   + u*u*h)   / L²
```

At h=1 this retains the unrounded source magnitude. For contact, the trial
applied the same scalar clock to free, geometrically repaired and projected
edges, preserving the source velocity guard and pair arbitration. It introduced
no launch gain, rebound multiplier or rendered height correction.

In the trial, Tornado's 120 Hz stage-4 peak rises from 7.12 to 12.38 m and Lead
Oxide's from 7.32 to 11.32 m. The 60-degree landing's maximum visible intrusion
falls from 39 to about 4 cm. At 240 Hz substantial discrepancies remain.
Disabling full-patch orientation fitting alone does not improve the original
120 Hz launch. Simply reverting slope feedback also changes launch height, but
does not identify the correct extension.

The trial is preserved as an investigation, not silently substituted for the
current model. Thirteen unit assertions encode the preceding response clock or
its saved outcomes and need contract-level review. The broader trial also fails
`experimental_nimi_clears_the_stretch_wall_and_its_adjoining_rails` and
`mixed_stage_one_racers_keep_a_front_pack_despite_contact`. Those checks were not
relaxed. These failures do not invalidate the candidate solely because their
endpoints changed; they identify the next comparisons needed before claiming a
coherent replacement. Source fixtures and broad motion checks still passed in
the trial.

## Green-road artwork is a separate rendering mismatch

`bumproad.rad` has raised visible vertices (up to 70 cm above its placement
plane), but its roughness tracker has zero vertical radius. Mad.drive resolves
the flat floor and assigns random upward wheel channels; it does not collide
with those visible triangles. AI v24 removes the former generated `DriveSurface`
triangles from AI queries too, so its support heights match the movement solver.

Java draws whole objects in painter order. Its road's `grounded` distance weight
pushes it behind cars, so a raised road polygon cannot occlude a car drawn later.
See [ContO's distance weighting](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1450)
and [GameSparker's object sorting](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L919).
Bevy instead depth-tests the actual raised geometry, exposing the mismatch.

Preserving that intent requires a deliberate artwork/depth-layering policy.
Making the bumps solid terrain would change Java's physics; rendering cars over
every object would break wall occlusion. No global depth override, extra camera,
terrain collision change or flattening of artwork was added in this review.

## Retained squared-shortening clock (v79)

Model v79 / protocol 126 retains the correction under `experimental_scaling`.
The ordinary/source path, floor and slope projections, slope velocity feedback,
grip strength, impulse coefficients and random events are unchanged. There is
no new flag, persistent state, launch boost, height correction or angle ceiling.

The final implementation makes free motion, contact magnitude and shortening
classification use the same scalar clock. A changed contact edge supplies the
total response; diagnostic free/contact contributions compose to that total.
The first trial mixed an analytic free rate with an independently rounded
free-angle subtraction. Removing that inconsistency avoids spurious differences
near rigid rest length. Both AI failures reported above now pass, with the
same presets, race budgets and collision behavior requirements.

The new checks are:

- Two component tests isolate short-tick compression whose authored extrapolation
  has already stretched, the native endpoint, and the derived small-step limit.
- Thirty-six real fall episodes check mirrored 30/60-degree banks at
  60/120/240 Hz, two initial heights and two descent channels. During a contact-free step after first impact, actual compression
  must generate its derived turn, passive channels must change only by gravity,
  and saved-state replay must be exact. The old code fails at 120 Hz / 60 degrees:
  it turns only 0.173 degrees instead of the derived 15.566-degree response.
- Existing native source comparisons, contact/reflection checks, full-track
  motion alarms, racing requirements and rollback tests remain active.

Tests tied to the old extrapolation now evaluate the new scalar contract.
In particular, `roll*h` was a reference-clock bound, not a geometric limit on
one actual step. Its fixture now checks that the car turns toward flat without
crossing it; broader motion limits are unchanged. Saved-overlap reproduction
remains mandatory on the unchanged ordinary path, but an experimental revision
may remove that saved overlap. Decomposition still runs on observed overlaps.
The Nimi touchdown test now restores its frozen pre-impact state rather than
assuming that 205 ticks of an evolving ramp trajectory still reach it.
No failing physics scenario was disabled or assigned a larger time budget.

### Current observations

| Observation | v78 experimental 120 Hz | v79 experimental 120 Hz | Source-step reference |
| --- | ---: | ---: | ---: |
| Tornado first stage-4 jump peak | 7.12 m | 12.38 m | 12.06 m |
| Lead Oxide first stage-4 jump peak | 7.32 m | 11.32 m | 17.31 m |
| 60-degree drop: maximum visible panel intrusion | 38.62 cm | 4.02 cm | none observed |

These endpoints are observations, not fitted acceptance targets. At 240 Hz the
same jump peaks remain about 7.63/7.59 m and that landing still shows 10.68 cm
intrusion. The 21 Hz simultaneous-contact drop remains unchanged at about
47.89 cm intrusion. Source contact grouping is phase-sensitive, so these
remaining cases need their own short traces.

At the worst remaining 120 Hz intrusion, the physical anchors are about 0.39 cm
above the floor while the followed visible anchors reach about 19.92 cm below
it, with roughly 31.87 degrees of roll lag. That is now a distinct visual-pose
issue; do not compensate by changing restitution or increasing launch strength.
The green-road artwork/depth mismatch above is also unchanged.

Verification: all 333 simulation units pass (65 existing ignored reports), all
active simulation/content targets pass, including both previously failing AI
scenarios, and independent Java fixture verification passes. Reports remain
available to measure the unresolved cases without hiding them behind arbitrary
cross-rate endpoint tolerances.


## Body pose following (v80)

The [follow-up](body-pose-smoothing.md) replaces the experimental continuous-time
body follower with Java's correction once per simulation update. Mirrored
30/60-degree drops at 60/120/240 Hz now keep visible panels above the floor
whenever the physical panels are clear. The saved 60-degree drop has no observed
visible panel intrusion at 120 or 240 Hz, versus 4.02/10.68 cm under v79.
The first-jump peaks above are unchanged. This is not extra bounce strength.
The coarse simultaneous-contact overlap and inverted-body overlap remain;
green-road artwork/depth handling is unchanged.


## Ground rendering baseline

The support-plane relief material from `4fbd512` and its shader-import repair
from `09c2312` have been removed. The earlier constructed rendering case did not
establish that a special material was necessary after the physics repairs, and
it introduced flickering once the shader was drawable. A stale-code playtest
must not be treated as evidence against the newer physics baseline.

Current playtesting confirmed raised, non-solid rough-road artwork still covers
cars under ordinary depth rendering. The initial flattening and later 5 cm cap
have now been replaced with full source geometry and explicit draw ordering.
[The current design](rough-road-presentation.md) draws painter-sorted relief
after genuine ground but before cars and solid objects, in the same opaque pass.
It uses standard Bevy shading without a new relief shader, camera or render
target. Offscreen visibility tests pass on software Vulkan, including grazing
views; laptop playtesting and performance checks remain useful. Solid ramps,
physics and the independent bug-fix flag are unchanged.


## Controlled takeoff baselines (v81)

The [floor-rebuild repair](floor-rebuild-repair.md) removes reintroduced anchor
penetration after an observed floor contact. It does not solve ramp takeoff.
The new `report_takeoff_baselines` distinguishes unmodified source timing,
source timing with Java bug repairs, experimental motion at exactly one authored
update, and configured rates. All use the same actual stage-4 approach and cars.
`report_takeoff_phase_sensitivity` repeats twelve starting offsets across one
reference update's forward travel. These are reports, not fitted height budgets.

| Twelve-phase mean peak | Raw source clock | Source clock, bug fixes | Experimental 21 Hz | Experimental 120 Hz | Experimental 240 Hz |
| --- | ---: | ---: | ---: | ---: | ---: |
| Tornado Shark | 14.46 m | 12.41 m | 13.16 m | 12.30 m | 7.53 m |
| Lead Oxide | 13.56 m | 12.97 m | 13.21 m | 10.67 m | 7.55 m |

Raw source Tornado peaks range from 9.38 to 21.79 m across those offsets.
Consequently a single source peak cannot establish an across-rate gain. Source
origin drift and contact-direction/grip bug repairs also change trajectories;
keep those choices explicit rather than blaming their effects on subdivision.
These source-clock rows execute the Java-qualified Rust source path, not newly
recorded independent Java whole jumps.

There is still a systematic rate issue: Lead Oxide is lower at 120 Hz, and both
cars are lower at 240 Hz. The ledger locates the divergence during ramp climb,
where physical pitch, outgoing channels and projected vertical travel differ.
At a saved Tornado sample near z=10974, 240 Hz has about 15 degrees pitch and
54 cm/update upward channels while the projected motion rises at about
126 cm/update. Some geometric correction without equivalent momentum is also
present in Java, so that gap alone does not justify replacing the slope law.
The next component comparison should isolate ramp contact grouping, pitch
response and velocity feedback from identical short entry states. No launch
multiplier, restitution gain or native-clock emulation is introduced here.
