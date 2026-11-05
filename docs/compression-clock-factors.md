# Why subdivision strengthens the current free compression clock

This follows the [initial compression trace](initial-landing-compression.md).
It changes only tests and diagnostic helpers. The scalar controls below are not
runtime options or proposed fixes.

## The explicit timestep term is enough to explain saturation

For the isolated first-impact state, pitch is 77°, the pitch-pair span is
202 cm and the relative vertical channel is −322.399994 cm/authored update.
The rectangular layout and equal left/right channels leave a single pitch
response and no competing roll response.

Let `d = L*sin(pitch)`, `u` be the relative channel and `h` elapsed authored time.
The current free normalized squared shortening is:

```
A = -2*d*u / L²
B = u² / L²
Q = A - B*h
rate = sign(u) * max(1°, degrees(asin(sqrt(clamp(Q, 0, 1)))))
turn = h * rate
```

This is an algebraic expansion of the observed squared-length change divided
by elapsed time. The `B*h` term comes from **quadratic relative displacement**,
not a duration timer or an accidental omitted multiplier.

For this state, `A = 3.110266366` and `B = 2.547342321`. At `h = 1`, Q is
0.562924045 and the magnitude is 48.614867° per authored interval. At `h = 1/2`,
Q is 1.836595205 and the rate reaches the existing 90° curve limit. The exact
crossing is `h = (A-1)/B = 0.828418838`, before any pose feedback, reconstruction,
additional contact or pair arbitration. Smaller durations reduce a subtractive
term inside a nonlinear curve; scaling the final angle does not cancel that.
The effect grows with the square of relative wheel speed, making strong impacts
especially sensitive.

## Factor the two effects separately

All rows below cover exactly one authored interval. The first column keeps the
pitch frozen when evaluating the current curve; the others update pitch each
substep. “Authored measurement” holds the quadratic measurement duration at one,
while integrating its resulting rate over the actual substep. “Limit measurement”
uses Q=A, the current formula's small-step limit. Neither control changes the
production solver.

| Substeps | Current, frozen pitch | Current, evolving pitch | Authored measurement, evolving pitch | Limit measurement, evolving pitch |
| ---: | ---: | ---: | ---: | ---: |
| 1 | −48.615° | −48.615° | −48.615° | −90.000° |
| 2 | −90.000° | −65.137° | −24.807° | −90.000° |
| 6 | −90.000° | −70.619° | −24.944° | −77.507° |
| 120 | −90.000° | −74.201° | −24.140° | −74.495° |
| 10,000 | −90.000° | −74.361° | −24.123° | −74.365° |

Holding both the measurement duration and pitch fixed retains −48.615° for
any subdivision count. This isolates explicit timestep dependence. With pitch
feedback restored, the rate changes during the interval too. A coarse source
update applies its candidate in one increment; more frequent evaluations sample
new poses throughout that interval.

The independent f64 scalar model matches the **production physics** pitch turns
within 0.002° across 1, 2, 6, 12, 24 and 120 subdivisions. That bound checks the
algebra against f32 geometry/channel arithmetic; it is not a desired trajectory
tolerance. The control preserves the production starting state and excludes
subsequent terrain contact. It explains this isolated angular difference without
invoking a hidden impulse, missing translation or pair-arbitration loss.

## Why freezing the quadratic term is not an established fix

With the authored measurement duration fixed at one, positive Q ends when
`sin(pitch) = |u|/(2L)`, approximately 52.941°. The finely evaluated control
approaches that region, then mostly uses the minimum turn, giving about 24° of
turn instead of the authored update's 49°. This is the same endpoint-crossing
problem documented by the existing short-step compression component tests:
a full-interval virtual displacement can pass the shortest pair length and end
stretched, even when the actual smaller displacement was compressing.

Using the instantaneous limit instead makes the rate independent of the
measurement duration, but changes the authored-step result from 49° to 90° in
this control. At very small steps it converges to the current result, so merely
dropping the quadratic term would not eliminate the high-rate response.

Neither substitution preserves all source behavior. The current local-shortening
clock intentionally chose to retain short-step compression; its larger refined
turn is now quantitatively accounted for. Whether that handling is desirable is
separate from whether the formula was implemented correctly. There is no proven
missing scaling factor here and no new claim of a Java bug.

## Reproduction and remaining question

```sh
cargo test -p nfm-sim --lib initial_compression -- --include-ignored --nocapture
```

The new active tests prove the analytic saturation crossing and check the scalar
model against the production replay. The optional report writes
`nfm-compression-clock-factors.csv` under the system temporary directory. The
existing real-contact and isolated-subdivision reports reuse the same saved-state
helper, so these comparisons cannot silently use different impacts.

The [third-contact follow-up](initial-landing-compression.md#third-contact-through-the-remaining-channels-rebound)
now traces that connection. Restoring the earlier authored pitch does not remove
the split front contacts in the tested high fall. The third reflection reverses
mean motion upward while the remaining front channel stays downward; its later
reflection produces another upward reversal. Pose controls implicate contact
staggering more strongly than the earlier pitch difference. The qualitative
sequence also exists in an independent Java fixture; no source-bug claim or new
runtime behavior is introduced.
