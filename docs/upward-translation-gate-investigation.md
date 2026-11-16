# Withholding shared upward travel until all wheels rise

This investigation tests a proposed alternative to stretch rotation. Individual
wheel velocities and their contact laws stay intact; a common upward translation
is withheld while any wheel velocity still points downward or is zero. Stretch
is disabled for this candidate. Everything added for the experiment is compiled
only in tests. Runtime/default physics, snapshots and agreement remain v107 /
wire 146.

The result is useful but incomplete: the candidate removes the separate early
rise in the saved 120 Hz delayed-bounce controls without adding stretch rotation.
It leaves a substantial wait before the complete rebound and can also pause an
unsupported ascent after an otherwise completed rebound.

The [subsequent three-contact investigation](three-contact-rebound-investigation.md)
examines a shared chassis response to real contacts instead of withholding motion.
It distinguishes current support from earlier hits and motion inference from an
actual impulse law.

## Precisely what was tested

At the existing free-prediction boundary, after gravity and ordinary travel:

```
travel_i = predicted_y_i - starting_y_i
mean_travel = mean(travel_i)
if any vertical channel >= 0:       # positive Y points down
    withheld = max(0, -mean_travel)
    predicted_y_i += withheld       # same translation at all four corners
```

This changes only the common vertical component of predicted travel. It preserves
pairwise probe differences before contact and does not overwrite the channels.
Subsequent contact projection, restitution, source compression rotation and body
reconstruction run normally. Different later contacts can of course produce
different later velocities.

The decision uses the current, post-gravity channels at free prediction. A
reflection produced by this update's later contact pass affects the next
prediction. Contact corrections remain allowed to lift the body: suppressing
those as well could deliberately leave it inside the floor. This is therefore a
specific, source-boundary implementation of the idea, not a claim to test every
possible placement of an upward-motion clamp.

The thread-local test scope restores itself after normal return, nesting and
unwinding. The disabled scope does not modify the normal prediction path. There
is no persistent landing state, age window, angle cap or new runtime setting.

## Matched delayed-bounce controls

Each policy starts from the identical compression snapshot immediately before
first contact. The two existing neutral Tornado Shark controls have roll 20°,
pitch 65°, channels `[95, 95, 155, 155]` at initial setup, and forward speed 240
in source units. Their initial clearances are 75 cm and 20 m.

| 120 Hz control | Policy | Last initial reflection after first contact | Actual body rises during the initial-reflection observation |
| --- | --- | ---: | ---: |
| 75 cm fall | Compression | 408 ms | 2 |
| 75 cm fall | Translation gate | 367 ms | 1 |
| 75 cm fall | Stretch | 142 ms | 1 |
| 20 m fall | Compression | 550 ms | 2 |
| 20 m fall | Translation gate | 350 ms | 1 |
| 20 m fall | Stretch | 108 ms | 1 |

Here "last initial reflection" means that every channel has been negative at
least once since first contact, distinct from all four being negative together.
Both events happen on the same sampled update in these particular controls.
Body rises count direction changes of the reconstructed rigid-anchor centroid,
rather than reversals of the mean channels alone. This is neither a single free
probe nor the followed rendering pose, and is not a mass-calibrated centre of mass. The initial-reflection observation ends two authored updates
(about 100 ms) after the last initial reflection. This boundary is diagnostic;
it never drives the gate.

The gate's initial-window accumulated pitch travel is close to compression:
about 70.6° versus 71.5° for the 75 cm control, and 82.4° versus 86.5° for the
large fall. It does not obtain its improvement by adding the large stretch turn.

But the body does not immediately complete its rebound. In the large-fall trace:

- At about 117 ms, the common upward travel is withheld.
- It stays withheld for 225 ms, while the last wheel still descends.
- At about 342 ms, the mean ceases to request upward travel; the body can descend.
- At 350 ms, the remaining wheel finally reflects.

