# Stage-26 approach to the low-rate touchdown alarm

This investigates the remaining Tornado Shark, throttle-only, 20 Hz motion
alarm after the [stretch/contact correction](stretch-contact-projection.md).
It adds observations and an independent Java fixture. Runtime physics, defaults,
agreement versions and the existing motion-alarm thresholds are unchanged.

## Two different effects precede the contact

Both compression-only and stretch runs reach a near-vertical posture during the
long fall. Their independent trajectories differ already after the first jump.
They therefore reach the second ramp at different positions within an update,
with different launch channels. At their respective takeoffs the front/rear
channel difference is approximately +8.65 for compression and -9.29 for stretch.
It would be incorrect to attribute that difference just to the final touchdown
or to compare their later orientations as if they shared a launch state.

Restore the stretch run's recovered flat-road state at update 70 into both
response modes instead. Their complete snapshots remain identical through update
141, including the second ramp and takeoff. The added stretch branch contributes
no rotation in this recorded interval. This is a controlled observation, not a
promise that every ramp suppresses stretching.

The first difference after that handoff occurs in free flight at update 142:
the source weak turn is about -1.04 degrees, while stretch applies about -2.73
degrees. The extra approximately -1.69 degrees is exactly the recorded stretch
contribution. The velocity channels are bit-identical and no contact projection
occurs on that update. This is the selected negative-compression model doing
what it was designed to do, rather than a hidden contact impulse or an omitted
time multiplier.

In the independently started compression run the car becomes steep nose-up;
in the stretch run it becomes steep nose-down. During a long fall even Java's
weak unequal-channel turn can accumulate substantial rotation. The added
response changes the trajectory and the approach to contact, not just a single
reported alarm value.

## The final large turn does not come from stretching

At update 206 in the stretch run:

| Phase | Physical pitch |
| --- | ---: |
| Before contact | -91.001 degrees |
| After compression | -172.943 degrees |
| After the original near-flat rule | 180 degrees |

All four temporary probes project onto the floor during this coarse update.
The pair has **positive** normalized compression, about 0.96334. Its angular
candidate is about -81.94 degrees, with zero stretch contribution. The existing
near-flat rule completes the turn. Restoring the same pre-contact snapshot into
compression-only produces the same contact turn.

## Independent original-Java reproduction

`LandingStepRunner` now also executes a controlled near-vertical Tornado fall:
pitch -91 degrees, mean incoming channel 272, front/rear spread -4.5, forward
speed 210, nearest-probe gap 37, throttle held, and four original updates. The
pinned, unmodified `Mad.drive` produces:

```
projected:     -91 degrees, all four probes at Y=250
aligned:     -179 degrees, channels already reflected
reconstructed: 180 degrees, original near-flat snap applied
```

The checked-in `landing_vertical_touchdown_steps.csv` contains all 28 phase
observations. Rust's source-step path matches them. The traced Java subclass
also checks each completed update against the uninstrumented original method.
This is a deliberately seeded representative contact, **not an original-Java
recording of the entire stage-26 run**. It confirms that the large compression
turn and snap are native mechanics; it does not establish their frequency in
ordinary play or qualify the whole arbitrary-rate extension.

The fixture's entry observation is outside `drive`. Rust's internal entry hook
is after capsized classification, which can select a different support offset
for this pose. The focused test observes the same external entry boundary and
uses the actual capsized support offset for its final observation. No solver
state or expected Java output is changed to reconcile these observation clocks.

## Retiming the same pre-touchdown state

The report restores the exact update-205 snapshot at each rate. Both modes have
the same largest physical turn over the following half-second:

| Rate | First reflection | All initial channels reflected | Largest physical update | Largest displayed-angle update |
| ---: | ---: | ---: | ---: | ---: |
| 20 Hz | 50 ms | 50 ms | 89.00 degrees | 90.02 degrees |
| 21 Hz | 47.62 ms | 47.62 ms | 89.00 degrees | 89.99 degrees |
| 60 Hz | 16.67 ms | 66.67 ms | 31.13 degrees | 12.56–12.76 degrees |
| 120 Hz | 8.33 ms | 66.67 ms | 15.57 degrees | 6.96 degrees |
| 240 Hz | 8.33 ms | 70.83–75 ms | 7.78 degrees | 3.61 degrees |

The coarse update groups contacts; finer updates resolve them separately and
apply smaller angular increments. Subsequent trajectories still differ. This
table is not a claim that all rates have identical landings, or that their final
poses after half a second should match exactly.

## Conclusion and reproduction

This case supplies no evidence for another missing rate conversion or an extra
stretch contribution during touchdown. No new physics correction is introduced.
The broad motion alarm remains visible, but this particular result is now
qualified as a native grouped-contact turn reached through a model-dependent
approach. Whether the extra passive airborne rotation feels appropriate remains
a playtesting question; an arbitrary angle ceiling would conceal the mechanics
measured here.

```sh
cargo test -p nfm-sim --all-features --lib ramp_entry::whole_track
cargo test -p nfm-sim --all-features --lib ramp_entry::whole_track -- --include-ignored
NFM_JAVAC=javac cargo run -p nfm-tools -- oracle reference/multiplayer-java
```

The optional reports write `nfm-stage26-approach-timeline.csv`,
`nfm-stage26-approach-phases.csv`, `nfm-stage26-approach-pairs.csv` and
`nfm-stage26-shared-touchdown.csv` under the system temporary directory.
