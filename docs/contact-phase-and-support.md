# Contact phase, rotation timing and grip after departure

This follows the [whole-rebound investigation](high-fall-rebound-analysis.md).
It fixes one separate support-bookkeeping defect in experimental physics.
No rotation-law change, restitution tuning or penetration multiplier from the
trials below is retained.

## Penetration is sampled in time

At first contact, approximate depth is normal approach speed multiplied by the
unresolved part of the current step, plus any existing overlap. Java's large
steps can therefore reach several corners well inside the floor before its
first contact pass. Higher rates detect shallower, more separated contacts.

The flat-floor restitution formula does **not** use depth directly. It reflects
the stored incoming vertical velocity using car bounce and current roll/pitch.
Depth changes the contact set, subsequent inferred rotation, and positional
projection. These can change the apparent bounce without a penetration-based
restitution term. Ramp feedback is different: it does use depth, and its earlier
inverse-timestep amplification was removed separately.

Moving a penetrated point to the floor is positional repair, not an additional
velocity impulse. The centroid shifts because the repaired points are used to
reconstruct the car. That is part of resolving the overshot motion; it should
not simply be called a spring force or multiplied up to match coarse steps.

## Hold incoming speed fixed and sweep contact phase

The new actual-simulation report uses 20 evenly spaced substep phases, four
poses, two incoming speeds (80/220) and five timing paths. For each rate, set
initial gap to `incoming * h * phase` and initial downward speed to
`incoming - 7*h`; every case reaches its first contact on the first update
with the same incoming speed. Source positions retain Java's integer narrowing.
This samples equivalent fractions of a step, rather than identical initial
gaps across rates. It isolates tick phase from gravity accumulated during a
long approach. Phase index, installed position and incoming speed are reported.

With Tornado at roll 40°, pitch 25°, incoming speed 220 and forward speed 282,
the source path produces **353.7–914.8 cm** peak clearance across these phases.
Its completed initial mean upward velocities span **68.8–122.1** source units.
Three source phases (indices 0, 9, 19) were independently executed with the
parameterized Java runner: origin Y, completed rebound velocity, peak clearance
and accumulated roll/pitch agree with the source simulation. Their clearances
are 595.46, 809.89 and 804.25 cm, respectively.

Thus one source trajectory is not a phase-independent target. But this does
not dismiss the high-rate deficit: after the support fix, experimental 120 Hz
still produces only **276.6–579.8 cm** in the corresponding angled phase sweep,
with median 297.3 cm versus source median 595.5 cm. These ranges are descriptive
observations, not new acceptance budgets.

## The rotation problem is not solved by an extra dt multiplier

Passive free rotation already uses an authored angular-rate clock. Contact
rotation retains a nonlinear compression map:

```text
Phi(shortening) = asin(sqrt(clamp(shortening, 0, 1)))
```

Near zero compression, `Phi(s)` grows like `sqrt(s)`. If a sequence supplies
shortenings proportional to `h`, applying that map each step can make accumulated
rotation grow with update frequency. However, actual projection can also remove
existing overlap or change the contact set; it is not universally proportional
to elapsed time. The earlier [clock derivation](compression-response-clock.md)
and [rate split](authored-angular-rate.md) describe related free-motion trials.

The saved large fall has a concrete contact-rotation event at 120 Hz: tick 3
turns from roughly 33.9° roll to 16.2° while projecting an already-reflected
corner, with no new reflection impulse. Geometry and the independently stored
wheel velocities describe different trajectories there.

Several counterfactuals were tested and discarded. For the saved combined
landing (downward speeds 80/220, gap 75, forward 282) at 120 Hz:

| Trial | Small-fall clearance | Large-fall clearance | Reason not retained |
|---|---:|---:|---|
| Starting engine | 33.9 cm | 489.4 cm | Reference for these trials |
| Multiply contact angular increment by h | 10.4 cm | 253.1 cm | Last initial reflection delayed to 533 ms; reachability/recovery regressions |
| Normalize projected displacement by h, then scale response by h | 12.1 cm | 252.5 cm | Weaker rebound and additional landing/recovery failures |
| Use projected-edge angular change | 59.2 cm | 205.0 cm | Larger fall and low-rate motion deteriorated |
| Apply trajectory-derived contact impulses to the stored rates | 41.7 cm | 2,136.4 cm | Repeated responses greatly amplified launches |

