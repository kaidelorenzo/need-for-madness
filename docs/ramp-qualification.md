# Qualifying ramp timestep changes

Historical investigation: measurements and proposed next steps belong to the
revisions recorded below. Use the [current testing and playtesting workflow](physics-testing.md)
to decide what to investigate; cross-rate agreement is not an acceptance target.

The initial screen below compared eight candidate conversions against the
restored Java-alignment baseline using complete jumps. No candidate was enabled
in production. That screen was too broad to decide whether each component was
correct: several interacting errors can cancel or conceal one another. See the
[short-window and component tests](ramp-local-response.md) for the revised method
and an experimental contact law that matched prescribed geometry but did not
qualify the complete solver. That unused prototype has since been removed.
Protocol 31 keeps the original contact rules and simplifies reconstruction to a
small averaged rate correction; the historical table below predates that change.

## Reproduce the baseline

```sh
cargo test --locked -p nfm-sim report_ramp_rates -- --ignored --nocapture
```

This optional headless Rust simulation report runs nine scenarios using the exact
source-step entry point and configured 20, 30, 60, 120, and 240 Hz: 54 runs total.
The cases use Tornado Shark:

- Stage 26's first ramp, starting at full speed/power at z=16,000, 16,070, or
  16,140. Each starting phase runs with ordinary power decay and with a
  200-authored-update protection reserve. Input is full throttle, then Up plus
  trick control beyond z=25,000.
- Isolated 15, 30, and 45-degree inclines, entering at speed 200 and coasting.
  The tracker center is (0, -200, 8,000), with extents (1,000, 2,000, 1,500).
  Starting z is 6,000 and the exit sampling boundary is z=9,600.

Every run must produce finite state, leave wheel support beyond the sampling
boundary, and land within 12 seconds. The report records mean forward/upward
wheel velocity, pitch, scalar driving speed, approach-to-landing travel, landing
time, reconciliation count, and elapsed partial-support time before takeoff.
Takeoff and first landing are sampled on simulation ticks; allow for their
sampling uncertainty when interpreting small differences.

The reference clock uses the original interval, 530/11 milliseconds, rather than
calling it exactly 20 Hz. It exercises the Rust original-rule path already
checked by Java fixtures; this is not an additional complete graphical Java
race comparison. Configured 20 Hz is not treated as the ground truth.

The test is ignored by default because it is a diagnostic report. Passing it
checks scenario execution, not physics parity. It intentionally has no broad
error tolerance that could conceal poor handling. Default simulation tests,
rollback tests, and independent Java fixtures retain their existing assertions.

## Candidate comparison

Errors are mean absolute relative differences from each scenario's own reference
measurement, across the nine scenarios. Travel is measured from each starting
position, not as the final absolute z coordinate. These are descriptive metrics;
an improved average is not sufficient evidence, and a worse landing endpoint
does not by itself disprove a local correction. Locate the changed component
response with short tests before accepting or rejecting its time model.

| 120 Hz variant | Forward velocity error | Upward velocity error | Travel error |
| --- | ---: | ---: | ---: |
| Restored baseline | 18.80% | 26.44% | 16.03% |
| Deformation-rate normalization | 38.49% | 35.81% | 31.69% |
| Normal-velocity retention | 29.27% | 36.64% | 26.88% |
| Deformation plus normal retention | 37.76% | 42.17% | 34.42% |
| Compression-rate normalization | 10.66% | 20.11% | 13.71% |
| Compression plus normal retention | 12.41% | 24.83% | 16.25% |
| Logarithmic compression normalization | 12.83% | 24.49% | 14.78% |
| Affine gravity/contact extension | 28.90% | 36.46% | 26.45% |
| Compression plus affine gravity/contact | 11.89% | 24.13% | 15.66% |

The most promising average still fails the individual-case check: on the
45-degree incline, compression-rate normalization increases travel error from
about 17.3% to 35.7%. Its forward velocity improves in eight of nine scenarios
but worsens in that steep-ramp case. On the 30-degree incline its travel error
increases from about 19.5% to 29.7%, despite improved takeoff velocities. Adding
the affine gravity conversion raises the steep-ramp travel error to 44.9%.
Those tradeoffs prevent treating these as finished runtime fixes. They do not
prove that each conversion is wrong; the local tests now separate that question
from whether the combined solver is ready to ship.

At 240 Hz, baseline mean errors are 33.29%, 38.60%, and 29.25% for forward,
upward, and travel. Compression normalization lowers those averages to 20.79%,
23.71%, and 19.89%, but still does not establish convergence of every scenario.

## What the experiments actually changed

All candidates retained the existing support trigger and horizontal speed reset.
None used a target jump distance, a stage-specific correction, or a separate
20 Hz physics clock. Experimental changes were removed after measurement.

- **Deformation-rate normalization:** retain the rigid wheel points before
  advancement, extrapolate this tick's change in each point to one authored
  update, evaluate Java compression on those points, and scale the resulting
  increment by elapsed time. This fails because a projected contact interval
  is not generally a linear deformation that can be extrapolated that way.
- **Compression-rate normalization:** let `q` be wheel-pair length divided by
  rest length and `h` elapsed authored updates. Estimate an authored compression
  `q_ref = max(0, 1 - (1-q)/h)`, then use Java's threshold, `acos`, candidate
  narrowing, selection, signs, and elapsed increment. This models compression
  deficit as a rate. Its derivation is provisional, and its steep-ramp regression
  needs isolation rather than an endpoint-only rejection. The clamp merely
  bounds the hypothetical length; it is another assumption, not proof of
  fidelity.
- **Logarithmic compression:** use `q_ref = q^(1/h)` for compressed pairs,
  corresponding to proportional length retention instead of linear deficit.
  This changes the modeling assumption but does not remove the regressions.
- **Normal retention:** for fixed-plane contact, with `c = cos(slope)` and
  original divisor `D`, use `r = 1-c/D` and replace the penetration coefficient
  `1/D` by `(1-r^h)/(c*h)`. This preserves that coefficient at one authored
  update under the restricted on-plane assumptions in the earlier investigation.
- **Affine gravity/contact:** additionally account for Java's gravity and
  increment-before-position ordering. Under the same simplified assumptions,
  `v_n_next = r*(v_n + 7*c)`. Its fractional extension is
  `r^h*v_n + 7*c*r*(1-r^h)/(1-r)`. With the port's current gravity displacement,
  this adds `7*((1-r^h)*((h+1)/2 + r/(1-r))-h)` to the vertical correction beyond
  the normal-retention candidate. It preserves the source-step response, but
  the assumptions omit grip, initial penetration, and chassis reconstruction;
  the full-simulation results demonstrate that omission matters.

## Acceptance for the next change

Keep source formulas mapped and unchanged at one original update. Derive a
conversion from what the operation represents, then measure it before adopting
it. Qualify the operation under controlled conditions first, then add the
interacting operations and inspect support, angular response, and landing
behavior. Several justified conversions may be needed together. Whole-jump
results are integration evidence, not the sole acceptance gate for a component. Add contact-entry phases and combined-angle landing checks before
broadening a candidate beyond inclines. An average or one successful jump is
insufficient, as is a replay hash that only proves repeatability.

The current report covers one car, one real ramp sequence, and three isolated
inclines. It is not an exhaustive fidelity suite. Existing Java fixtures remain
independent; the stage-26 AI completion regression remains visible and is not
fixed by retuning the physics.