Thus the two-rise symptom partly becomes a pause before one later rise. This is
an improvement in one sense, but it does not solve the remaining-wheel delay.

## The gate can close again after the full rebound

A wheel's velocity direction is not a lifetime record of its bounce. During an
unsupported ascent, gravity can turn one channel downward before the other
three. The same rule then cancels the mean upward travel again, with no new
collision.

In the large-fall gated control this happens about 592 ms after first contact.
The centroid remains near the same height for roughly 242 ms before downward
travel resumes. There are 29 withheld updates after the last initial reflection
within this first rebound. Restricting observations to the early landing window
would miss this effect.

A separate counterfactual translates a saved mixed-channel state upward by
163.84 m, retaining its history and velocities. Both policies remain entirely
unsupported during the observation. Compression rises about 7.90 cm; the gate
withholds travel for 75 ms and its apparent rise is only about 0.002 cm, consistent
with coordinate roundoff at that translated position. Neither policy ever has
all four channels pointing upward in that interval. This demonstrates the
candidate's free-flight scope; it does not claim that the state has no contact
history.

The rule also has a finite switch at the final channel's zero crossing. With
channels `[-12, -12, -12, +epsilon]`, an upward mean near −9 is blocked; changing
only the last sign to `-epsilon` admits the whole mean. An active component test
characterizes that discontinuity. Measured body-speed changes additionally
contain ordinary contact/gravity effects, so they are not attributed solely to
the gate.

## Broader controls

The report covers nine landing setups at 21 and 120 Hz, with compression, the
gate and stretch: 54 trajectories. They include flat, near-flat, pitch-only,
side, inverted, uniform combined-angle and the three saved manifestation cases.
The gate leaves several initial reflection times unchanged, but can still reduce
later rebound height by closing near the apex. For example, the 21 Hz 75 cm
combined control's upward excursion falls from about 275 cm to 221 cm, despite
an unchanged initial-reflection time. This is a deliberate behaviour change,
not a demonstrated Java bug or a pure elapsed-time extension.

Another report covers 24 straight authored ramp approaches: ramp IDs 26 and 29,
21/120 Hz, source speeds 100/282, and the three policies. All eight gated and all
eight compression approaches remain upright and exit the test region. Four of
the eight stretch approaches overturn. This is encouraging for avoiding stretch's
ramp rotation, but does not qualify oblique entries, trick-held launches,
rough-road recovery, other cars or AI races.

No reconstructed anchor overlaps the flat floor in the landing report. That
observation does not establish general collision correctness.

## Decision and reproduction

Retain this as a test-only candidate, not a new default. It demonstrates that
translation can address part of the delayed-rebound symptom without stronger
rotation. The unresolved design question is how to distinguish incomplete
contact response from legitimate mixed-channel free flight; an all-channel sign
condition alone does not do that. A latch that remembers a completed bounce would
introduce additional state and needs separate justification, rather than being
silently added to make these controls pass.

```sh
cargo test -p nfm-sim --all-features --lib partial_upward_translation -- --include-ignored --nocapture
```

Reports under the system temporary directory:

- `nfm-translation-gate.csv`: landing summaries.
- `nfm-translation-gate-timeline.csv`: every observed landing update.
- `nfm-translation-gate-ramps.csv`: authored ramp approaches.
- `nfm-translation-gate-free-flight.csv`: unsupported translated control.

The component tests cover common-mode removal, unchanged relative prediction,
untouched channels at that boundary, the zero-crossing switch and scoped
restoration. These are implementation/diagnostic contracts, not declarations
that the candidate is the desired gameplay behaviour.

Validation: 637 active simulation unit tests and 36 integration tests pass,
with 139 ignored tests unchanged or explicitly diagnostic; all three new reports
were also run explicitly. Strict simulation Clippy (all targets/features),
formatting and whitespace checks pass. This test-only work does not change or
requalify the previously recorded v107 real-content AI regressions.
