# Separating contact-closing rotation from the rest of a rebound

The [subsequent residual investigation](contact-residual-investigation.md) tests
whether discarded deformation or the current contact pass alone provides the
needed distinction. Neither simple substitution retains the desired behaviour.

This is a v107 investigation, not another runtime change. Some additional
rotation helps the final descending wheel reach the surface; total rotation
through an entire bounce cannot tell us how much of that motion serves this
purpose. The reports now separate free approach, initial reflections, the update
containing the last initial reflection, and subsequent motion.

The main findings in the saved controls are:

- Stretch changes the approach before any ground contact, not just the partial
  landing. In the large fall it brings the car nearly vertical before impact.
- It also increases rotation after all four channels are already rising. An
  identical-state continuation isolates that effect without a new contact or
  impulse and without changing the wheel channels or rebound translation.
- The visible model continues catching up with earlier physical rotation. Its
  post-contact turn is not identical to newly generated physical rotation.

These findings do not establish a minimum required angle, classify every extra
turn as a bug, or justify a runtime switch keyed to a landing phase.

![Physical and visible pitch around contact](figures/rebound-phases-v107.svg)

The graph uses independent Java final-state fixtures and the actual configured
Rust simulations. Triangles mark each channel having acquired its first negative
vertical rate at least once. This is not necessarily the first time all channels
are simultaneously rising. Euler angles are unwrapped to avoid counting a
360-degree representation change as a full flip; the plotted quantities are
pitch coordinates, not a rotation-matrix geodesic distance.

## Incoming orientation changes the collision we are comparing

The 20 m saved fall starts at roll 20°, pitch 65°, forward channel 240 and
vertical channels `[95, 95, 155, 155]`, with neutral controls. These are deliberately
unequal virtual-wheel channels, not a perfectly uniform free fall. The fixtures
are the same `high2000` control used in the delayed-rebound investigation, not
an exact recording of the user's controls.

| Model | Pitch just before first-contact update | Pitch after last initial reflection | Pitch travel during initial reflection interval | First-to-last reflection interval |
| --- | ---: | ---: | ---: | ---: |
| Java | 74° | 13° | 61° | 48 ms |
| Rust 21 Hz, compression | 75.87° | 25.25° | 50.62° | 95 ms |
| Rust 21 Hz, stretch | 89.76° | 166.12° | 76.36° | 95 ms |
| Rust 120 Hz, compression | 76.76° | −7.34° | 84.44° | 550 ms |
| Rust 120 Hz, stretch | 90.03° | 215.27° | 125.24° | 108 ms |

The last column explains the useful part of the extension: compression-only at
120 Hz leaves a late corner for much longer. But the stretch trajectory already
has a different incoming pose. Comparing the final bounce alone confounds that
change with the contact response.

A controlled approach comparison restores the **same compression-only snapshot
one update before first contact**, including position, physical/followed angles,
channels and RNG, and then uses stretch. At 120 Hz the last initial reflection
still completes at the same absolute 683 ms mark (108 ms after first contact),
but final pitch is −39.22° rather than 215.27°. Initial-interval pitch travel is
117.33°, so extra turning within the reflection interval remains even with the
matched approach. At 21 Hz the matched-approach variant ends this interval near
−1.69°, rather than the natural stretch trajectory's 166.12°.

This experiment does not implement "enable stretch on landing." It identifies
how much the changed approach contributes before choosing any model correction.
It also does not say that the matched outcome is the uniquely correct landing.

## Identical-state continuation after the last reflection

For the 120 Hz controls, freeze the natural stretch trajectory immediately after
its last initial reflection. All four stored vertical channels are negative.
Start two fresh simulations from that exact dynamic state, differing only in the
existing wheel-rotation comparison setting, and observe twelve further ticks.

| Saved control | Continuation | Pitch travel over 100 ms | Visible model pitch travel |
| --- | --- | ---: | ---: |
| 75 cm fall | Stretch | 9.89° | 38.77° |
| 75 cm fall | Compression | 2.08° | 34.72° |
| 20 m fall | Stretch | 23.49° | 53.23° |
| 20 m fall | Compression | 2.08° | 41.91° |