These are diagnostic interventions, not a search for the largest height.
The first trial keeps the next two contacts steep and strengthens their
impulses, but the final corner retains its downward rate until a much later
contact. Gravity during that delay weakens the completed rebound. Slowing
rotation in isolation therefore does not repair the inconsistent corner state.
The work remaining is to make that contact/rotation coupling coherent without
restoring unreachable contacts or losing the smaller fall's legitimate rebound.

## Fixed: grip from a preceding contact while already airborne

An upright control case has no rotation at all, so its rate difference cannot
be blamed on the compression map. All four wheels reflect at the same update
with identical upward velocity. The next free trajectory moves them off the
floor, but Java's previous `mtouch` flag still runs the tyre-grip pass. At full
power this changes the mean vertical velocity by 15 source units in one native
update. At 120 Hz the adapted grip rate changes it by only about 2.59, because
the stale flag lasts a much shorter interval.

The source order is [Mad.drive L702–870](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L702).
This is a support-duration artifact: the per-time grip rate itself was already
scaled. Unscaling that rate or inventing a fixed-duration post-landing pull
would retain tyre forces after the car has left support.

Experimental movement now checks the current free contact patch before running
ground grip. A point must remain inside an existing floor/plane support band
and must not be separating along that plane's normal. Otherwise the preceding
support flag is cleared for this grip pass. Floor projection, bounce/damage
coefficients and the compression response are unchanged. The original baseline
path retains source ordering for parity comparisons.

The shared support query handles the global floor, raised flat trackers and
slopes with their existing reaches/envelopes. Positional overlap repair remains
independent: leaving support does not disable collision correction. No new
threshold, timer, interpolation coefficient or persistent state is introduced.

With fixed incoming speed 220, upright phase-sweep results are:

| Path | Mean upward velocity at impact | Clearance before | Clearance after |
|---|---:|---:|---:|
| Experimental 21 Hz | 44 | 61.6 cm | 117.3 cm |
| Experimental 120 Hz | 44 | 119.3 cm | 134.5 cm |
| Experimental 240 Hz | 44 | 128.5 cm | 136.4 cm |

All 20 phases at each rate have the same upright result. The residual difference
is the semi-implicit gravity integration: before the next position step,
velocity receives gravity. Its coarse steps lose more ascent distance. The
continuous reference height for upward speed 44 and gravity 7 in authored units
is `44²/(2*7) = 138.3 cm`. No height target was used to select the support fix.

This deliberately increases low-rate upright bounce compared with Java. It
removes airborne tyre grip; it does not claim perfect source feel. If extra
flat-landing absorption is desired later, it should be represented explicitly
at contact. The saved angled large fall remains approximately 489 cm, and the
smaller 120 Hz regression remains approximately 34 cm: this fix is not presented
as resolving either of those problems.

## Validation and reproduction

The new floor/raised-platform regression runs actual impacts at 20, 21, 60, 120
and 240 Hz, then verifies that the departing rebound receives no grip-induced
velocity change. It fails with the previous movement code and passes now.
The slope regression checks departures while still inside the generous source
contact band, so merely being nearby cannot incorrectly preserve grip. Both
restore/replay the snapshot. The existing small-step rebound failure now passes.

The complete simulation library reports 201 passed, 11 pre-existing failures
and 44 ignored, with no newly failing names. A 20,208-row comparison adds no
motion alarms or nonfinite states; all ordinary/source rows are unchanged.
Java fixtures, seeded GGRS restore/replay, strict Clippy and protocol checks
pass. Content fingerprint v44 and protocol 91 reject mixed simulation builds.

```sh
cargo test -p nfm-sim --lib a_departing_rebound
cargo test -p nfm-sim --lib leaving_a_sloped_support
cargo test -p nfm-sim --lib report_landing_tick_phase -- --ignored --nocapture
cargo test -p nfm-sim --lib report_high_fall_rebound -- --ignored --nocapture
```

The phase report writes `nfm-landing-tick-phase.csv` in the system temporary
directory. The Java step runner accepts an additional optional gap after
`model descent forward ticks roll pitch`; existing fixture arguments and
outputs remain unchanged.

## Early-turn follow-up

The [fresh-crossing reproduction](early-contact-turn.md) exposes a concrete
inconsistency introduced by rigid prediction: a point crosses down through the
floor while response still uses its old upward rate. The new active regression
fails on the current solver. Trial corrections improved selected landings but
failed broader bounce/recovery checks, so no additional production change was
retained.
