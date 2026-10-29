# Rough-road traction and speed reconciliation investigation

Runtime under investigation: `4b5e69a`. This update adds test-only observers,
reports and a failing reproduction; it does **not** change gameplay physics.
It follows the [rough velocity/sampling correction](rough-road-velocity-clock.md).

The subsequent [drive-speed handoff implementation](drive-speed-handoff.md)
fixes the isolated regression while retaining the original reset at the source
boundary. Measurements below describe the investigation checkpoint.

## Conclusion

The remaining high-rate slowdown is not simply a weak kick, lower power, or less
total time with grip enabled. The strongest isolated problem is the combination
of rate-based grip with one-shot drive-speed reconciliation. Reacquiring support
applies only one short tick of traction and then discards the remaining drive
request. At the source rate that same operation gets a whole authored update's
traction first. Frequent support transitions amplify this difference.

The next change should address **grip and speed reconciliation together**. Do
not remove the meaningful synchronization with physical motion, grant airborne
grip again, or increase rough-kick strength to conceal the effect.

## Probe and provenance

`report_shared_rough_burst_traction` uses the actual source movement solver to
generate one grade-3 burst from a supported speed-200 Tornado state. Each clock
receives identical body/dynamics, integration and RNG state immediately after
that burst. Subsequent support is smooth and flat: no further rough kicks,
ramps, walls, steering or other cars. Throttle stays held.

This is a movement-only isolation with power retained at 98. It runs the source
update and baseline21/default21/default120/default240 for up to 0.6 seconds.
Every step is a complete source/configured step; there is no shortened final
step. Every update is independently replayed from the same complete state to
verify that the observer does not alter body, dynamics, integration or RNG.
The source path is the Rust source-update boundary covered by independent Java
fixtures, not a newly recorded original-game race.

The CSV records per-corner projection/contact masks, reconstructed support
heights, actual grip eligibility, forward/vertical rates around grip/contact,
physical and scalar speed, and the exact before/after scalar reset. The original
phase CSV layout remains unchanged for Java fixture comparison.

## One identical kick: the next 100–300 ms

Eight source-generated bursts, one per seed. The following are means near six
source intervals. Clock timestamps differ slightly because only whole ticks run.
Velocity values are authored-unit wheel velocities, not km/h.

| Clock | Actual sample | Grip-enabled time | Forward wheel speed | Peak body lift through sample |
| --- | ---: | ---: | ---: | ---: |
| Source | 289.09 ms | 168.64 ms | 219.50 | 9.38 cm |
| Baseline21 | 285.71 ms | 166.67 ms | 218.00 | 8.99 cm |
| Default21 | 285.71 ms | 142.86 ms | 218.63 | 8.73 cm |
| Default120 | 291.67 ms | 118.75 ms | 211.25 | 12.41 cm |
| Default240 | 287.50 ms | 117.71 ms | 210.00 | 13.07 cm |

In this matched-burst window high-rate grip eligibility is lower, but the
individual high-rate kick is **not too weak**: its peak body lift is higher.
The much lower RMS lift in continuous driving therefore cannot be diagnosed
solely from this one kick's amplitude.

### Example: seed 0

- Source handles three corners on its first follow-up update, full support
  returns at 144.55 ms, and grip/reconciliation run at 192.73 ms. That source
  grip update brings physical forward velocity to 214 before scalar speed is
  reset from 213.5 to 214.
- Default21 regains full support at 95.24 ms. Its next grip/reset update at
  142.86 ms reaches physical speed 210 and resets scalar speed 210.41 to 210.
- Default120 regains full support at 100 ms. At 108.33 ms, grip can add only
  `20 * (1100/53) / 120 = 3.459` to forward wheel speed, taking 203 to 206.459.
  Reconciliation then changes scalar speed **209.159 to 206.459**.

The scalar reset does not directly reduce physical wheel momentum. It lowers
subsequent drive demand, so later throttle starts again from the smaller value.
This distinction matters: changing only the HUD/scalar value could make driving
look faster without restoring actual body travel.

Other seeds add contact flicker. Seed 1 at 120 Hz reacquires full support at
191.67 ms, loses one corner on the next update, reacquires at 208.33 ms, and
reconciles again at 216.67 ms. Seed 6 first touches at 158.33 ms but intermittently
loses all contact and does not regain full support until 350 ms. Those gaps
reset the partial-support clock. This is a second contact-sequence issue; it is
not evidence that the `grip * dt` rate itself needs another multiplier.

There is also an intentional source difference: Java can apply one stale
previous-support grip update while departing. The experimental support check
removes it. Source-vs-default grip differences must not all be called high-rate
bugs, and this investigation does not propose restoring that airborne force.

## Isolating the reset from contact timing

`report_continuous_support_reacquisition` starts on flat ground with:

- Four continuously supported wheels, zero vertical motion and zero pitch/roll.
- Physical forward wheel speed 200, scalar drive speed 230, power 98.
- A pending source `skid == 2` speed reconciliation, with throttle held.