In both saved controls, neither continuation encounters ground contact or a new
reflection during this window. Every corresponding stored vertical channel is
bit-identical. The largest centroid differences are approximately
0.000053 cm and 0.000040 cm, consistent with float reconstruction roundoff.
The initial last-wheel timing and the motion before it are identical by
construction.

Thus the later angular difference is not required to cause the **earlier**
remaining-wheel contact. That causal observation does not prove all later spin
is undesirable: some continued rotation could reasonably represent momentum.
The compression continuation is a control, not a target angle to tune toward.

The visible model's 41.91° turn in the large-fall compression continuation,
despite only 2.08° of further physical pitch travel, illustrates the existing
body follower catching up with the saved physical pose. Reducing subsequent
physical rotation alone would not erase that earlier turn. This is not evidence
that the already time-adapted body follower should be changed to hide the motion.

## What the stored channels explain

All channels rising does not make their **differences** zero. Common gravity
changes their mean but does not remove their relative rates. The current
negative-domain response therefore continues to find angular motion in free
flight. Java's source curve gives stretched pairs only its weak fallback;
our extension gives that same persistent relative motion a stronger response.

This is not a second impulse hidden inside reconstruction. The controlled
continuations have the same channels and no contacts. Nor does the current
extension only operate on opposite-sign channels: unequal channels can drive it
before impact and after all wheels have reflected. It is a broader change to
the free-motion response than just completing a partial rebound.

A free-motion check also adds the same upward or downward velocity to all four
channels, keeping their differences and pose fixed, with the car far from every
surface. The angular response is unchanged even when the channels change from
opposing signs to all rising or all descending. This is a useful invariance of
this relative-motion rule: a common vertical boost is not an angular input.
A simple opposite-sign filter would break that property. Surfaces can change the
situation through their relative motion and contact geometry, but a sign count
alone does not describe that coupling.

The next model question is how free virtual-wheel motion and contact-induced
relative motion should contribute to chassis rotation. A coherent correction
must preserve the useful closing response without inadvertently strengthening
unrelated free-flight motion. These observations do not yet supply a unique
transfer law. No phase filter, angular damping coefficient, angle cap or new
persistent state is added by this investigation.

## Observer contracts and reproduction

The observer records each channel's first negative sample independently from
simultaneous all-negative motion. It records the first flagged contact return
only after an unsupported sample, rather than treating continuing contact as a
new landing. Missing returns remain explicitly censored. It keeps before-last,
last-update and after-last angular travel separate, and includes an interior
unsupported-step subset. Whole-step boundaries are not presented as exact
sub-tick contact times.

The short comparison window is the nearest whole-tick duration to two authored
Java updates: 96.36 ms for Java, 95.24 ms at 21 Hz and 100 ms at 120 Hz. No
sub-tick interpolation is used. Whole-flight totals with different or censored
windows must not be used as equal-duration angular-rate comparisons.

The optional operator delta is computed **after strongest-pair selection** for
both policies at the same solver input. Summing the extension of the winning
pair alone would be wrong if the optional rule changed which pair won. This
operator delta is not an energy or impulse budget and need not equal the final
pose change after source snapping and other bookkeeping.

```sh
cargo test -p nfm-sim --all-features --lib report_rebound_ -- --ignored --nocapture --test-threads=1
```

The reports write `nfm-rebound-phase-rotation.csv`,
`nfm-rebound-phase-timeline.csv` and `nfm-rebound-after-last.csv` to the system
temporary directory. The matched-approach rows are explicitly labelled; their
histories begin at the saved approach snapshot.

Six active checks cover phase classification, angle wrap/censoring, agreement
of the observer with the independent Java timelines, source pair-selection
semantics, identical-state/no-new-impulse continuations of the two saved
rebounds, and free-motion invariance under a common vertical boost. All 630 simulation unit tests and 36 integration tests pass, as does
strict all-target/all-feature simulation Clippy. Runtime physics, defaults and
race agreement v107 / wire 146 are unchanged. The three previously documented
real-content AI regressions are not changed by this diagnostic-only work.
