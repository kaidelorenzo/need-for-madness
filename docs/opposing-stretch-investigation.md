# A narrower scope for negative compression

The current response already requires negative squared shortening: the pair is
lengthening. That condition also holds when both vertical channels point upward
at different speeds. This investigation tests adding a second requirement:

```
q < 0
and ((v_i > 0 and v_j < 0) or (v_i < 0 and v_j > 0))
```

Positive world Y is downward. These are the outgoing vertical channels after
contact processing, not measured rigid-anchor velocities or proof of a previous
collision. When either condition fails, only the original compression candidate
is retained. Zero channel speed does not qualify. There is no epsilon, timer,
contact counter or new dynamic state.

This is an intentional opposing-motion restriction, rather than a more accurate
mathematical definition of negative strain. All additions remain test-only;
runtime/default physics and agreement remain v107 / wire 146.

## Relation to previous investigations

[Earlier sign-filter experiments](stretch-rotation-investigation.md#narrowing-the-purpose-unresolved-rebound-rather-than-general-stretch)
on the previous stretch implementation retained the saved rebounds but did not
resolve ramp rotation. This retest uses the current shared strain curve and
also sweeps reduced strength. It is not evidence that a sign condition was
previously overlooked or that the historical results no longer matter.

The test scope applies the same predicate to the native/corrected and continuous
angular paths. It leaves positive compression, source direction rules, pair
arbitration, individual impulses and reconstruction intact. An active check
compares full snapshots for an all-upward update in each saved manifestation
case: the restricted mode reproduces compression exactly, not only its angles.

## Matched landings

The nine landing controls run at 21, 60, 120 and 240 Hz over the same eight
strengths and three curves as the unrestricted sweep: 864 trajectories. Each
starts from the same compression snapshot just before first contact.

With the **current bounded curve at quarter strength**, all nine setups retain
one initial mean-channel rise at every tested rate. The same was true at quarter
strength without the sign restriction. At 120 Hz:

| Response | 75 cm fall: last initial reflection | 20 m fall: last initial reflection | Large fall's initial roll/pitch travel |
| --- | ---: | ---: | ---: |
| Compression | 408 ms | 550 ms | 2.1° / 71.0° |
| Quarter, unrestricted | 258 ms | 242 ms | 3.0° / 75.5° |
| Quarter, opposing pairs only | 258 ms | 250 ms | 2.1° / 75.1° |
| Full, opposing pairs only | 142 ms | 108 ms | 11.7° / 98.9° |

Initial angular travel uses the existing two-authored-update observation window
(about 100 ms). Last initial reflection is when all four channels have been
negative at least once, not simultaneous four-wheel support. Mean-channel rises
are distinguished from actual visible body movements.

Thus restricting scope preserves the useful effect in these saved controls,
while removing the unnecessary all-upward addition in the initial window.
It does not make the remaining reflected-wheel delay zero.

## Ramp results: thresholds alone are insufficient

There are six authored ramp approaches at each rate (three models, two entry
speeds), 24 per curve/strength. Quarter strength with the current curve gives:

| Rate | Unrestricted overturns | Opposing-only overturns |
| --- | ---: | ---: |
| 21 Hz | 2 / 6 | 1 / 6 |
| 60 Hz | 2 / 6 | 1 / 6 |
| 120 Hz | 2 / 6 | 0 / 6 |
| 240 Hz | 2 / 6 | 0 / 6 |

However, "does not overturn" is a weak description of the remaining behaviour.
The dirt-ramp control (model 29) still reaches these maximum physical roll angles:

| Rate | Entry speed 100 | Entry speed 282 |
| --- | ---: | ---: |
| 21 Hz | 90.70° | 89.79° |
| 60 Hz | 90.09° | 88.74° |
| 120 Hz | 79.79° | 88.40° |
| 240 Hz | 79.46° | 80.84° |

Those are still large changes from compression-only. The rule prevents the
all-upward response identified in the prior identical-input trace, but mixed
channel signs later in the trajectory can still qualify. The initial sweep did not establish which remaining eligible events caused
each near-overturn. The live follow-up below identifies unsupported activation
after a weak channel crosses its apex.

Consequently this is a useful narrowing, not a qualified solution to ramp roll.
The ramp regression should not be called resolved merely because an angle
stays below 90°. The follow-up traces explain why the sign condition is still
broader than unfinished rebound response.

## Follow-up: where the downward channel appears on the dirt ramp

The live quarter-strength/opposing-only trace follows all eight dirt-ramp
approaches (four rates, two speeds), and evaluates compression-only from the
identical saved state on every update. It records actual slope/flat responses,
free/projected probes, outgoing channels and the selected added rotation.
The live trajectory retains quarter-strength/opposing-only response; the
compression-only counterfactual is discarded after each update.

At 120 Hz and entry speed 100, the first added roll occurs on update 174
(zero-based), after takeoff, near z=9628 cm:

- The weak channel begins at −0.3616, still pointing upward.
- The gravity kick adds about +1.2107, making it +0.8491.
- Its paired channel is still strongly upward at −143.5587.
- The other channels are also upward (−1.8540 and −2.0796).
- There is no current contact/projection response: free and projected points
  and channels agree, the wheel-contact flag is false, and no flat reflection
  or slope response occurs.

The pair's negative shortening remains about −0.410. The opposing-sign condition
therefore activates a substantial addition driven mostly by the strongly rising
channel, despite the other channel's tiny downward speed. The pending probe's
free downward travel in this update is only about **0.042 cm**. After rigid
reconstruction that anchor instead moves upward about 5 cm; this is not a wheel
about to complete a ground contact.

At these same saved inputs, compression produces about −0.174° of roll, while
the restricted quarter-strength response produces +1.541°. The front pair's
own added turn is about +1.368°; the selected-axis difference is +1.714° because
the stronger front candidate replaces the oppositely directed rear candidate.
This is a strongest-pair selection change as well as a magnitude change.

There are 90 updates with selected added roll in this speed-100 trajectory;
89 have no current vertical/projection response. At speed 282, the first extra
roll similarly begins after takeoff when gravity turns a channel from −0.5691
to +0.6416 while its paired channel remains −163.6123. All 63 added-roll updates
in that faster trace have no current vertical/projection response.

At 21 Hz and speed 100, the first addition can begin while still responding to
the ramp: two slope channels change, while another channel ends slightly
positive (+0.4272). Its **net predicted travel during that coarse update is
still upward**, about 3.0 cm. Endpoint velocity sign and whole-step displacement
are different when gravity carries a channel across its apex. The roll response
then continues in unsupported flight.

This identifies why the restricted rule still affects the dirt ramp: a weak
channel crosses zero after an unequal launch, satisfying the same sign pattern
as an unresolved rebound. There is downward channel velocity, but that alone
does not establish a remaining wheel approaching a nearby surface. The trace
does not yet justify a particular replacement rule.

Reproduce this follow-up with:

```sh
cargo test -p nfm-sim --all-features --lib report_opposing_dirt_live_trace -- --ignored --nocapture
```

The new `nfm-opposing-dirt-live.csv` and `nfm-opposing-dirt-pairs.csv` reports are
written under the system temporary directory. The report and strict Clippy pass.
It adds one ignored diagnostic (152 total); active tests and runtime code are
unchanged from the fully tested scope experiment below.

## Broad neutral grid

The existing 721-case grid is rerun at 21/120 Hz with quarter/full current
strength and the opposing-pair restriction. At 120 Hz neither restricted run
has multiple mean-channel rises before completion of initial reflections.
All initial reflections complete and no shared motion alarms fire. The
unrestricted quarter/full runs had 2/5 such cases respectively.

At 21 Hz the corresponding counts are 55/54. These are event-sequence
observations, not a gameplay score. Some multi-rise sequences are legitimate
source behaviour; eliminating all of them is not a general acceptance target.
The broad grid includes approach differences, while the selected landing sweep
matches the pre-contact pose.

## Limits of this definition

The source channels are not persistent physical wheel velocities. Their signs
can also differ during flight, tricks, recovery or rough-road response. In
particular, an upward channel is not proof that the wheel has rebounded, and
mixed signs do not prove current or recent support.

The predicate uses world vertical relative to the static ground frame. It is
not an intrinsic strain rule: adding a common vertical speed can change its
eligibility. It is also not the full surface-normal velocity condition for an
inclined ramp. The component tests explicitly characterize this scope rather
than claiming boost invariance or general contact correctness.

The extra response can switch eligibility at a zero crossing. There is no new
state to remember a completed landing, so it can qualify again later in free
flight. Raised-platform edges, oblique approaches, trick-held jumps, recovery,
other cars and AI performance are not newly qualified by these neutral tests.

## Decision and reproduction

Retain the restriction as a test-only candidate. Quarter strength plus opposing
pairs is closer to the requested limited purpose than general negative strain,
and preserves the selected single-rise benefit. It still needs a causal trace
of the remaining near-overturns before being treated as the runtime solution.

```sh
cargo test -p nfm-sim --all-features --lib opposing_stretch -- --include-ignored --nocapture
```

The three reports reuse the previous sweeps and write:

- `nfm-opposing-stretch-landings.csv`.
- `nfm-opposing-stretch-ramps.csv`.
- `nfm-opposing-quarter-grid.csv` and `nfm-opposing-full-grid.csv`.

Files are under the system temporary directory. The two new active checks
qualify scope/restoration and full-snapshot compression identity when all
channels are rising. The initial scope experiment passed 648 active unit tests
and 36 integration tests, with 151 ignored tests; the subsequent live-only
observer above adds one ignored report and was verified separately. All three new reports were
run explicitly; strict all-target/all-feature simulation Clippy, formatting
and whitespace checks pass. No runtime, source fixture, protocol or previously
recorded v107 AI regression is changed or requalified by this experiment.