There are no rough samples, takeoff, missing contacts, ramps or turn penalties.
The smooth tracker is grade 0, matching all compared paths.
Every update verifies grip eligibility and retained full support. A gap between
scalar drive demand and wheel velocity is natural after throttle during flight.

| Clock | Actual supported time | Final physical forward speed |
| --- | ---: | ---: |
| Source | 48.182 ms | 220.000 |
| Baseline21 | 47.619 ms | 219.766 |
| Default21 | 47.619 ms | 219.766 |
| Default120 | 50.000 ms | 205.000 |
| Default240 | 50.000 ms | 204.000 |

An independent run of the extracted Java `Mad.drive`, using the same grade-0
tracker and initial state, confirms `speed=220, wheel=220, full=true, roll=0,
pitch=0, y=206` after one update.

At the source boundary, grip transfers up to 20 velocity units before the reset.
At 120 Hz the first correction is at most 3.459; at 240 Hz it is 1.730. The
one-shot reset then consumes the pending event, although the smaller update
has not supplied an equivalent interval of traction. More supported ticks after
that cannot recover the discarded drive demand from throttle alone.

The new active regression
`continuous_support_reacquisition_does_not_lose_most_grip_at_high_rate` reproduces
this loss of acceleration. It allows one velocity unit for integer target
quantization; the observed 15–16 unit discrepancy is far larger. This failure
is a newly exposed existing runtime problem, not a regression introduced by
instrumentation. Do not weaken it to clear the test suite.

## Continuous road: fragmentation matters more than total grip time

Five-second grade-3 full-game simulations, eight seeds, normal power updates,
held throttle from rest. Actual grip eligibility and exact reset events are
recorded inside the movement solver. The old previous-`mtouch` counts overstate
grip, especially at the lower rate.

| Default clock | Previous full-support flag | Actual grip-enabled fraction | Actual resets over 40 s | Net scalar reset correction | Mean physical horizontal speed |
| --- | ---: | ---: | ---: | ---: | ---: |
| 21 Hz | 30.12% | 19.52% | 121 | 315.79 | 195.45 |
| 120 Hz | 25.27% | 20.67% | 407 | 1960.91 | 141.73 |
| 240 Hz | 24.91% | 22.26% | 526 | 2810.87 | 115.50 |

Corrections are summed scalar `before - after` values, **not lost momentum or
energy**. Total enabled time is not lower at the high rates here. The rate-based
grip bound is available for a comparable fraction of time, but support is
fragmented into more short episodes with more immediate drive-demand resets.
Thus the initial hypothesis, "high rates are slow because total grip time is
lower," does not explain the continuous-road result.

A diagnostic-only exclusion suppressing pending speed reconciliation gives:

| Default clock | Normal scalar / physical speed | Reset excluded scalar / physical speed |
| --- | ---: | ---: |
| 21 Hz | 203.23 / 195.45 | 211.60 / 201.51 |
| 120 Hz | 146.69 / 141.73 | 211.17 / 171.56 |
| 240 Hz | 120.34 / 115.50 | 211.15 / 174.41 |

Reset exclusion changes the ensuing trajectory and random sampling opportunities,
so these are causal comparisons, not additive error budgets. They establish
that reconciliation contributes substantially, while also showing that simply
disabling it does not restore physical agreement. Mean power is actually higher
at 120 Hz (97.52) than at 21 Hz (96.73), ruling out power depletion as the primary
explanation of this case.

## What to implement next

Start with the continuously supported regression, not a new roughness multiplier.
Define the drive-demand/traction handoff over elapsed contact time so a short
first supported tick does not discard most of its available transfer. Preserve
actual wheel velocity as the physical state and retain the purpose of landing
speed reconciliation. Evaluate the source, 21 and high-rate responses together;
an instantaneous reset applied after a dt-sized force is not automatically a
rate-independent operation.

Then check the same eight bursts and continuous-road ensembles. Keep contact
flicker and partial-clock resets visible as a separate issue. Do not add an
arbitrary speed bonus, full source-size grip on every fine tick, airborne grip,
or a rate-dependent bounce multiplier to compensate for this handoff.

## Reproduce

```sh
cargo test -p nfm-sim --lib report_shared_rough_burst_traction -- --ignored --nocapture
cargo test -p nfm-sim --lib report_continuous_support_reacquisition -- --ignored --nocapture
cargo test -p nfm-sim --lib continuous_support_reacquisition_does_not_lose -- --nocapture
cargo test -p nfm-sim --lib report_rough_road_feedback -- --ignored --nocapture
```

The shared-burst probe writes `nfm-shared-rough-traction.csv` under the system
temporary directory. The continuous probe prints source/baseline/default rows.
The regression currently fails intentionally pending the next physics change.
The full simulation run reports 201 passed, 15 failed and 47 ignored: the prior
14 failures plus this newly exposed acceleration regression. Source fixtures,
existing replay checks and strict Clippy pass. No configuration, serialized
state, protocol, RNG algorithm or runtime law changes in this investigation.
