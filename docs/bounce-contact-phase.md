# Remaining side-bounce gap: source contact phase and update ordering

This follows the [compression response clock](compression-response-clock.md).
The investigation adds Java-backed source cases and refinement observations.
Production physics, settings, supported rates, impulses and coefficients are
unchanged by this work.

## The missing explanation

In the shared side-drop fixture, Java's last initial impact uses 38 degrees of
bank; the 120 Hz experiment uses about 7 degrees. Their average outgoing upward
velocities are about 65 and 51 source units/update. A simple ballistic rise
estimate gives 302 and 185 cm, compared with observed clearances of 299 and
185 cm. The height difference is largely present immediately after the initial
contacts; it is not unexplained damping later in the flight.

The remaining question was why those incoming bank angles differ. Java's
coarse collision/rotation ordering provides a concrete explanation:

1. Construct the rigid probe patch from the current physical orientation.
2. Advance probes for the complete update, detect contact, and project them.
3. Compute rebound using the physical orientation from the start of that update.
4. Derive physical rotation from the compressed patch after the responses.

For the source side drop, the second pair hits on the immediately following
update. No complete airborne alignment pass occurs between the two impacts.
The second pair therefore sees the bank left by the first projection. The fine
simulation has several intervening airborne updates, and its response clock
rotates the chassis before detecting that second contact.

This is nonlinear contact sampling and update-order sensitivity. A correct local
free-motion rate alone does not make the full coarse update equivalent to its
continuous-time extension. The original single Java endpoint is not a unique,
phase-independent target for a high-rate collision law.

## Controlled Java phase experiment

`LandingPhaseRunner.java` calls the unmodified extracted `Mad.drive`. Each case
starts at roll 90 degrees with all vertical velocities 136. Gravity makes the
velocity used by the first impact exactly 143 in every case. Only the initial
height changes, varying where contact falls within that authored update.
All seven cases are staggered impacts, separate from the high-speed four-probe
rebound investigated earlier.

For this geometry, the lower probe starts at `245 - gap`, so body y is
`250 - 5 - 65 - gap`. At the end of the first free update the lower probe is
projected to 250 and the other remains at `258 - gap`. Their vertical separation
is therefore `gap - 8`, with zero transverse separation at the initial 90-degree
bank. Applying Java's compression map produces the first outgoing bank, with
its original integer narrowing and weak fallback.

| Initial gap | Bank after first impact | Bank used by second pair | Mean upward velocity after both | Peak clearance |
| --- | ---: | ---: | ---: | ---: |
| 14 | 3 degrees | 3 degrees | 50.94 | 190.50 cm |
| 30 | 10 degrees | 10 degrees | 53.97 | 211.57 cm |
| 60 | 24 degrees | 24 degrees | 59.80 | 254.50 cm |
| 88: existing fixture | 38 degrees | 38 degrees | 65.02 | 298.57 cm |
| 110 | 52 degrees | 52 degrees | 69.33 | 274.00 cm |
| 137 | 83 degrees | 83 degrees | 74.45 | 271.39 cm |
| 142 | 89 degrees | 89 degrees | 74.63 | 269.15 cm |

The observer uses the active roof/squash offset on inverted frames, rather than
always using the upright tyre offset. That matters in the last two cases. Peak
lowest-probe clearance need not increase monotonically with mean upward speed:
subsequent rotation and source reconstruction also affect that metric.

The observed velocity can be predicted directly. The first pair rebounds at
143, then receives one update's gravity before the other pair hits at 150.
With Tornado's base bounce of 1.2 and bank `a` at the second impact:

```text
first pair's remaining upward speed = 143 × (1.2 + 1/3 - 1) - 7
second pair's upward speed          = 150 × (1.2 + sin(a)/3 - 1)
mean upward speed                  ≈ 49.6333 + 25 sin(a)
```

The active Rust source regression reproduces all seven full rebounds, checks
the poses, outgoing mean, clearance and angular travel against Java, verifies
that the impact interval is exactly one authored update, and independently
checks this velocity relation. It does not modify the rebound law to fit data.

## Refinement of the current model

From the same shared pre-impact snapshot:

| Diagnostic rate | Second pair's incoming bank | Peak clearance |
| --- | ---: | ---: |
| 120 Hz | 7.25 degrees | 185.34 cm |
| 240 Hz | 3.74 degrees | 170.08 cm |
| 480 Hz | 1.81 degrees | 161.04 cm |
| 960 Hz | 0.82 degrees | 156.91 cm |
| 1920 Hz | 0.21 degrees | 153.53 cm |

Roll travel before the next landing remains approximately 102–103 degrees.
The interval from the first pair's impact to the second grows from Java's
48.18 ms to 66.67 ms at 120 Hz and 77.60 ms at 1920 Hz. The first reflected
pair also loses more upward speed to gravity during that interval. Refinement
moves this model toward a lower bounce, rather than toward the default Java
fixture's three metres. This identifies a trend for this model, not a proof
that every force/contact rule or its eventual limit is ideal.

A separate experiment varies seven impact phases at each rate while holding
the sampled incoming velocity at 143. Initial gap scales with elapsed time,
and initial velocity is `143 - 7 h`. This isolates phase within a single update;
it is a different setup from the shared-snapshot table above.

| Experimental rate | Minimum/maximum clearance over seven phases | Spread |
| --- | ---: | ---: |
| 21 Hz | 191.20 / 336.58 cm | 145.38 cm |
| 120 Hz | 189.57 / 196.26 cm | 6.69 cm |
| 240 Hz | 173.54 / 178.34 cm | 4.80 cm |
| 960 Hz | 162.81 / 163.63 cm | 0.82 cm |

The large coarse phase dependence shrinks with refinement. The fine-step model
still has numerical error at 120 Hz, and the experiments do not establish a
universal ideal bounce height.

## Consequence for further physics work

The dominant explanation for this measured gap is source contact phase and
angle sampling. No additional missing scalar multiplier has been demonstrated.
Forcing every fine-step outcome toward the particular three-metre fixture would
preserve one coarse phase rather than identify a general law. Delaying angular
updates by an authored frame would introduce a physical lag absent from the
current continuous interpretation.

Keep the distinction between improving numerical/contact consistency and
choosing gameplay response. If playtesting calls for more of Java's tilted-
landing bounce, that should be an explicit, phase-independent contact-response
choice. The right contact model remains a design/qualification question; this
investigation does not prove the current experimental model ideal or close all
other landing defects. It also does not solve the separate whole-car versus
staggered high-speed impact case.

```sh
cargo run -p nfm-tools -- oracle
cargo test -p nfm-sim --all-features source_bounce_phase_sensitivity_matches_java
cargo test -p nfm-sim --all-features report_bounce_refinement_limit -- --ignored --nocapture
cargo test -p nfm-sim --all-features report_impact_phase_refinement -- --ignored --nocapture
```

The higher diagnostic rates are test-only overrides; public configuration stays
20–240 Hz. They are not hidden inner steps in the production solver. Java fixture
regeneration, the source regression, both refinement reports and Clippy validate
these observations. The pre-existing physics failures remain unresolved.
